//! Read-only, deterministic context evidence. No model or network calls.

use serde::{Deserialize, Serialize};

pub mod baseline;
pub mod catalog;
pub mod inspector;
pub mod worker;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Instruction,
    Skill,
    Hook,
    Agent,
    ToolDefinition,
    Memory,
    File,
    ToolCall,
    ToolResult,
    Message,
    Compaction,
    Configuration,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Available,
    Configured,
    Discovered,
    ObservedAction,
    Included,
    Unknown,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Source {
    pub path: String,
    pub line: Option<usize>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Measurement {
    pub characters: usize,
    pub bytes: usize,
    pub tokens: Option<u64>,
    pub tokenizer: Option<String>,
    pub estimated_tokens: Option<u64>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub kind: Kind,
    pub state: State,
    pub source: Source,
    pub scope: String,
    pub timestamp: Option<String>,
    pub content_hash: Option<String>,
    pub measurement: Option<Measurement>,
    pub model: Option<String>,
    #[serde(skip)]
    record_hash: Option<String>,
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
    pub usage_ids: Vec<String>,
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct Evidence {
    pub items: Vec<Item>,
    pub relationships: Vec<Relationship>,
    pub turns: Vec<Turn>,
    pub diagnostics: Vec<Diagnostic>,
    pub usage: Vec<UsageObservation>,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub session_cwd: Option<String>,
}

/// A reported usage event. Rollouts do not establish a full request envelope.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct UsageObservation {
    pub id: String,
    pub source: Source,
    pub timestamp: Option<String>,
    pub model: Option<String>,
    pub input_tokens: u64,
    pub cached_input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub coverage: &'static str,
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

pub fn measure_text(text: &str, encoding: Option<&str>) -> Measurement {
    let tokenizer = match encoding {
        Some("cl100k_base") => Some(tiktoken_rs::cl100k_base_singleton()),
        Some("o200k_base") => Some(tiktoken_rs::o200k_base_singleton()),
        _ => None,
    };
    let tokens = tokenizer.map(|bpe| bpe.encode_ordinary(text).len() as u64);
    let estimated_tokens = if tokens.is_some() {
        None
    } else {
        Some(
            tiktoken_rs::o200k_base_singleton()
                .encode_ordinary(text)
                .len() as u64,
        )
    };
    Measurement {
        characters: text.chars().count(),
        bytes: text.len(),
        tokens,
        tokenizer: tokenizer
            .map(|_| format!("{} · tiktoken-rs 0.7.0", encoding.unwrap_or_default())),
        estimated_tokens,
    }
}

/// Inspect the selected workspace instruction chain. Prefer AGENTS.override.md
/// when it exists. Never follow instruction symlinks outside the workspace.
pub fn workspace_baseline(workspace: &Path) -> io::Result<Evidence> {
    baseline::discover(workspace, None, None)
}

/// Parse metadata from an explicitly chosen Codex JSONL file. Tool bodies
/// are accessed only through an explicit preview. Reasoning is always ignored.
/// A turn is an observed grouping, not a reconstructed model request.
pub fn codex_session(path: &Path) -> io::Result<Evidence> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a session file",
        ));
    }
    parse_codex(BufReader::new(File::open(path)?), path)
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
    name: Option<String>,
    role: Option<String>,
    id: Option<String>,
    cwd: Option<String>,
    model: Option<String>,
    info: Option<UsageInfo>,
    response_id: Option<String>,
    usage: Option<ReportedUsage>,
    turn_id: Option<String>,
    tools: Option<Vec<ToolDescriptor>>,
    base_instructions: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct ToolDescriptor {
    name: Option<String>,
    #[serde(default)]
    tools: Vec<ToolDescriptor>,
}

fn tool_names(tools: Vec<ToolDescriptor>, prefix: &str, names: &mut Vec<String>) {
    for tool in tools {
        let name = tool.name.unwrap_or_default();
        let qualified = if prefix.is_empty() {
            name.clone()
        } else if name.is_empty() {
            prefix.to_owned()
        } else {
            format!("{prefix}.{name}")
        };
        if tool.tools.is_empty() {
            if !qualified.is_empty() {
                names.push(qualified);
            }
        } else {
            tool_names(tool.tools, &qualified, names);
        }
    }
}

#[derive(Deserialize)]
struct UsageInfo {
    last_token_usage: Option<ReportedUsage>,
    total_token_usage: Option<ReportedUsage>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
struct ReportedUsage {
    input_tokens: u64,
    cached_input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

pub fn parse_codex(mut reader: impl BufRead, path: &Path) -> io::Result<Evidence> {
    use std::collections::HashMap;

    let mut evidence = Evidence::default();
    let mut calls = HashMap::<String, Option<String>>::new();
    let mut current_turn = None;
    let mut model = None;
    let mut last_total = None;
    let mut response_usage = std::collections::HashSet::new();
    let mut explicit_turns = HashMap::<String, usize>::new();
    let mut response_observations = Vec::new();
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
            (Some("event_msg"), Some("task_started" | "turn_started")) => {
                model = None;
                current_turn = Some(evidence.turns.len());
                if let Some(turn_id) = record
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.turn_id.as_ref())
                {
                    explicit_turns.insert(turn_id.clone(), evidence.turns.len());
                }
                evidence.turns.push(Turn {
                    id: format!("turn:{line}"),
                    source: source(path, Some(line)),
                    item_ids: Vec::new(),
                    coverage: "partial",
                    usage_ids: Vec::new(),
                });
            }
            (Some("event_msg"), Some("task_complete" | "turn_completed" | "turn_aborted")) => {
                current_turn = None;
            }
            (Some("session_meta"), _) => {
                if let Some(payload) = record.payload {
                    evidence.session_id = payload.id;
                    evidence.session_cwd = payload.cwd;
                    if payload.base_instructions.is_some() {
                        evidence.items.push(Item {
                            id: format!("item:{line}:baseline"),
                            kind: Kind::Instruction,
                            label: "Session baseline instruction record · body withheld".into(),
                            state: State::ObservedAction,
                            source: source(path, Some(line)),
                            scope: path.to_string_lossy().into_owned(),
                            timestamp: record.timestamp.clone(),
                            content_hash: None,
                            measurement: None,
                            model: model.clone(),
                            record_hash: None,
                        });
                    }
                }
            }
            (Some("response_item"), Some("message")) => {
                let role = record
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.role.as_deref());
                if matches!(role, Some("developer" | "system")) {
                    let id = format!("item:{line}:context");
                    if let Some(turn) = current_turn {
                        evidence.turns[turn].item_ids.push(id.clone());
                    }
                    evidence.items.push(Item {
                        id,
                        kind: Kind::Instruction,
                        label: format!(
                            "{}-role context · body withheld",
                            role.unwrap_or("provider")
                        ),
                        state: State::ObservedAction,
                        source: source(path, Some(line)),
                        scope: path.to_string_lossy().into_owned(),
                        timestamp: record.timestamp.clone(),
                        content_hash: None,
                        measurement: None,
                        model: model.clone(),
                        record_hash: None,
                    });
                    continue;
                }
                if let Some(role @ ("user" | "assistant")) = role {
                    let id = format!("item:{line}");
                    if let Some(turn) = current_turn {
                        evidence.turns[turn].item_ids.push(id.clone());
                    }
                    evidence.items.push(Item {
                        id,
                        label: if role == "user" {
                            "User message".into()
                        } else {
                            "Assistant message".into()
                        },
                        kind: Kind::Message,
                        state: State::ObservedAction,
                        source: source(path, Some(line)),
                        scope: path.to_string_lossy().into_owned(),
                        timestamp: record.timestamp,
                        content_hash: None,
                        measurement: None,
                        model: model.clone(),
                        record_hash: Some(format!("{:x}", Sha256::digest(&bytes))),
                    });
                }
            }
            (Some("response_item"), Some("additional_tools")) => {
                let mut names = Vec::new();
                if let Some(tools) = record.payload.and_then(|payload| payload.tools) {
                    tool_names(tools, "", &mut names);
                }
                for (index, label) in names.into_iter().enumerate() {
                    let id = format!("item:{line}:tool:{index}");
                    if let Some(turn) = current_turn {
                        evidence.turns[turn].item_ids.push(id.clone());
                    }
                    evidence.items.push(Item {
                        id,
                        label,
                        kind: Kind::ToolDefinition,
                        state: State::Discovered,
                        source: source(path, Some(line)),
                        scope: path.to_string_lossy().into_owned(),
                        timestamp: record.timestamp.clone(),
                        content_hash: None,
                        measurement: None,
                        model: model.clone(),
                        record_hash: None,
                    });
                }
            }
            (
                Some("response_item"),
                Some("configuration_update" | "agent_message" | "compaction"),
            )
            | (Some("event_msg"), Some("thread_settings_applied")) => {
                let (kind, label) = match payload_type {
                    Some("agent_message") => (Kind::Message, "Inter-agent message"),
                    Some("compaction") => (Kind::Compaction, "Context compaction"),
                    Some("thread_settings_applied") => {
                        (Kind::Configuration, "Thread settings applied")
                    }
                    _ => (Kind::Configuration, "Configuration update"),
                };
                let id = format!("item:{line}");
                if let Some(turn) = current_turn {
                    evidence.turns[turn].item_ids.push(id.clone());
                }
                evidence.items.push(Item {
                    id,
                    label: label.into(),
                    kind,
                    state: State::ObservedAction,
                    source: source(path, Some(line)),
                    scope: path.to_string_lossy().into_owned(),
                    timestamp: record.timestamp,
                    content_hash: None,
                    measurement: None,
                    model: model.clone(),
                    record_hash: None,
                });
            }
            (Some("turn_context"), _) => {
                model = record
                    .payload
                    .as_ref()
                    .and_then(|payload| payload.model.clone());
                if model.is_some() {
                    evidence.model = model.clone();
                }
            }
            (Some("token_usage_record"), _) => {
                let Some(payload) = record.payload else {
                    continue;
                };
                let (Some(response_id), Some(usage)) = (payload.response_id, payload.usage) else {
                    continue;
                };
                if !response_usage.insert(response_id.clone()) {
                    continue;
                }
                let id = format!("usage:response:{response_id}");
                let turn = payload
                    .turn_id
                    .as_ref()
                    .and_then(|turn| explicit_turns.get(turn))
                    .copied()
                    .or(current_turn);
                if let Some(turn) = turn {
                    evidence.turns[turn].usage_ids.push(id.clone());
                }
                response_observations.push(UsageObservation {
                    id,
                    source: source(path, Some(line)),
                    timestamp: record.timestamp,
                    model: payload.model.or(model.clone()),
                    input_tokens: usage.input_tokens,
                    cached_input_tokens: usage
                        .cached_input_tokens
                        .filter(|cached| *cached <= usage.input_tokens),
                    output_tokens: usage.output_tokens,
                    coverage: "response",
                });
            }
            (Some("event_msg"), Some("token_count")) => {
                if let Some(info) = record.payload.and_then(|payload| payload.info) {
                    if info.total_token_usage.is_some() && info.total_token_usage == last_total {
                        continue;
                    }
                    if info.total_token_usage.is_some() {
                        last_total = info.total_token_usage;
                    }
                    let Some(usage) = info.last_token_usage else {
                        continue;
                    };
                    let id = format!("usage:{line}");
                    if let Some(turn) = current_turn {
                        evidence.turns[turn].usage_ids.push(id.clone());
                    }
                    evidence.usage.push(UsageObservation {
                        id,
                        source: source(path, Some(line)),
                        timestamp: record.timestamp,
                        model: model.clone(),
                        input_tokens: usage.input_tokens,
                        cached_input_tokens: usage
                            .cached_input_tokens
                            .filter(|cached| *cached <= usage.input_tokens),
                        output_tokens: usage.output_tokens,
                        coverage: if info.total_token_usage.is_some() {
                            "legacy_response"
                        } else {
                            "partial"
                        },
                    });
                }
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
                    label: if is_call {
                        record
                            .payload
                            .as_ref()
                            .and_then(|payload| payload.name.clone())
                            .unwrap_or_else(|| "Tool call".into())
                    } else {
                        "Tool result".into()
                    },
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
                    model: model.clone(),
                    record_hash: Some(format!("{:x}", Sha256::digest(&bytes))),
                });
            }
            (Some("compacted"), _) => {
                let id = format!("item:{line}");
                if let Some(turn) = current_turn {
                    evidence.turns[turn].item_ids.push(id.clone());
                }
                evidence.items.push(Item {
                    id,
                    label: "Context compaction".into(),
                    kind: Kind::Compaction,
                    state: State::ObservedAction,
                    source: source(path, Some(line)),
                    scope: path.to_string_lossy().into_owned(),
                    timestamp: record.timestamp,
                    content_hash: None,
                    measurement: None,
                    model: model.clone(),
                    record_hash: None,
                });
            }
            (
                Some(
                    "event_msg"
                    | "response_item"
                    | "world_state"
                    | "inter_agent_communication_metadata",
                ),
                _,
            ) => {}
            _ => evidence.diagnostics.push(Diagnostic {
                source: source(path, Some(line)),
                message: "unsupported record type",
            }),
        }
    }
    if !response_observations.is_empty() {
        let canonical_ids: std::collections::HashSet<_> = response_observations
            .iter()
            .map(|usage| usage.id.clone())
            .collect();
        let mut removed = std::collections::HashSet::new();
        for turn in &mut evidence.turns {
            if turn.usage_ids.iter().any(|id| canonical_ids.contains(id)) {
                turn.usage_ids.retain(|id| {
                    if canonical_ids.contains(id) {
                        true
                    } else {
                        removed.insert(id.clone());
                        false
                    }
                });
            }
        }
        evidence.usage.retain(|usage| !removed.contains(&usage.id));
        evidence.usage.extend(response_observations);
        evidence.usage.sort_by_key(|usage| usage.source.line);
    }
    Ok(evidence)
}

#[derive(Debug, Serialize)]
pub struct TextPreview {
    pub text: String,
    pub redacted: bool,
    /// Absent when redaction prevents exact original-text accounting.
    pub measurement: Option<Measurement>,
}

#[derive(Deserialize)]
pub(crate) struct ToolTextRecord {
    pub(crate) payload: ToolTextPayload,
}

#[derive(Deserialize)]
pub(crate) struct ToolTextPayload {
    arguments: Option<String>,
    input: Option<String>,
    output: Option<ToolOutput>,
    content: Option<Vec<MessageContent>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum ToolOutput {
    Text(String),
    Parts(Vec<MessageContent>),
    #[allow(dead_code)]
    Other(serde::de::IgnoredAny),
}

impl ToolOutput {
    pub(crate) fn as_single_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text.as_str()),
            _ => None,
        }
    }

    fn into_text_and_exactness(self) -> Option<(String, bool)> {
        match self {
            Self::Text(text) => Some((text, true)),
            Self::Parts(parts) => {
                if parts.is_empty() {
                    return None;
                }
                let all_text = parts.iter().all(|part| {
                    matches!(part.kind.as_str(), "input_text" | "output_text" | "text")
                        && part.text.is_some()
                });
                let texts: Vec<_> = parts
                    .into_iter()
                    .filter(|part| {
                        matches!(part.kind.as_str(), "input_text" | "output_text" | "text")
                    })
                    .filter_map(|part| part.text)
                    .collect();
                if texts.is_empty() {
                    None
                } else {
                    Some((texts.join("\n"), all_text))
                }
            }
            Self::Other(_) => None,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct MessageContent {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

/// Read only the explicitly selected action's text. Opaque structured output
/// and changed records are unavailable. Hidden reasoning is never selected.
pub fn tool_preview(item: &Item, encoding: Option<&str>) -> io::Result<Option<TextPreview>> {
    if !matches!(item.kind, Kind::ToolCall | Kind::ToolResult | Kind::Message) {
        return Ok(None);
    }
    let (Some(line), Some(expected_hash)) = (item.source.line, item.record_hash.as_deref()) else {
        return Ok(None);
    };
    let path = Path::new(&item.source.path);
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Ok(None);
    }
    let mut reader = BufReader::new(File::open(path)?);
    for _ in 1..line {
        if reader.skip_until(b'\n')? == 0 {
            return Ok(None);
        }
    }
    let mut bytes = Vec::new();
    reader
        .take((MAX_RECORD_BYTES + 1) as u64)
        .read_until(b'\n', &mut bytes)?;
    if bytes.len() > MAX_RECORD_BYTES || format!("{:x}", Sha256::digest(&bytes)) != expected_hash {
        return Ok(None);
    }
    Ok(preview_record(item, &bytes, encoding))
}

pub(crate) fn preview_record(
    item: &Item,
    bytes: &[u8],
    encoding: Option<&str>,
) -> Option<TextPreview> {
    if !matches!(item.kind, Kind::ToolCall | Kind::ToolResult | Kind::Message) {
        return None;
    }
    let record = serde_json::from_slice::<ToolTextRecord>(bytes).ok()?;
    let (text, exact) = if item.kind == Kind::ToolCall {
        (record.payload.arguments.or(record.payload.input)?, true)
    } else if item.kind == Kind::ToolResult {
        record.payload.output?.into_text_and_exactness()?
    } else {
        // Only a single explicit text part has an unambiguous exact text count.
        // Multimodal or multipart messages remain opaque.
        let text = record.payload.content.and_then(|mut parts| {
            if parts.len() != 1 {
                return None;
            }
            let part = parts.pop()?;
            if matches!(part.kind.as_str(), "input_text" | "output_text" | "text") {
                part.text
            } else {
                None
            }
        })?;
        (text, true)
    };
    let (visible, redacted) = baseline::redact(&text);
    let encoding =
        encoding.or_else(|| item.model.as_deref().and_then(baseline::encoding_for_model));
    Some(TextPreview {
        text: visible,
        redacted,
        measurement: (exact && !redacted).then(|| measure_text(&text, encoding)),
    })
}
