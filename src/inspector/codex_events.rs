//! User-visible Codex completion events and code-mode tool references.
//! These are observed executions or explicit code references, not model-input
//! attribution; provider instructions and reasoning records are never decoded.
use super::*;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    payload: Option<Box<RawValue>>,
}
#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    turn_id: Option<String>,
    model_context_window: Option<u64>,
    item: Option<Box<RawValue>>,
    call_id: Option<String>,
    message: Option<String>,
    invocation: Option<McpInvocation>,
}
#[derive(Deserialize)]
struct ItemKind {
    #[serde(rename = "type")]
    kind: String,
}
#[derive(Deserialize)]
struct VisibleMessage {
    id: Option<String>,
    content: Vec<VisiblePart>,
    phase: Option<String>,
}
#[derive(Deserialize)]
struct VisiblePart {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}
#[derive(Deserialize)]
struct Command {
    id: Option<String>,
    command: Option<Box<RawValue>>,
    cwd: Option<String>,
    exit_code: Option<i64>,
    status: Option<String>,
}
#[derive(Deserialize)]
struct McpInvocation {
    server: Option<String>,
    tool: Option<String>,
}
#[derive(Deserialize)]
struct McpCall {
    id: Option<String>,
    server: Option<String>,
    tool: Option<String>,
    status: Option<String>,
    #[serde(rename = "appName")]
    app_name: Option<String>,
    #[serde(rename = "actionName")]
    action_name: Option<String>,
}
#[derive(Deserialize)]
struct AgentActivity {
    id: Option<String>,
    kind: String,
    agent_thread_id: Option<String>,
    agent_path: Option<String>,
    model: Option<String>,
}

pub struct Projector {
    path: String,
    current_group: String,
    turn_indexes: HashMap<usize, usize>,
    current_turn: Option<usize>,
    pub completed_messages: HashSet<(String, String, String)>,
    pub extra: Vec<Card>,
    seen: HashSet<String>,
    budget: usize,
}
impl Projector {
    pub fn new(path: &Path, cards: &[Card]) -> Self {
        let turn_indexes = cards
            .iter()
            .enumerate()
            .filter(|(_, card)| card.kind == "turn")
            .filter_map(|(i, card)| Some((card.source.line?, i)))
            .collect();
        Self {
            path: path.to_string_lossy().into_owned(),
            current_group: "Observed startup / ungrouped".into(),
            turn_indexes,
            current_turn: None,
            completed_messages: HashSet::new(),
            extra: Vec::new(),
            seen: HashSet::new(),
            budget: 4 * 1024 * 1024,
        }
    }
    fn card(&self, line: usize, kind: &str, label: String, time: Option<String>) -> Card {
        let mut card = empty_card(
            format!("event:{line}"),
            kind,
            label,
            Source {
                path: self.path.clone(),
                line: Some(line),
            },
            self.current_group.clone(),
        );
        card.timestamp = time;
        card
    }
    fn text(&mut self, card: &mut Card, text: &str, encoding: Option<&str>) {
        let (visible, redacted) = baseline::redact(text);
        card.preview = Some(excerpt(&visible));
        if !redacted {
            card.measurement = Some(measure_text(text, encoding));
        }
        if visible.len() <= self.budget {
            self.budget -= visible.len();
            card.detail = Some(visible);
        }
    }
    pub fn observe(
        &mut self,
        bytes: &[u8],
        line: usize,
        cards: &mut [Card],
        encoding: Option<&str>,
    ) {
        let Ok(record) = serde_json::from_slice::<Envelope>(bytes) else {
            return;
        };
        if record.kind != "event_msg" {
            return;
        }
        let Some(payload) = record.payload else {
            return;
        };
        let Ok(event) = serde_json::from_str::<Event>(payload.get()) else {
            return;
        };
        match event.kind.as_str() {
            "task_started" | "turn_started" => {
                if let Some(&index) = self.turn_indexes.get(&line) {
                    self.current_group = cards[index].group.clone();
                    self.current_turn = Some(index);
                    cards[index].timestamp = record.timestamp;
                    cards[index].context_window = event.model_context_window;
                    cards[index].reference = event.turn_id;
                    cards[index].status = Some("Started".into());
                }
                return;
            }
            "task_complete" | "turn_completed" | "turn_aborted" => {
                if let Some(index) = self.current_turn.take() {
                    cards[index].ended = record.timestamp;
                    cards[index].status = Some(if event.kind == "turn_aborted" {
                        "Aborted".into()
                    } else {
                        "Completed".into()
                    });
                }
                self.current_group = "Observed startup / ungrouped".into();
                return;
            }
            "mcp_tool_call_end" => {
                let Some(invocation) = event.invocation else {
                    return;
                };
                let key = event.call_id.unwrap_or_else(|| format!("line:{line}"));
                if !self.seen.insert(format!("mcp:{key}")) {
                    return;
                }
                let mut card = self.card(
                    line,
                    "mcp_call",
                    format!(
                        "{} · {}",
                        invocation.server.unwrap_or_else(|| "MCP server".into()),
                        invocation.tool.unwrap_or_else(|| "Tool".into())
                    ),
                    record.timestamp,
                );
                card.status = Some("Result recorded".into());
                card.reference = Some(key);
                self.extra.push(card);
                return;
            }
            "user_message" | "agent_message" => {
                let Some(text) = event.message else {
                    return;
                };
                let user = event.kind == "user_message";
                let identity = (
                    self.current_group.clone(),
                    if user { "user" } else { "assistant" }.into(),
                    format!("{:x}", Sha256::digest(text.as_bytes())),
                );
                if !self.completed_messages.insert(identity) {
                    return;
                }
                let mut card = self.card(
                    line,
                    if user {
                        "user_prompt"
                    } else {
                        "assistant_message"
                    },
                    if user {
                        "User prompt".into()
                    } else {
                        "Assistant message".into()
                    },
                    record.timestamp,
                );
                self.text(&mut card, &text, encoding);
                self.extra.push(card);
                return;
            }
            "item_completed" => {}
            _ => return,
        }
        let Some(item) = event.item else {
            return;
        };
        let Ok(kind) = serde_json::from_str::<ItemKind>(item.get()) else {
            return;
        };
        match kind.kind.as_str() {
            "UserMessage" | "AgentMessage" => {
                let Ok(message) = serde_json::from_str::<VisibleMessage>(item.get()) else {
                    return;
                };
                let user = kind.kind == "UserMessage";
                let card_kind = if user {
                    "user_prompt"
                } else if message.phase.as_deref() == Some("final_answer") {
                    "assistant_answer"
                } else {
                    "assistant_message"
                };
                let label = if user {
                    "User prompt"
                } else if card_kind == "assistant_answer" {
                    "Assistant answer"
                } else {
                    "Assistant message"
                };
                let mut card = self.card(line, card_kind, label.into(), record.timestamp);
                card.reference = message.id;
                // Only explicit text blocks. Multiple parts are previewed
                // separately without claiming an exact combined token count.
                let parts: Vec<_> = message
                    .content
                    .into_iter()
                    .filter(|part| matches!(part.kind.as_str(), "text" | "Text"))
                    .filter_map(|part| part.text)
                    .collect();
                if parts.len() == 1 {
                    let text = &parts[0];
                    if !self.completed_messages.insert((
                        self.current_group.clone(),
                        if user { "user" } else { "assistant" }.into(),
                        format!("{:x}", Sha256::digest(text.as_bytes())),
                    )) {
                        return;
                    }
                    self.text(&mut card, text, encoding);
                } else if !parts.is_empty() {
                    let (safe, _) = baseline::redact(&parts.join("\n"));
                    card.preview = Some(excerpt(&safe));
                }
                self.extra.push(card);
            }
            "CommandExecution" => {
                let Ok(command) = serde_json::from_str::<Command>(item.get()) else {
                    return;
                };
                let key = command.id.unwrap_or_else(|| format!("line:{line}"));
                if !self.seen.insert(format!("command:{key}")) {
                    return;
                }
                let mut card = self.card(
                    line,
                    "command",
                    "Command execution".into(),
                    record.timestamp,
                );
                card.reference = Some(key);
                card.status = command
                    .status
                    .or_else(|| command.exit_code.map(|code| format!("Exit {code}")));
                if let Some(cwd) = command.cwd {
                    card.scope = cwd;
                }
                if let Some(raw) = command.command {
                    if let Ok(text) = serde_json::from_str::<String>(raw.get()) {
                        self.text(&mut card, &text, encoding);
                    } else if let Ok(parts) = serde_json::from_str::<Vec<String>>(raw.get()) {
                        self.text(&mut card, &parts.join(" "), encoding);
                    }
                }
                self.extra.push(card);
            }
            "McpToolCall" => {
                let Ok(call) = serde_json::from_str::<McpCall>(item.get()) else {
                    return;
                };
                let key = call.id.unwrap_or_else(|| format!("line:{line}"));
                if !self.seen.insert(format!("mcp:{key}")) {
                    return;
                }
                let server = call
                    .app_name
                    .or(call.server)
                    .unwrap_or_else(|| "MCP server".into());
                let tool = call
                    .action_name
                    .or(call.tool)
                    .unwrap_or_else(|| "Tool".into());
                let mut card = self.card(
                    line,
                    "mcp_call",
                    format!("{server} · {tool}"),
                    record.timestamp,
                );
                card.status = call.status;
                card.reference = Some(key);
                self.extra.push(card);
            }
            "SubAgentActivity" => {
                let Ok(agent) = serde_json::from_str::<AgentActivity>(item.get()) else {
                    return;
                };
                if !matches!(agent.kind.as_str(), "started" | "completed") {
                    return;
                }
                let nickname = agent
                    .agent_path
                    .as_deref()
                    .and_then(|path| path.rsplit('/').next())
                    .filter(|name| !name.is_empty());
                let base = if agent.kind == "started" {
                    "Subagent started"
                } else {
                    "Subagent completed"
                };
                let label = match nickname {
                    Some(name) => format!("{base} · {name}"),
                    None => base.into(),
                };
                let mut card = self.card(line, "agent", label, record.timestamp);
                card.model = agent.model;
                if agent.kind == "started" {
                    card.child_id = agent.agent_thread_id.clone();
                    card.spawn = card.child_id.is_some();
                }
                card.reference = agent.agent_thread_id.or(agent.id);
                card.status = Some(agent.kind);
                self.extra.push(card);
            }
            "ContextCompaction" => {
                self.extra.push(self.card(
                    line,
                    "compaction",
                    "Context compacted".into(),
                    record.timestamp,
                ));
            }
            _ => {} // provider reasoning and hidden records excluded
        }
    }
}

/// A lexical reference in the exec wrapper is not proof of invocation.
/// Only names, never arguments or arbitrary source text, are retained here.
pub fn referenced_tools(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for (index, _) in text.match_indices("tools.") {
        let remaining = &text[index + 6..];
        let length = remaining
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
        if length == 0 || !remaining[length..].trim_start().starts_with('(') {
            continue;
        }
        let name = &remaining[..length];
        if seen.insert(name.to_owned()) {
            names.push(name.to_owned());
        }
    }
    names
}
