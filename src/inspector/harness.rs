//! Adapters for supported persisted harness histories. Only allowlisted text
//! fields are decoded; system messages and reasoning blocks are excluded.
use super::*;
use serde_json::value::RawValue;

const MAX_LINE: u64 = 4 * 1024 * 1024;
const DETAIL_BUDGET: usize = 4 * 1024 * 1024;

struct Builder {
    session: Session,
    cards: Vec<Card>,
    encoding: Option<String>,
    budget: usize,
    turns: HashMap<String, String>,
    calls: HashMap<String, usize>,
    diagnostics: Vec<String>,
}
impl Builder {
    fn new(session: Session, encoding: Option<String>) -> Self {
        Self {
            session,
            cards: Vec::new(),
            encoding,
            budget: DETAIL_BUDGET,
            turns: HashMap::new(),
            calls: HashMap::new(),
            diagnostics: Vec::new(),
        }
    }
    #[allow(clippy::too_many_arguments)] // Keep provenance and event fields explicit at each adapter call.
    fn card(
        &self,
        id: String,
        kind: &str,
        label: String,
        line: Option<usize>,
        group: &str,
        time: Option<String>,
        model: Option<String>,
    ) -> Card {
        let mut card = empty_card(
            id,
            kind,
            label,
            Source {
                path: self.session.path.to_string_lossy().into_owned(),
                line,
            },
            group.into(),
        );
        card.timestamp = time;
        card.model = model;
        card
    }
    fn turn(&mut self, id: &str, line: usize, time: Option<String>) -> String {
        if let Some(group) = self.turns.get(id) {
            return group.clone();
        }
        let group = format!("Turn {}", self.turns.len() + 1);
        let card = self.card(
            format!("turn:{id}"),
            "turn",
            group.clone(),
            Some(line),
            &group,
            time,
            None,
        );
        self.cards.push(card);
        self.turns.insert(id.into(), group.clone());
        group
    }
    fn text(&mut self, card: &mut Card, text: &str) {
        let (text, redacted) = baseline::redact(text);
        card.preview = Some(excerpt(&text));
        if !redacted {
            card.measurement = Some(measure_text(
                &text,
                self.encoding
                    .as_deref()
                    .or_else(|| card.model.as_deref().and_then(baseline::encoding_for_model)),
            ));
        }
        if text.len() <= self.budget {
            self.budget -= text.len();
            card.detail = Some(text);
        }
    }
    fn call(&mut self, card: Card, call_id: Option<&str>) {
        if let Some(id) = call_id {
            if self.calls.contains_key(id) {
                return;
            }
            self.calls.insert(id.into(), self.cards.len());
        }
        self.cards.push(card);
    }
    fn result(&mut self, mut card: Card, call_id: Option<&str>) {
        if let Some(index) = call_id.and_then(|id| self.calls.get(id)).copied() {
            card.related.push(self.cards[index].id.clone());
            self.cards[index].related.push(card.id.clone());
        }
        self.cards.push(card);
    }
    fn finish(self) -> Document {
        Document {
            session: self.session,
            cards: self.cards,
            diagnostics: self.diagnostics,
            baseline: Evidence::default(),
            observed: Evidence::default(),
            encoding: self.encoding,
            inline_children: HashMap::new(),
            child_spend: Vec::new(),
        }
    }
}

fn records(path: &Path, mut consume: impl FnMut(usize, &[u8])) -> io::Result<()> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut line = 0;
    loop {
        let mut bytes = Vec::new();
        if reader
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut bytes)?
            == 0
        {
            break;
        }
        line += 1;
        if bytes.len() as u64 > MAX_LINE {
            if !bytes.ends_with(b"\n") {
                reader.skip_until(b'\n')?;
            }
            continue;
        }
        consume(line, &bytes);
    }
    Ok(())
}
fn decode<T: for<'de> Deserialize<'de>>(raw: &RawValue) -> Option<T> {
    serde_json::from_str(raw.get()).ok()
}
fn raw_text(raw: &RawValue) -> String {
    serde_json::from_str::<String>(raw.get()).unwrap_or_else(|_| raw.get().to_owned())
}

#[derive(Deserialize)]
struct CliEnvelope {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
    timestamp: Option<String>,
    data: Box<RawValue>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliData {
    turn_id: Option<String>,
    model: Option<String>,
    selected_model: Option<String>,
    content: Option<String>,
    tool_call_id: Option<String>,
    tool_name: Option<String>,
    arguments: Option<Box<RawValue>>,
    result: Option<CliResult>,
    name: Option<String>,
    usage: Option<CliUsage>,
    agent_name: Option<String>,
    agent_display_name: Option<String>,
    path: Option<String>,
    tools: Option<Box<RawValue>>,
}
#[derive(Deserialize)]
struct CliResult {
    content: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliUsage {
    model: Option<String>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    service_request_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolName {
    name: Option<String>,
    tool_name: Option<String>,
}

pub fn copilot_cli(session: Session, encoding: Option<String>) -> io::Result<Document> {
    let mut builder = Builder::new(session.clone(), encoding);
    let mut events = HashSet::new();
    let mut usage_ids = HashSet::new();
    let mut model = None;
    let mut group = "Observed startup / ungrouped".to_owned();
    records(&session.path, |line, bytes| {
        let Ok(record) = serde_json::from_slice::<CliEnvelope>(bytes) else {
            return;
        };
        if !matches!(
            record.kind.as_str(),
            "session.start"
                | "assistant.turn_start"
                | "user.message"
                | "assistant.message"
                | "tool.execution_start"
                | "tool.execution_complete"
                | "instruction.update"
                | "session.tool_baseline"
                | "session.usage_record"
                | "session.compaction_complete"
                | "skill.invoked"
                | "subagent.started"
                | "subagent.completed"
                | "subagent.failed"
        ) {
            return;
        }
        // Decode only known fields. Instruction and tool-baseline records are
        // metadata-only and their potentially provider-owned body is not read.
        if !events.insert(record.id.clone().unwrap_or_else(|| format!("line:{line}"))) {
            return;
        }
        let data: CliData = if record.kind == "instruction.update" {
            #[derive(Deserialize)]
            struct Instruction {
                name: Option<String>,
            }
            CliData {
                name: decode::<Instruction>(&record.data).and_then(|value| value.name),
                ..Default::default()
            }
        } else {
            let Some(data) = decode(&record.data) else {
                return;
            };
            data
        };
        let id = record.id.unwrap_or_else(|| format!("line:{line}"));
        if record.kind == "session.start" {
            model = data.selected_model;
            return;
        }
        if let Some(value) = data.model.clone() {
            model = Some(value);
        }
        if record.kind == "assistant.turn_start" {
            if builder.turns.is_empty() {
                group = builder.turn(
                    data.turn_id.as_deref().unwrap_or(&id),
                    line,
                    record.timestamp,
                );
            } else if let Some(turn_id) = data.turn_id {
                builder
                    .turns
                    .entry(turn_id)
                    .or_insert_with(|| group.clone());
            }
            return;
        }
        if record.kind == "user.message"
            && data
                .content
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        {
            let turn_key = format!("user:{id}");
            group = builder.turn(&turn_key, line, record.timestamp.clone());
            if let Some(turn_id) = &data.turn_id {
                builder.turns.insert(turn_id.clone(), group.clone());
            }
        }
        let group = data
            .turn_id
            .as_ref()
            .and_then(|turn| builder.turns.get(turn))
            .cloned()
            .unwrap_or_else(|| group.clone());
        let mut card = match record.kind.as_str() {
            "user.message" | "assistant.message" => {
                let Some(content) = data
                    .content
                    .as_deref()
                    .filter(|text| !text.trim().is_empty())
                else {
                    return;
                };
                let mut card = builder.card(
                    id,
                    "message",
                    if record.kind == "user.message" {
                        "User message".into()
                    } else {
                        "Assistant message".into()
                    },
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                builder.text(&mut card, content);
                card
            }
            "tool.execution_start" => {
                let mut card = builder.card(
                    id,
                    "tool_call",
                    data.tool_name.unwrap_or_else(|| "Tool call".into()),
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                if let Some(args) = data.arguments {
                    builder.text(&mut card, &raw_text(&args));
                }
                builder.call(card, data.tool_call_id.as_deref());
                return;
            }
            "tool.execution_complete" => {
                let mut card = builder.card(
                    id,
                    "tool_result",
                    "Tool result".into(),
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                if let Some(content) = data.result.and_then(|result| result.content) {
                    builder.text(&mut card, &content);
                }
                builder.result(card, data.tool_call_id.as_deref());
                return;
            }
            "instruction.update" => builder.card(
                id,
                "instruction",
                data.name.unwrap_or_else(|| "Instruction update".into()),
                Some(line),
                &group,
                record.timestamp,
                model.clone(),
            ),
            "session.tool_baseline" => {
                if let Some(tools) = data.tools.and_then(|raw| decode::<Vec<ToolName>>(&raw)) {
                    for (index, tool) in tools.into_iter().enumerate() {
                        if let Some(name) = tool.name.or(tool.tool_name) {
                            let mut card = builder.card(
                                format!("{id}:tool:{index}"),
                                "tool_definition",
                                name,
                                Some(line),
                                &group,
                                record.timestamp.clone(),
                                model.clone(),
                            );
                            card.state = "discovered".into();
                            builder.cards.push(card);
                        }
                    }
                }
                return;
            }
            "skill.invoked" => {
                let mut card = builder.card(
                    id,
                    "skill",
                    data.name.unwrap_or_else(|| "Activated skill".into()),
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                card.reference = data.path;
                if let Some(content) = data.content {
                    builder.text(&mut card, &content);
                }
                card
            }
            "subagent.started" => {
                let mut card = builder.card(
                    id.clone(),
                    "agent",
                    data.agent_display_name
                        .or(data.agent_name)
                        .unwrap_or_else(|| "Subagent".into()),
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                if let Some(call_id) = data.tool_call_id {
                    card.child_id = Some(format!("copilot-spawn:{call_id}"));
                    card.spawn = true;
                    if let Some(index) = builder.calls.get(&call_id).copied() {
                        card.related.push(builder.cards[index].id.clone());
                        builder.cards[index].related.push(id);
                    }
                }
                card
            }
            "subagent.completed" | "subagent.failed" => {
                let mut card = builder.card(
                    id,
                    "agent",
                    if record.kind == "subagent.completed" {
                        "Subagent completed".into()
                    } else {
                        "Subagent failed".into()
                    },
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                if let Some(call_id) = data.tool_call_id {
                    if let Some(index) = builder.calls.get(&call_id).copied() {
                        card.related.push(builder.cards[index].id.clone());
                    }
                }
                card
            }
            "session.usage_record" => {
                let Some(usage) = data.usage else {
                    return;
                };
                if !usage_ids.insert(
                    usage
                        .service_request_id
                        .clone()
                        .unwrap_or_else(|| id.clone()),
                ) {
                    return;
                }
                let mut card = builder.card(
                    id,
                    "usage",
                    "Reported API usage".into(),
                    Some(line),
                    &group,
                    record.timestamp,
                    usage.model.or(model.clone()),
                );
                card.usage = Some(Usage {
                    input: usage.input_tokens,
                    output: usage.output_tokens,
                    cached: usage
                        .cache_read_tokens
                        .filter(|cached| usage.input_tokens.is_some_and(|input| *cached <= input)),
                    scope: "Copilot CLI reported API usage",
                });
                card
            }
            _ => builder.card(
                id,
                "compaction",
                "Context compaction".into(),
                Some(line),
                &group,
                record.timestamp,
                model.clone(),
            ),
        };
        if card.kind == "instruction" {
            card.reference = Some("Instruction update metadata; body withheld".into());
        }
        builder.cards.push(card);
    })?;
    builder.diagnostics.push(
        "Copilot CLI event history; provider instructions and all reasoning are excluded".into(),
    );
    Ok(builder.finish())
}

#[derive(Deserialize)]
struct ChatPatch {
    kind: u32,
    #[serde(default)]
    k: Vec<serde_json::Value>,
    v: Box<RawValue>,
}
#[derive(Deserialize)]
struct ChatSnapshot {
    #[serde(default)]
    requests: Vec<ChatRequest>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatRequest {
    request_id: Option<String>,
    timestamp: Option<u64>,
    model_id: Option<String>,
    message: Option<ChatMessage>,
    #[serde(default)]
    response: Vec<ChatPart>,
    completion_tokens: Option<u64>,
}
#[derive(Deserialize)]
struct ChatMessage {
    text: Option<String>,
}
#[derive(Deserialize)]
struct ChatPart {
    kind: Option<String>,
    value: Option<Box<RawValue>>,
    #[serde(rename = "toolCallId")]
    tool_call_id: Option<String>,
    #[serde(rename = "toolId")]
    tool_id: Option<String>,
    #[serde(rename = "generatedTitle")]
    generated_title: Option<String>,
    name: Option<String>,
    #[serde(rename = "isComplete")]
    is_complete: Option<bool>,
}
struct HistoryRequest {
    request: ChatRequest,
    line: usize,
    part_lines: Vec<usize>,
}
impl HistoryRequest {
    fn new(request: ChatRequest, line: usize) -> Self {
        let part_lines = vec![line; request.response.len()];
        Self {
            request,
            line,
            part_lines,
        }
    }
}
fn millis(value: Option<u64>) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(value?.try_into().ok()?).map(|time| time.to_rfc3339())
}

pub fn vscode_chat(session: Session, encoding: Option<String>) -> io::Result<Document> {
    let mut requests = Vec::<HistoryRequest>::new();
    let mut incomplete = 0;
    records(&session.path, |line, bytes| {
        let Ok(patch) = serde_json::from_slice::<ChatPatch>(bytes) else {
            incomplete += 1;
            return;
        };
        if patch.kind == 0 {
            if let Some(snapshot) = decode::<ChatSnapshot>(&patch.v) {
                requests = snapshot
                    .requests
                    .into_iter()
                    .map(|request| HistoryRequest::new(request, line))
                    .collect();
            }
            return;
        }
        if patch.k.first().and_then(|key| key.as_str()) != Some("requests") {
            return;
        }
        if patch.k.len() == 1 {
            if let Some(added) = decode::<Vec<ChatRequest>>(&patch.v) {
                if patch.kind == 1 {
                    requests.clear();
                }
                requests.extend(
                    added
                        .into_iter()
                        .map(|request| HistoryRequest::new(request, line)),
                );
            }
            return;
        }
        let Some(index) = patch
            .k
            .get(1)
            .and_then(|key| key.as_u64())
            .and_then(|index| usize::try_from(index).ok())
        else {
            return;
        };
        let Some(request) = requests.get_mut(index) else {
            incomplete += 1;
            return;
        };
        match patch.k.get(2).and_then(|key| key.as_str()) {
            Some("response") if patch.k.len() == 3 => {
                if let Some(parts) = decode::<Vec<ChatPart>>(&patch.v) {
                    if patch.kind == 1 {
                        request.request.response.clear();
                        request.part_lines.clear();
                    }
                    request
                        .part_lines
                        .extend(std::iter::repeat_n(line, parts.len()));
                    request.request.response.extend(parts);
                }
            }
            Some("response") if patch.k.len() == 4 && patch.kind == 1 => {
                if let (Some(index), Some(part)) = (
                    patch.k[3]
                        .as_u64()
                        .and_then(|index| usize::try_from(index).ok()),
                    decode::<ChatPart>(&patch.v),
                ) {
                    if let Some(existing) = request.request.response.get_mut(index) {
                        *existing = part;
                        request.part_lines[index] = line;
                    }
                }
            }
            Some("completionTokens") => {
                request.request.completion_tokens = decode(&patch.v);
            }
            _ => {}
        }
    })?;
    let mut builder = Builder::new(session, encoding);
    for (index, history) in requests.into_iter().enumerate() {
        let request = history.request;
        let id = request
            .request_id
            .unwrap_or_else(|| format!("request:{index}"));
        let time = millis(request.timestamp);
        let group = builder.turn(&id, history.line, time.clone());
        let model = request
            .model_id
            .map(|model| model.rsplit('/').next().unwrap_or(&model).to_owned());
        if let Some(text) = request.message.and_then(|message| message.text) {
            let mut card = builder.card(
                format!("{id}:user"),
                "message",
                "User message".into(),
                Some(history.line),
                &group,
                time.clone(),
                model.clone(),
            );
            builder.text(&mut card, &text);
            builder.cards.push(card);
        }
        for (part_index, part) in request.response.into_iter().enumerate() {
            let line = history
                .part_lines
                .get(part_index)
                .copied()
                .unwrap_or(history.line);
            let part_id = format!("{id}:part:{part_index}");
            match part.kind.as_deref() {
                Some("toolInvocationSerialized" | "toolInvocation") => {
                    let title = part
                        .tool_id
                        .or(part.generated_title)
                        .unwrap_or_else(|| "Tool invocation".into());
                    let mut card = builder.card(
                        part_id,
                        "tool_call",
                        title,
                        Some(line),
                        &group,
                        time.clone(),
                        model.clone(),
                    );
                    if part.is_complete == Some(true) {
                        card.reference = Some(
                            "Saved tool invocation marked complete; result body unavailable".into(),
                        );
                    }
                    builder.call(card, part.tool_call_id.as_deref());
                }
                Some("inlineReference") => {
                    let card = builder.card(
                        part_id,
                        "file",
                        part.name.unwrap_or_else(|| "File reference".into()),
                        Some(line),
                        &group,
                        time.clone(),
                        model.clone(),
                    );
                    builder.cards.push(card);
                }
                None | Some("markdownContent") => {
                    // Markdown content is user-visible assistant output.
                    if let Some(text) = part.value.as_deref().and_then(decode::<String>) {
                        let mut card = builder.card(
                            part_id,
                            "message",
                            "Assistant message".into(),
                            Some(line),
                            &group,
                            time.clone(),
                            model.clone(),
                        );
                        builder.text(&mut card, &text);
                        builder.cards.push(card);
                    }
                }
                _ => {} // thinking, edit internals, confirmations and protected content stay opaque
            }
        }
        if let Some(output) = request.completion_tokens {
            let mut card = builder.card(
                format!("{id}:usage"),
                "usage",
                "Saved completion tokens".into(),
                Some(history.line),
                &group,
                time,
                model,
            );
            card.usage = Some(Usage {
                input: None,
                output: Some(output),
                cached: None,
                scope: "Saved chat history · input context not captured",
            });
            builder.cards.push(card);
        }
    }
    builder.diagnostics.push("VS Code saved chat history: request context, tool result bodies and some patch types may be unavailable".into());
    if incomplete > 0 {
        builder
            .diagnostics
            .push(format!("{incomplete} incomplete or unsupported records"));
    }
    Ok(builder.finish())
}

#[derive(Deserialize)]
struct ClaudeRecord {
    #[serde(rename = "type")]
    kind: String,
    uuid: Option<String>,
    timestamp: Option<String>,
    message: Option<ClaudeMessage>,
}
#[derive(Deserialize)]
struct ClaudeMessage {
    model: Option<String>,
    id: Option<String>,
    content: Option<Box<RawValue>>,
    usage: Option<ClaudeUsage>,
}
#[derive(Deserialize)]
struct ClaudeUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
}
#[derive(Deserialize)]
struct ClaudeBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    id: Option<String>,
    name: Option<String>,
    input: Option<Box<RawValue>>,
    tool_use_id: Option<String>,
    content: Option<Box<RawValue>>,
}
pub fn claude(session: Session, encoding: Option<String>) -> io::Result<Document> {
    let mut builder = Builder::new(session.clone(), encoding);
    let mut group = "Observed startup / ungrouped".to_owned();
    let mut usage_ids = HashSet::new();
    let mut model = None;
    records(&session.path, |line, bytes| {
        let Ok(record) = serde_json::from_slice::<ClaudeRecord>(bytes) else {
            return;
        };
        if !matches!(record.kind.as_str(), "user" | "assistant") {
            return;
        }
        let id = record.uuid.unwrap_or_else(|| format!("line:{line}"));
        let Some(message) = record.message else {
            return;
        };
        let Some(content) = message.content else {
            return;
        };
        if let Some(value) = message.model {
            model = Some(value);
        }
        let blocks = decode::<Vec<ClaudeBlock>>(&content);
        let is_prompt = record.kind == "user"
            && (decode::<String>(&content).is_some()
                || blocks
                    .as_ref()
                    .is_some_and(|blocks| blocks.iter().any(|block| block.kind == "text")));
        if is_prompt {
            group = builder.turn(&id, line, record.timestamp.clone());
        }
        if let Some(text) = decode::<String>(&content) {
            let mut card = builder.card(
                id.clone(),
                "message",
                if record.kind == "user" {
                    "User message".into()
                } else {
                    "Assistant message".into()
                },
                Some(line),
                &group,
                record.timestamp.clone(),
                model.clone(),
            );
            builder.text(&mut card, &text);
            builder.cards.push(card);
        } else if let Some(blocks) = blocks {
            for (index, block) in blocks.into_iter().enumerate() {
                let block_id = format!("{id}:{index}");
                match block.kind.as_str() {
                    "text" => {
                        if let Some(text) = block.text {
                            let mut card = builder.card(
                                block_id,
                                "message",
                                if record.kind == "user" {
                                    "User message".into()
                                } else {
                                    "Assistant message".into()
                                },
                                Some(line),
                                &group,
                                record.timestamp.clone(),
                                model.clone(),
                            );
                            builder.text(&mut card, &text);
                            builder.cards.push(card);
                        }
                    }
                    "tool_use" => {
                        let mut card = builder.card(
                            block_id,
                            "tool_call",
                            block.name.unwrap_or_else(|| "Tool call".into()),
                            Some(line),
                            &group,
                            record.timestamp.clone(),
                            model.clone(),
                        );
                        if let Some(input) = block.input {
                            builder.text(&mut card, &raw_text(&input));
                        }
                        builder.call(card, block.id.as_deref());
                    }
                    "tool_result" => {
                        let mut card = builder.card(
                            block_id,
                            "tool_result",
                            "Tool result".into(),
                            Some(line),
                            &group,
                            record.timestamp.clone(),
                            model.clone(),
                        );
                        if let Some(text) = block.content.as_deref().and_then(decode::<String>) {
                            builder.text(&mut card, &text);
                        }
                        builder.result(card, block.tool_use_id.as_deref());
                    }
                    _ => {}
                }
            }
        }
        if let Some(usage) = message.usage {
            let usage_id = message.id.unwrap_or(id);
            if usage_ids.insert(usage_id.clone()) {
                let mut card = builder.card(
                    format!("usage:{usage_id}"),
                    "usage",
                    "Reported Claude usage".into(),
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                let input = usage.input_tokens.map(|input| {
                    input
                        + usage.cache_read_input_tokens.unwrap_or(0)
                        + usage.cache_creation_input_tokens.unwrap_or(0)
                });
                card.usage = Some(Usage {
                    input,
                    output: usage.output_tokens,
                    cached: usage.cache_read_input_tokens,
                    scope: "Reported Claude input plus cache read/write components",
                });
                builder.cards.push(card);
            }
        }
    })?;
    builder
        .diagnostics
        .push("Claude transcript history; thinking and protected instructions excluded".into());
    Ok(builder.finish())
}

#[derive(Deserialize)]
struct GeminiRecord {
    #[serde(default)]
    messages: Vec<GeminiMessage>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiMessage {
    id: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    content: Option<Box<RawValue>>,
    model: Option<String>,
    #[serde(default)]
    tool_calls: Vec<GeminiTool>,
    tokens: Option<GeminiUsage>,
}
#[derive(Deserialize)]
struct GeminiTool {
    id: Option<String>,
    name: Option<String>,
    args: Option<Box<RawValue>>,
    result: Option<Box<RawValue>>,
}
#[derive(Deserialize)]
struct GeminiUsage {
    input: Option<u64>,
    output: Option<u64>,
    cached: Option<u64>,
}
pub fn gemini(session: Session, encoding: Option<String>) -> io::Result<Document> {
    let record: GeminiRecord = serde_json::from_reader(BufReader::new(File::open(&session.path)?))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "unsupported Gemini session"))?;
    let mut builder = Builder::new(session, encoding);
    let mut group = "Observed startup / ungrouped".to_owned();
    for (index, message) in record.messages.into_iter().enumerate() {
        if !matches!(message.kind.as_str(), "user" | "gemini") {
            continue;
        }
        let id = message.id.unwrap_or_else(|| format!("message:{index}"));
        if message.kind == "user" {
            group = builder.turn(&id, index + 1, message.timestamp.clone());
        }
        if let Some(text) = message.content.as_deref().and_then(decode::<String>) {
            let mut card = builder.card(
                id.clone(),
                "message",
                if message.kind == "user" {
                    "User message".into()
                } else {
                    "Assistant message".into()
                },
                None,
                &group,
                message.timestamp.clone(),
                message.model.clone(),
            );
            card.reference = Some(format!("messages[{index}]"));
            builder.text(&mut card, &text);
            builder.cards.push(card);
        }
        for (tool_index, tool) in message.tool_calls.into_iter().enumerate() {
            let call_id = tool.id.unwrap_or_else(|| format!("{id}:tool:{tool_index}"));
            let mut card = builder.card(
                call_id.clone(),
                "tool_call",
                tool.name.unwrap_or_else(|| "Tool call".into()),
                None,
                &group,
                message.timestamp.clone(),
                message.model.clone(),
            );
            card.reference = Some(format!("messages[{index}].toolCalls[{tool_index}]"));
            if let Some(args) = tool.args {
                builder.text(&mut card, &raw_text(&args));
            }
            builder.call(card, Some(&call_id));
            if let Some(text) = tool.result.as_deref().and_then(decode::<String>) {
                let mut card = builder.card(
                    format!("{call_id}:result"),
                    "tool_result",
                    "Tool result".into(),
                    None,
                    &group,
                    message.timestamp.clone(),
                    message.model.clone(),
                );
                builder.text(&mut card, &text);
                builder.result(card, Some(&call_id));
            }
        }
        if let Some(usage) = message.tokens {
            let mut card = builder.card(
                format!("{id}:usage"),
                "usage",
                "Reported Gemini usage".into(),
                None,
                &group,
                message.timestamp,
                message.model,
            );
            card.usage = Some(Usage {
                input: usage.input,
                output: usage.output,
                cached: usage
                    .cached
                    .filter(|cached| usage.input.is_some_and(|input| *cached <= input)),
                scope: "Gemini recorded message usage",
            });
            builder.cards.push(card);
        }
    }
    builder.diagnostics.push(
        "Gemini saved history; thought summaries and structured unsupported content excluded"
            .into(),
    );
    Ok(builder.finish())
}

pub fn opaque(session: Session, encoding: Option<String>) -> Document {
    let mut builder = Builder::new(session, encoding);
    builder.diagnostics.push("Found a local harness session record, but this format has no validated decoder. Its contents have not been opened.".into());
    builder.finish()
}
