//! Read-only, deterministic context evidence. No model or network calls.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Instruction,
    ToolCall,
    ToolResult,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Configured,
    ObservedAction,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Source {
    pub path: String,
    pub line: Option<usize>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Measurement {
    pub characters: usize,
    pub bytes: usize,
    pub tokens: Option<u64>,
    pub tokenizer: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub state: State,
    pub source: Source,
    pub scope: String,
    pub timestamp: Option<String>,
    pub content_hash: Option<String>,
    pub measurement: Option<Measurement>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Relationship {
    pub source_id: String,
    pub target_id: String,
    pub relation: &'static str,
    pub evidence: Source,
    pub certainty: &'static str,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Turn {
    pub id: String,
    pub source: Source,
    pub item_ids: Vec<String>,
    pub coverage: &'static str,
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct Evidence {
    pub items: Vec<Item>,
    pub relationships: Vec<Relationship>,
    pub turns: Vec<Turn>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub source: Source,
    pub message: &'static str,
}

fn source(path: &Path, line: Option<usize>) -> Source {
    Source {
        path: path.to_string_lossy().into_owned(),
        line,
    }
}

fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn measurement(text: &str) -> Measurement {
    Measurement {
        characters: text.chars().count(),
        bytes: text.len(),
        tokens: None,
        tokenizer: None,
    }
}

/// Inspect only the explicitly selected workspace root. Prefer AGENTS.override.md
/// when it exists. Never follow instruction symlinks outside the workspace.
pub fn workspace_baseline(workspace: &Path) -> io::Result<Evidence> {
    let workspace = workspace.canonicalize()?;
    if !workspace.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a workspace directory",
        ));
    }
    let mut evidence = Evidence::default();
    for name in ["AGENTS.override.md", "AGENTS.md"] {
        let path = workspace.join(name);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
            evidence.diagnostics.push(Diagnostic {
                source: source(&path, None),
                message: "instruction is not a regular file or exceeds the size limit",
            });
            break;
        }
        let mut text = String::new();
        File::open(&path)?
            .take(MAX_FILE_BYTES + 1)
            .read_to_string(&mut text)?;
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "instruction exceeds size limit",
            ));
        }
        if text.trim().is_empty() {
            continue;
        }
        evidence.items.push(Item {
            id: format!("baseline:{name}"),
            kind: Kind::Instruction,
            state: State::Configured,
            source: source(&path, None),
            scope: workspace.to_string_lossy().into_owned(),
            timestamp: None,
            content_hash: Some(hash(&text)),
            measurement: Some(measurement(&text)),
        });
        break;
    }
    Ok(evidence)
}

/// Parse an explicitly chosen Codex JSONL file. Tool arguments, result bodies,
/// user messages and reasoning are never returned or used for measurements.
/// A turn is an observed grouping, not a reconstructed model request.
pub fn codex_session(path: &Path) -> io::Result<Evidence> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a session file",
        ));
    }
    parse_codex(BufReader::new(file), path)
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    payload: Option<RecordPayload>,
}

#[derive(Deserialize)]
struct RecordPayload {
    #[serde(rename = "type")]
    kind: Option<String>,
    call_id: Option<String>,
}

pub fn parse_codex(mut reader: impl BufRead, path: &Path) -> io::Result<Evidence> {
    use std::collections::HashMap;

    let mut evidence = Evidence::default();
    let mut calls = HashMap::<String, Option<String>>::new();
    let mut current_turn = None;
    let mut line = 0;
    loop {
        let mut bytes = Vec::new();
        let count = reader
            .by_ref()
            .take((MAX_RECORD_BYTES + 1) as u64)
            .read_until(b'\n', &mut bytes)?;
        if count == 0 {
            break;
        }
        line += 1;
        if bytes.len() > MAX_RECORD_BYTES {
            if !bytes.ends_with(b"\n") {
                reader.skip_until(b'\n')?;
            }
            evidence.diagnostics.push(Diagnostic {
                source: source(path, Some(line)),
                message: "record exceeds size limit",
            });
            continue;
        }
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Record>(&bytes) else {
            evidence.diagnostics.push(Diagnostic {
                source: source(path, Some(line)),
                message: "invalid JSON record",
            });
            continue;
        };
        let record_type = record.kind.as_deref();
        let payload_type = record
            .payload
            .as_ref()
            .and_then(|payload| payload.kind.as_deref());
        match (record_type, payload_type) {
            (Some("event_msg"), Some("task_started")) => {
                current_turn = Some(evidence.turns.len());
                evidence.turns.push(Turn {
                    id: format!("turn:{line}"),
                    source: source(path, Some(line)),
                    item_ids: Vec::new(),
                    coverage: "partial",
                });
            }
            (Some("event_msg"), Some("task_complete" | "turn_aborted")) => {
                current_turn = None;
            }
            (
                Some("response_item"),
                Some(
                    "function_call"
                    | "function_call_output"
                    | "custom_tool_call"
                    | "custom_tool_call_output",
                ),
            ) => {
                let is_call = matches!(payload_type, Some("function_call" | "custom_tool_call"));
                let id = format!("item:{line}");
                let call_id = record
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.call_id.as_deref())
                    .filter(|id| !id.is_empty());
                if let Some(call_id) = call_id {
                    if is_call {
                        calls
                            .entry(call_id.to_owned())
                            .and_modify(|previous| *previous = None)
                            .or_insert_with(|| Some(id.clone()));
                    } else if let Some(Some(call)) = calls.get(call_id) {
                        evidence.relationships.push(Relationship {
                            source_id: call.clone(),
                            target_id: id.clone(),
                            relation: "returned",
                            evidence: source(path, Some(line)),
                            certainty: "observed",
                        });
                    }
                }
                if let Some(turn) = current_turn {
                    evidence.turns[turn].item_ids.push(id.clone());
                }
                evidence.items.push(Item {
                    id,
                    kind: if is_call {
                        Kind::ToolCall
                    } else {
                        Kind::ToolResult
                    },
                    state: State::ObservedAction,
                    source: source(path, Some(line)),
                    scope: path.to_string_lossy().into_owned(),
                    timestamp: record.timestamp,
                    content_hash: None,
                    measurement: None,
                });
            }
            (Some("session_meta" | "turn_context" | "event_msg" | "response_item"), _) => {}
            _ => evidence.diagnostics.push(Diagnostic {
                source: source(path, Some(line)),
                message: "unsupported record type",
            }),
        }
    }
    Ok(evidence)
}
