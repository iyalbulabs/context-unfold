//! Read only metadata from explicitly approved session stores.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub const MAX_SESSION_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Codex,
    Copilot,
}

#[derive(Debug, Deserialize)]
pub struct ApprovedSource {
    pub provider: Provider,
    pub path: PathBuf,
    pub directory: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Session {
    pub provider: Provider,
    pub id: String,
    pub title: String,
    pub path: PathBuf,
    pub workspace: Option<PathBuf>,
    pub modified_ms: Option<u64>,
    pub timestamp: Option<String>,
    pub parent_id: Option<String>,
    pub coverage: &'static str,
    pub imported: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Catalog {
    pub sessions: Vec<Session>,
    pub issues: Vec<String>,
}

#[derive(Deserialize)]
struct MetadataRecord {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    payload: MetadataPayload,
}
#[derive(Deserialize)]
struct MetadataPayload {
    id: Option<String>,
    cwd: Option<PathBuf>,
    agent_nickname: Option<String>,
    parent_thread_id: Option<String>,
    source: Option<SourceVariant>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum SourceVariant {
    Structured { subagent: Subagent },
    Other(serde::de::IgnoredAny),
}
#[derive(Deserialize)]
struct Subagent {
    thread_spawn: Option<Spawn>,
}
#[derive(Deserialize)]
struct Spawn {
    parent_thread_id: Option<String>,
    agent_nickname: Option<String>,
}

pub fn regular_file(path: &Path) -> io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_SESSION_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session is not a regular file or exceeds 128 MiB",
        ));
    }
    Ok(meta)
}

pub fn session_metadata(path: &Path, provider: Provider, imported: bool) -> io::Result<Session> {
    let meta = regular_file(path)?;
    let fallback = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64);
    if provider == Provider::Copilot {
        // An imported OTLP export is scoped by its selected file. Do not read
        // its payload during directory discovery. Schema is checked on open.
        return Ok(Session {
            provider,
            id: path.to_string_lossy().into_owned(),
            title: fallback,
            path: path.to_owned(),
            workspace: None,
            modified_ms,
            timestamp: None,
            parent_id: None,
            coverage: "unverified export",
            imported,
        });
    }
    let mut line = Vec::new();
    BufReader::new(fs::File::open(path)?)
        .take(4 * 1024 * 1024)
        .read_until(b'\n', &mut line)?;
    let record: MetadataRecord = serde_json::from_slice(&line).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidData, "missing Codex session metadata")
    })?;
    if record.kind != "session_meta" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing Codex session_meta record",
        ));
    }
    let spawn = match record.payload.source {
        Some(SourceVariant::Structured { subagent }) => subagent.thread_spawn,
        _ => None,
    };
    let parent_id = record.payload.parent_thread_id.or_else(|| {
        spawn
            .as_ref()
            .and_then(|spawn| spawn.parent_thread_id.clone())
    });
    let title = record
        .payload
        .agent_nickname
        .or_else(|| spawn.and_then(|spawn| spawn.agent_nickname))
        .unwrap_or(fallback.clone());
    Ok(Session {
        provider,
        id: record.payload.id.unwrap_or(fallback),
        title,
        path: path.to_owned(),
        workspace: record.payload.cwd,
        modified_ms,
        timestamp: record.timestamp,
        parent_id,
        coverage: "partial",
        imported,
    })
}

pub fn discover(sources: &[ApprovedSource], workspaces: &[PathBuf]) -> Catalog {
    let mut catalog = Catalog::default();
    let mut seen = std::collections::HashSet::new();
    for approved in sources {
        let Ok(root) = approved.path.canonicalize() else {
            catalog
                .issues
                .push(format!("Unavailable: {}", approved.path.display()));
            continue;
        };
        if approved.directory && root.parent().is_none() {
            catalog
                .issues
                .push("Select a known session directory, not a filesystem root".into());
            continue;
        }
        let mut pending = vec![root];
        let mut visited = 0;
        while let Some(path) = pending.pop() {
            visited += 1;
            if visited > 50_000 {
                catalog
                    .issues
                    .push("Directory discovery limit reached".into());
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() && approved.directory {
                match fs::read_dir(&path) {
                    Ok(entries) => {
                        pending.extend(entries.filter_map(Result::ok).map(|entry| entry.path()))
                    }
                    Err(_) => catalog
                        .issues
                        .push(format!("Unavailable directory: {}", path.display())),
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let eligible = match approved.provider {
                Provider::Codex => {
                    path.extension().is_some_and(|ext| ext == "jsonl")
                        && (!approved.directory
                            || path
                                .file_name()
                                .is_some_and(|name| name.to_string_lossy().starts_with("rollout-")))
                }
                Provider::Copilot => path.extension().is_some_and(|ext| ext == "json"),
            };
            if !eligible || !seen.insert(path.clone()) {
                continue;
            }
            match session_metadata(&path, approved.provider, !approved.directory) {
                Ok(session) => {
                    let in_scope = session.imported
                        || workspaces.is_empty()
                        || session.provider == Provider::Copilot
                        || session.workspace.as_ref().is_some_and(|cwd| {
                            workspaces
                                .iter()
                                .any(|workspace| cwd.starts_with(workspace))
                        });
                    if in_scope {
                        catalog.sessions.push(session);
                    }
                }
                Err(_) if !approved.directory => catalog.issues.push(format!(
                    "Unsupported or unavailable session: {}",
                    path.display()
                )),
                Err(_) => {}
            }
        }
    }
    catalog.sessions.sort_by(|a, b| {
        b.modified_ms
            .cmp(&a.modified_ms)
            .then_with(|| a.path.cmp(&b.path))
    });
    catalog
}
