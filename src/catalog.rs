//! Metadata-only discovery in the known stores selected by the extension host.
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub const MAX_SESSION_BYTES: u64 = 128 * 1024 * 1024;
const MAX_RECORD: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Codex,
    Copilot,
    CopilotCli,
    VscodeChat,
    ClaudeCode,
    GeminiCli,
    Antigravity,
    Cursor,
    Windsurf,
    OpenCode,
    Cline,
    RooCode,
    KiloCode,
    Continue,
    Pi,
}

impl Provider {
    pub fn supported(self) -> bool {
        matches!(
            self,
            Self::Codex
                | Self::Copilot
                | Self::CopilotCli
                | Self::VscodeChat
                | Self::ClaudeCode
                | Self::GeminiCli
        )
    }
}

#[derive(Debug, Deserialize)]
pub struct ApprovedSource {
    pub provider: Provider,
    pub path: PathBuf,
    pub directory: bool,
    #[serde(default)]
    pub workspace_hint: Option<PathBuf>,
    #[serde(default)]
    pub title_index: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Session {
    pub provider: Provider,
    pub id: String,
    pub title: String,
    pub path: PathBuf,
    pub workspace: Option<PathBuf>,
    pub modified_ms: Option<u64>,
    pub created_ms: Option<u64>,
    pub created_source: &'static str,
    pub timestamp: Option<String>,
    pub parent_id: Option<String>,
    pub coverage: &'static str,
    pub imported: bool,
    pub origin: &'static str,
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
    timestamp: Option<String>,
    agent_nickname: Option<String>,
    parent_thread_id: Option<String>,
    thread_source: Option<String>,
    source: Option<SourceVariant>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum SourceVariant {
    Structured { subagent: Subagent },
    Named(String),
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

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeMeta {
    session_id: Option<String>,
    cwd: Option<PathBuf>,
    timestamp: Option<String>,
    agent_id: Option<String>,
    #[serde(default)]
    is_sidechain: bool,
}
#[derive(Deserialize)]
struct CliMeta {
    timestamp: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    data: CliStart,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliStart {
    session_id: Option<String>,
    start_time: Option<String>,
    context: Option<CliContext>,
}
#[derive(Deserialize)]
struct CliContext {
    cwd: Option<PathBuf>,
}

#[derive(Deserialize)]
struct ChatHeader {
    kind: u32,
    v: ChatMeta,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatMeta {
    session_id: Option<String>,
    creation_date: Option<u64>,
    custom_title: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiMeta {
    session_id: Option<String>,
    start_time: Option<String>,
    summary: Option<String>,
}

#[derive(Deserialize)]
struct IndexEntry {
    id: String,
    thread_name: Option<String>,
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

pub fn parse_timestamp(timestamp: &str) -> Option<u64> {
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .ok()
        .and_then(|value| u64::try_from(value.timestamp_millis()).ok())
}

fn time_ms(time: std::time::SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|value| u64::try_from(value.as_millis()).ok())
}

#[derive(Deserialize)]
struct ChatTitlePatch {
    kind: u32,
    #[serde(default)]
    k: Vec<serde_json::Value>,
    v: Box<serde_json::value::RawValue>,
}

fn chat_title(path: &Path) -> Option<String> {
    let mut reader = BufReader::new(fs::File::open(path).ok()?);
    let mut title = None;
    let mut first_prompt = None;
    let mut consumed = 0;
    for _ in 0..64 {
        let mut line = Vec::new();
        let n = reader
            .by_ref()
            .take(MAX_RECORD + 1)
            .read_until(b'\n', &mut line)
            .ok()?;
        if n == 0 || n as u64 > MAX_RECORD {
            break;
        }
        consumed += n;
        if consumed > 2 * 1024 * 1024 {
            break;
        }
        if let Ok(patch) = serde_json::from_slice::<ChatTitlePatch>(&line) {
            if patch.kind == 1 && patch.k.len() == 1 && patch.k[0].as_str() == Some("customTitle") {
                if let Ok(value) = serde_json::from_str::<String>(patch.v.get()) {
                    title = Some(value);
                }
            }
            if first_prompt.is_none() {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Prompt {
                    message: Option<PromptMessage>,
                    #[serde(default)]
                    is_system_initiated: bool,
                }
                #[derive(Deserialize)]
                struct PromptMessage {
                    text: Option<String>,
                }
                #[derive(Deserialize)]
                struct Snapshot {
                    #[serde(default)]
                    requests: Vec<Prompt>,
                }
                let requests = if patch.kind == 0 {
                    serde_json::from_str::<Snapshot>(patch.v.get())
                        .ok()
                        .map(|value| value.requests)
                } else if patch.k.len() == 1 && patch.k[0].as_str() == Some("requests") {
                    serde_json::from_str::<Vec<Prompt>>(patch.v.get()).ok()
                } else {
                    None
                };
                if let Some(requests) = requests {
                    first_prompt = requests
                        .into_iter()
                        .filter(|request| !request.is_system_initiated)
                        .filter_map(|request| request.message?.text)
                        .find(|text| !text.trim().is_empty())
                        .map(|text| {
                            crate::baseline::redact(&text)
                                .0
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ")
                                .chars()
                                .take(70)
                                .collect::<String>()
                        });
                }
            }
        }
    }
    title.or(first_prompt)
}

fn first_record(path: &Path) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(fs::File::open(path)?)
        .take(MAX_RECORD + 1)
        .read_until(b'\n', &mut line)?;
    if line.len() as u64 > MAX_RECORD {
        return Err(invalid("metadata record exceeds limit"));
    }
    Ok(line)
}
fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn set_timestamp(session: &mut Session, timestamp: Option<String>) {
    if let Some(created) = timestamp.as_deref().and_then(parse_timestamp) {
        session.created_ms = Some(created);
        session.created_source = "session record";
    }
    session.timestamp = timestamp;
}

pub fn session_metadata(path: &Path, provider: Provider, imported: bool) -> io::Result<Session> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(invalid("not a session file"));
    }
    let fallback = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let created_ms = meta.created().ok().and_then(time_ms);
    let mut session = Session {
        provider,
        id: fallback.clone(),
        title: fallback,
        path: path.to_owned(),
        workspace: None,
        modified_ms: meta.modified().ok().and_then(time_ms),
        created_ms,
        created_source: if created_ms.is_some() {
            "file creation"
        } else {
            "unknown"
        },
        timestamp: None,
        parent_id: None,
        coverage: "partial",
        imported,
        origin: "unknown",
    };
    match provider {
        Provider::Codex => {
            let record: MetadataRecord = serde_json::from_slice(&first_record(path)?)
                .map_err(|_| invalid("missing Codex session metadata"))?;
            if record.kind != "session_meta" {
                return Err(invalid("missing Codex session_meta record"));
            }
            let origin = match record.payload.thread_source.as_deref() {
                Some("guardian_review") => "guardian_review",
                Some("subagent") => "subagent",
                Some("user") => "user",
                _ => match &record.payload.source {
                    Some(SourceVariant::Structured { .. }) => "subagent",
                    Some(SourceVariant::Named(name))
                        if matches!(name.as_str(), "vscode" | "cli" | "exec")
                            && record.payload.parent_thread_id.is_none() =>
                    {
                        "top_level"
                    }
                    _ => "unknown",
                },
            };
            session.origin = origin;
            let spawn = match record.payload.source {
                Some(SourceVariant::Structured { subagent }) => subagent.thread_spawn,
                _ => None,
            };
            session.parent_id = record.payload.parent_thread_id.or_else(|| {
                spawn
                    .as_ref()
                    .and_then(|spawn| spawn.parent_thread_id.clone())
            });
            if let Some(title) = record
                .payload
                .agent_nickname
                .or_else(|| spawn.and_then(|spawn| spawn.agent_nickname))
            {
                session.title = title;
            }
            if let Some(id) = record.payload.id {
                session.id = id;
            }
            session.workspace = record.payload.cwd;
            set_timestamp(&mut session, record.payload.timestamp.or(record.timestamp));
        }
        Provider::CopilotCli => {
            let record: CliMeta = serde_json::from_slice(&first_record(path)?)
                .map_err(|_| invalid("missing Copilot CLI session metadata"))?;
            if record.kind != "session.start" {
                return Err(invalid("missing session.start"));
            }
            if let Some(id) = record.data.session_id {
                session.id = id.clone();
                session.title = id;
            }
            session.workspace = record.data.context.and_then(|context| context.cwd);
            session.origin = "top_level";
            set_timestamp(&mut session, record.data.start_time.or(record.timestamp));
        }
        Provider::VscodeChat => {
            let header: ChatHeader = serde_json::from_slice(&first_record(path)?)
                .map_err(|_| invalid("invalid VS Code chat snapshot"))?;
            if header.kind != 0 {
                return Err(invalid("missing VS Code base snapshot"));
            }
            if let Some(id) = header.v.session_id {
                session.id = id;
            }
            if let Some(title) = header.v.custom_title.or_else(|| chat_title(path)) {
                session.title = title;
            }
            if let Some(created) = header.v.creation_date {
                session.created_ms = Some(created);
                session.created_source = "session record";
            }
            session.coverage = "saved chat history";
            session.origin = "chat";
        }
        Provider::ClaudeCode => {
            // Some transcripts begin with a queue/metadata entry; inspect only
            // bounded metadata fields in the first records, not message content.
            let mut reader = BufReader::new(fs::File::open(path)?);
            let mut found = false;
            let mut first_time = None;
            for _ in 0..32 {
                let mut line = Vec::new();
                if reader
                    .by_ref()
                    .take(MAX_RECORD + 1)
                    .read_until(b'\n', &mut line)?
                    == 0
                {
                    break;
                }
                if line.len() as u64 > MAX_RECORD {
                    break;
                }
                let Ok(record) = serde_json::from_slice::<ClaudeMeta>(&line) else {
                    continue;
                };
                if first_time.is_none() {
                    first_time = record.timestamp.clone();
                }
                if let Some(id) = record.session_id {
                    session.id = if record.is_sidechain {
                        session.parent_id = Some(id.clone());
                        record.agent_id.unwrap_or_else(|| session.id.clone())
                    } else {
                        id
                    };
                    session.workspace = record.cwd;
                    session.origin = if record.is_sidechain {
                        "subagent"
                    } else {
                        "top_level"
                    };
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(invalid("missing Claude session metadata"));
            }
            set_timestamp(&mut session, first_time);
        }
        Provider::GeminiCli => {
            if meta.len() > MAX_SESSION_BYTES {
                session.coverage = "large record · metadata only";
                return Ok(session);
            }
            let record: GeminiMeta = serde_json::from_reader(BufReader::new(fs::File::open(path)?))
                .map_err(|_| invalid("unsupported Gemini session metadata"))?;
            if let Some(id) = record.session_id {
                session.id = id;
            } else {
                return Err(invalid("missing Gemini session ID"));
            }
            if let Some(title) = record.summary {
                session.title = title;
            }
            set_timestamp(&mut session, record.start_time);
        }
        Provider::Copilot => {
            // Avoid opening arbitrary export content until selected.
            session.id = path.to_string_lossy().into_owned();
            session.coverage = "unverified export";
            session.origin = "imported";
        }
        _ => {
            if matches!(
                provider,
                Provider::Cline | Provider::RooCode | Provider::KiloCode
            ) {
                if let Some(id) = path.parent().and_then(Path::file_name) {
                    session.id = id.to_string_lossy().into_owned();
                    session.title = session.id.clone();
                }
            }
            session.coverage = "opaque format · metadata only";
        }
    }
    Ok(session)
}

fn eligible(source: &ApprovedSource, path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if !source.directory {
        return match source.provider {
            Provider::Codex
            | Provider::CopilotCli
            | Provider::ClaudeCode
            | Provider::VscodeChat
            | Provider::Pi => ext == "jsonl",
            Provider::Copilot | Provider::GeminiCli | Provider::Continue => ext == "json",
            Provider::Antigravity => ext == "pb",
            _ => matches!(ext, "json" | "jsonl" | "db" | "vscdb"),
        };
    }
    match source.provider {
        Provider::Codex => ext == "jsonl" && name.starts_with("rollout-"),
        Provider::CopilotCli => name == "events.jsonl",
        Provider::VscodeChat | Provider::ClaudeCode | Provider::Pi => ext == "jsonl",
        Provider::GeminiCli => ext == "json" && name.starts_with("session-"),
        Provider::Copilot => ext == "json",
        Provider::Antigravity => ext == "pb",
        Provider::Cline | Provider::RooCode | Provider::KiloCode => name == "ui_messages.json",
        Provider::Continue => ext == "json" && name != "sessions.json",
        Provider::OpenCode => name == "opencode.db",
        Provider::Cursor | Provider::Windsurf => name == "state.vscdb",
    }
}

fn read_titles(path: &Path) -> HashMap<String, String> {
    let mut titles = HashMap::new();
    let Ok(meta) = fs::symlink_metadata(path) else {
        return titles;
    };
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
        return titles;
    }
    let Ok(file) = fs::File::open(path) else {
        return titles;
    };
    let mut reader = BufReader::new(file);
    loop {
        let mut line = Vec::new();
        let Ok(count) = reader
            .by_ref()
            .take(MAX_RECORD + 1)
            .read_until(b'\n', &mut line)
        else {
            break;
        };
        if count == 0 {
            break;
        }
        if line.len() as u64 > MAX_RECORD {
            if !line.ends_with(b"\n") {
                let _ = reader.skip_until(b'\n');
            }
            continue;
        }
        if let Ok(entry) = serde_json::from_slice::<IndexEntry>(&line) {
            if let Some(title) = entry.thread_name {
                titles.insert(entry.id, title);
            }
        }
    }
    titles
}

pub fn discover(sources: &[ApprovedSource], _workspaces: &[PathBuf]) -> Catalog {
    let mut catalog = Catalog::default();
    let mut seen = HashSet::new();
    let mut title_indexes = HashMap::<PathBuf, HashMap<String, String>>::new();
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
        let titles = approved.title_index.as_ref().map(|index| {
            title_indexes
                .entry(index.clone())
                .or_insert_with(|| read_titles(index))
        });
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
            if !meta.is_file() || !eligible(approved, &path) || !seen.insert(path.clone()) {
                continue;
            }
            match session_metadata(&path, approved.provider, !approved.directory) {
                Ok(mut session) => {
                    if session.workspace.is_none() {
                        session.workspace = approved.workspace_hint.clone();
                    }
                    if let Some(title) = titles.as_ref().and_then(|index| index.get(&session.id)) {
                        session.title = title.clone();
                    }
                    catalog.sessions.push(session);
                }
                Err(_) if !approved.directory => catalog.issues.push(format!(
                    "Unsupported or unavailable session: {}",
                    path.display()
                )),
                Err(_) => {
                    let title = path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    let created_ms = meta.created().ok().and_then(time_ms);
                    catalog.sessions.push(Session {
                        provider: approved.provider,
                        id: path.to_string_lossy().into_owned(),
                        title,
                        path: path.clone(),
                        workspace: approved.workspace_hint.clone(),
                        modified_ms: meta.modified().ok().and_then(time_ms),
                        created_ms,
                        created_source: if created_ms.is_some() {
                            "file creation"
                        } else {
                            "unknown"
                        },
                        timestamp: None,
                        parent_id: None,
                        coverage: "metadata unavailable · unverified record",
                        imported: false,
                        origin: "unknown",
                    });
                }
            }
        }
    }
    // Creation time is the primary ordering; unknown creation stays last.
    catalog.sessions.sort_by(|a, b| {
        b.created_ms
            .cmp(&a.created_ms)
            .then_with(|| a.path.cmp(&b.path))
    });
    catalog
}
