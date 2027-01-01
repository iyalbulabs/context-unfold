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

#[derive(Deserialize)]
struct DeveloperPayload {
    #[serde(rename = "type")]
    kind: Option<String>,
    role: Option<String>,
    #[serde(default)]
    content: Vec<VisiblePart>,
}

pub struct Projector {
    path: String,
    current_group: String,
    turn_indexes: HashMap<usize, usize>,
    current_turn: Option<usize>,
    pub completed_messages: HashSet<(String, String, String)>,
    pub catalog_cards: Vec<Card>,
    pub extra: Vec<Card>,
    catalog_skills: Vec<(String, String)>,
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
            catalog_cards: Vec::new(),
            extra: Vec::new(),
            catalog_skills: Vec::new(),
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
    fn observe_skill_catalog(
        &mut self,
        block: &str,
        line: usize,
        timestamp: Option<String>,
        encoding: Option<&str>,
        provenance: &str,
    ) {
        let mut roots = HashMap::<String, String>::new();
        for entry in block.lines() {
            let trimmed = entry.trim();
            if let Some(rest) = trimmed.strip_prefix("- `") {
                if let Some((key, value)) = rest.split_once("` = `") {
                    if let Some(root) = value.strip_suffix('`') {
                        roots.insert(key.to_owned(), root.to_owned());
                    }
                }
            }
        }
        for (idx, entry) in block.lines().enumerate() {
            let trimmed = entry.trim();
            let Some(rest) = trimmed.strip_prefix("- ") else {
                continue;
            };
            let Some((left, file_part)) = rest.rsplit_once("(file:") else {
                continue;
            };
            let Some(raw_path) = file_part.trim().strip_suffix(')') else {
                continue;
            };
            let raw_path = raw_path.trim();
            if !raw_path.ends_with("SKILL.md") {
                continue;
            }
            let name = left
                .split(": ")
                .next()
                .unwrap_or(left)
                .trim()
                .trim_end_matches(':')
                .trim();
            if name.is_empty() {
                continue;
            }
            let resolved = if let Some((alias, suffix)) = raw_path.split_once('/') {
                if let Some(root) = roots.get(alias) {
                    format!("{root}/{suffix}")
                } else {
                    raw_path.to_owned()
                }
            } else {
                raw_path.to_owned()
            };
            if !self.seen.insert(format!(
                "catalog_skill:{name}:{resolved}:{}",
                crate::hash(trimmed)
            )) {
                continue;
            }
            let scope = Path::new(&resolved)
                .parent()
                .and_then(Path::parent)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| self.path.clone());
            let mut card = empty_card(
                format!("event:{line}:skill:{idx}"),
                "skill",
                name.to_owned(),
                Source {
                    path: self.path.clone(),
                    line: Some(line),
                },
                "Session startup · skill & tool catalog".into(),
            );
            card.state = "discovered".into();
            card.scope = scope;
            card.reference = Some(resolved.clone());
            card.timestamp = timestamp.clone();
            card.status = Some(provenance.into());
            // Measure the actual catalog entry in the authorized trace.
            // A path inside a log does not authorize reading that file.
            // Surrounding provider instructions are not rendered.
            let (safe, redacted) = baseline::redact(trimmed);
            card.preview = Some(excerpt(&safe));
            if !redacted {
                card.measurement = Some(measure_text(trimmed, encoding));
            }
            if safe.len() <= self.budget {
                self.budget -= safe.len();
                card.detail = Some(safe);
            }
            if !self
                .catalog_skills
                .iter()
                .any(|(known_name, known_path)| known_name == name && known_path == &resolved)
            {
                self.catalog_skills.push((name.to_owned(), resolved));
            }
            self.catalog_cards.push(card);
        }
    }

    fn observe_world_state(
        &mut self,
        payload: &RawValue,
        line: usize,
        timestamp: Option<String>,
        encoding: Option<&str>,
    ) {
        #[derive(Deserialize)]
        struct Snapshot {
            state: SnapshotState,
        }
        #[derive(Default, Deserialize)]
        struct SnapshotState {
            host_skills: Option<HostSkills>,
            #[serde(default)]
            tools: Option<HashMap<String, Option<serde::de::IgnoredAny>>>,
            #[serde(default)]
            top_level_tools: Option<TopLevelTools>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct HostSkills {
            body: Option<String>,
            include_instructions: Option<bool>,
        }
        #[derive(Default, Deserialize)]
        struct TopLevelTools {
            #[serde(default)]
            tools: Option<HashMap<String, Option<serde::de::IgnoredAny>>>,
            #[serde(default)]
            exec: Option<HashMap<String, Option<serde::de::IgnoredAny>>>,
        }
        let Ok(snapshot) = serde_json::from_str::<Snapshot>(payload.get()) else {
            return;
        };
        if let Some(skills) = snapshot.state.host_skills {
            if let Some(body) = skills
                .body
                .filter(|_| skills.include_instructions != Some(false))
            {
                self.observe_skill_catalog(
                    &body,
                    line,
                    timestamp.clone(),
                    encoding,
                    "Recorded world_state.host_skills catalog",
                );
            }
        }
        let top = snapshot.state.top_level_tools.unwrap_or_default();
        let names_in = |map: Option<HashMap<String, Option<serde::de::IgnoredAny>>>| {
            map.unwrap_or_default()
                .into_iter()
                .filter_map(|(key, value)| value.map(|_| key))
        };
        let mut names: Vec<_> = names_in(snapshot.state.tools)
            .chain(names_in(top.tools))
            .chain(
                names_in(top.exec).filter_map(|key| key.strip_prefix("Tool: ").map(str::to_owned)),
            )
            .collect();
        names.sort();
        names.dedup();
        for (index, name) in names.into_iter().enumerate() {
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
                || !self.seen.insert(format!("catalog_tool:{name}"))
            {
                continue;
            }
            let mut card = self.card(line, "tool_definition", name, timestamp.clone());
            card.id = format!("event:{line}:world-tool:{index}");
            card.state = "discovered".into();
            card.group = "Session startup · skill & tool catalog".into();
            card.reference = Some("Recorded world_state tool definition / namespace".into());
            self.catalog_cards.push(card);
        }
    }

    fn observe_developer_catalogs(
        &mut self,
        payload: &RawValue,
        line: usize,
        timestamp: Option<String>,
        encoding: Option<&str>,
    ) {
        let Ok(dev) = serde_json::from_str::<DeveloperPayload>(payload.get()) else {
            return;
        };
        if dev.kind.as_deref() != Some("message") || dev.role.as_deref() != Some("developer") {
            return;
        }
        for part in dev.content {
            let Some(text) = part.text.as_deref() else {
                continue;
            };
            if let Some(block) = between(text, "<skills_instructions>", "</skills_instructions>") {
                self.observe_skill_catalog(
                    block,
                    line,
                    timestamp.clone(),
                    encoding,
                    "Developer message skill catalog",
                );
            }
            if let Some(block) = between(text, "<tools>", "</tools>") {
                for (idx, entry) in block.lines().enumerate() {
                    let trimmed = entry.trim();
                    let Some(rest) = trimmed.strip_prefix("- ") else {
                        continue;
                    };
                    let name = rest.split(':').next().unwrap_or(rest).trim();
                    if name.is_empty()
                        || name.chars().any(char::is_whitespace)
                        || !self.seen.insert(format!("catalog_tool:{name}"))
                    {
                        continue;
                    }
                    let mut card = empty_card(
                        format!("event:{line}:deftool:{idx}"),
                        "tool_definition",
                        name.to_owned(),
                        Source {
                            path: self.path.clone(),
                            line: Some(line),
                        },
                        "Session startup · skill & tool catalog".into(),
                    );
                    card.state = "discovered".into();
                    card.timestamp = timestamp.clone();
                    card.reference =
                        Some("Deferred tool namespace in session <tools> catalog".into());
                    self.catalog_cards.push(card);
                }
            }
        }
    }

    pub(crate) fn observe_skill_reference(
        &mut self,
        command_text: &str,
        line: usize,
        time: Option<String>,
        completed_read_command: bool,
    ) {
        let mut matches: Vec<_> = self
            .catalog_skills
            .iter()
            .filter(|(_, path)| command_text.contains(path.as_str()))
            .cloned()
            .collect();
        for path in super::referenced_context_paths(command_text) {
            if !path.ends_with("SKILL.md") || matches.iter().any(|(_, known)| known == &path) {
                continue;
            }
            if let Some(name) = Path::new(&path).parent().and_then(Path::file_name) {
                matches.push((name.to_string_lossy().into_owned(), path));
            }
        }
        for (index, path) in super::referenced_context_paths(command_text)
            .into_iter()
            .filter(|path| !path.ends_with("SKILL.md"))
            .enumerate()
        {
            let mut card = self.card(
                line,
                "instruction",
                path.rsplit('/').next().unwrap_or(&path).into(),
                time.clone(),
            );
            card.id = format!("event:{line}:instruction:{index}");
            card.reference = Some(path);
            card.state = if completed_read_command {
                "observed"
            } else {
                "referenced"
            }
            .into();
            card.status = completed_read_command.then(|| "Read".into());
            self.extra.push(card);
        }
        for (idx, (name, resolved)) in matches.into_iter().enumerate() {
            let state = if completed_read_command {
                "observed"
            } else {
                "referenced"
            };
            if !self.seen.insert(format!("skill:{state}:{line}:{resolved}")) {
                continue;
            }
            let mut card = self.card(line, "skill", name, time.clone());
            card.id = format!("event:{line}:skill_{state}:{idx}");
            card.state = state.into();
            card.status = completed_read_command.then(|| "Read".into());
            card.reference = Some(resolved);
            card.preview = Some(if completed_read_command {
                "Successful recorded read command references this SKILL.md; loaded text and model inclusion are unverified".into()
            } else {
                "SKILL.md path referenced in recorded code; execution or activation is unverified"
                    .into()
            });
            self.extra.push(card);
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
        if record.kind == "world_state" {
            if let Some(payload) = record.payload.as_deref() {
                self.observe_world_state(payload, line, record.timestamp, encoding);
            }
            return;
        }
        if record.kind == "response_item" {
            if let Some(payload) = record.payload.as_deref() {
                self.observe_developer_catalogs(payload, line, record.timestamp, encoding);
            }
            return;
        }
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
                let identity = invocation
                    .server
                    .as_deref()
                    .zip(invocation.tool.as_deref())
                    .map(|(server, tool)| mcp_identity(server, tool));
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
                card.tool_identity = identity;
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
                let successful = command.exit_code == Some(0);
                card.status = command
                    .status
                    .or_else(|| command.exit_code.map(|code| format!("Exit {code}")));
                if let Some(cwd) = command.cwd {
                    card.scope = cwd;
                }
                if let Some(raw) = command.command {
                    if let Ok(text) = serde_json::from_str::<String>(raw.get()) {
                        self.observe_skill_reference(
                            &text,
                            line,
                            card.timestamp.clone(),
                            successful && read_command(&text),
                        );
                        self.text(&mut card, &text, encoding);
                    } else if let Ok(parts) = serde_json::from_str::<Vec<String>>(raw.get()) {
                        let joined = parts.join(" ");
                        self.observe_skill_reference(
                            &joined,
                            line,
                            card.timestamp.clone(),
                            successful && read_command(&joined),
                        );
                        self.text(&mut card, &joined, encoding);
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
                let identity = call
                    .server
                    .as_deref()
                    .zip(call.tool.as_deref())
                    .map(|(server, tool)| mcp_identity(server, tool));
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
                card.tool_identity = identity;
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
            "Extension" => {
                #[derive(Deserialize)]
                struct ExtensionEvent {
                    id: Option<String>,
                    kind: Option<String>,
                }
                if let Ok(event) = serde_json::from_str::<ExtensionEvent>(item.get()) {
                    let Some(kind) = event.kind else {
                        return;
                    };
                    let key = event.id.unwrap_or_else(|| format!("line:{line}"));
                    if !self.seen.insert(format!("extension:{key}")) {
                        return;
                    }
                    let mut card = self.card(line, "extension_call", kind, record.timestamp);
                    card.reference = Some(key);
                    card.status = Some("Completed".into());
                    self.extra.push(card);
                }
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

fn mcp_identity(server: &str, tool: &str) -> String {
    format!("mcp__{server}__{}", tool.replace('.', "_"))
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(&text[start..end])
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

fn read_command(text: &str) -> bool {
    text.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .any(|part| {
            matches!(
                part,
                "cat" | "sed" | "head" | "tail" | "less" | "rg" | "grep"
            )
        })
}
