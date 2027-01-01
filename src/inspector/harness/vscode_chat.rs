//! Provider-specific persisted history adapter.
use super::*;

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
    prompt_tokens: Option<u64>,
    #[serde(default)]
    is_system_initiated: bool,
    #[serde(default)]
    prompt_token_details: Vec<ChatTokenDetail>,
    #[serde(default)]
    variable_data: ChatVariables,
    #[serde(default)]
    content_references: Vec<ChatContentReference>,
}
#[derive(Default, Deserialize)]
struct ChatVariables {
    #[serde(default)]
    variables: Vec<ChatVariable>,
}
#[derive(Deserialize)]
struct ChatVariable {
    kind: Option<String>,
    name: Option<String>,
    value: Option<Box<RawValue>>,
}
#[derive(Deserialize)]
struct ChatContentReference {
    reference: Option<Box<RawValue>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatUri {
    path: Option<String>,
    fs_path: Option<String>,
    scheme: Option<String>,
}
impl ChatUri {
    fn file_path(self) -> Option<String> {
        if self
            .scheme
            .as_deref()
            .is_some_and(|scheme| scheme != "file")
        {
            return None;
        }
        self.fs_path.or(self.path)
    }
}
fn elements<'a>(text: &'a str, tag: &str) -> impl Iterator<Item = &'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    text.split(&open)
        .skip(1)
        .filter_map(|part| part.split_once(&close).map(|(body, _)| body.trim()))
        .collect::<Vec<_>>()
        .into_iter()
}
fn context_file_kind(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next()?;
    if name == "SKILL.md" {
        Some("skill")
    } else if matches!(
        name,
        "AGENTS.md" | "AGENTS.override.md" | "CLAUDE.md" | "GEMINI.md" | "copilot-instructions.md"
    ) || name.ends_with(".instructions.md")
    {
        Some("instruction")
    } else {
        None
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatTokenDetail {
    label: Option<String>,
    category: Option<String>,
    percentage_of_prompt: Option<f64>,
}
#[derive(Deserialize)]
struct ChatMessage {
    text: Option<String>,
}
#[derive(Deserialize)]
struct ChatMessageValue {
    value: Option<String>,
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
    #[serde(rename = "toolSpecificData")]
    tool_specific_data: Option<Box<RawValue>>,
    #[serde(rename = "invocationMessage")]
    invocation_message: Option<Box<RawValue>>,
}
struct HistoryRequest {
    request: ChatRequest,
    line: usize,
    part_lines: Vec<usize>,
    usage_line: usize,
    prompt_usage_line: usize,
    output_usage_line: usize,
    details_line: usize,
    variables_line: usize,
    references_line: usize,
}
impl HistoryRequest {
    fn new(request: ChatRequest, line: usize) -> Self {
        let part_lines = vec![line; request.response.len()];
        Self {
            request,
            line,
            part_lines,
            usage_line: line,
            prompt_usage_line: line,
            output_usage_line: line,
            details_line: line,
            variables_line: line,
            references_line: line,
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
            Some("variableData") if patch.k.len() == 3 => {
                if let Some(value) = decode::<ChatVariables>(&patch.v) {
                    request.request.variable_data = value;
                    request.variables_line = line;
                }
            }
            Some("variableData")
                if patch.k.get(3).and_then(|key| key.as_str()) == Some("variables") =>
            {
                if let Some(value) = decode::<Vec<ChatVariable>>(&patch.v) {
                    if patch.kind == 1 {
                        request.request.variable_data.variables.clear();
                    }
                    request.request.variable_data.variables.extend(value);
                    request.variables_line = line;
                }
            }
            Some("contentReferences") => {
                if let Some(value) = decode::<Vec<ChatContentReference>>(&patch.v) {
                    if patch.kind == 1 {
                        request.request.content_references.clear();
                    }
                    request.request.content_references.extend(value);
                    request.references_line = line;
                }
            }
            Some("completionTokens") => {
                request.request.completion_tokens = decode(&patch.v);
                request.usage_line = line;
                request.output_usage_line = line;
            }
            Some("promptTokens") => {
                request.request.prompt_tokens = decode(&patch.v);
                request.usage_line = line;
                request.prompt_usage_line = line;
            }
            Some("promptTokenDetails") => {
                request.request.prompt_token_details = decode(&patch.v).unwrap_or_default();
                request.details_line = line;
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
        if request.is_system_initiated {
            if let Some(marker) = builder.cards.last_mut() {
                marker.status = Some("System initiated".into());
            }
        }
        let model = request
            .model_id
            .map(|model| model.rsplit('/').next().unwrap_or(&model).to_owned());
        if let Some(text) = request.message.and_then(|message| message.text) {
            let mut card = builder.card(
                format!("{id}:user"),
                "message",
                if request.is_system_initiated {
                    "System-initiated message"
                } else {
                    "User message"
                }
                .into(),
                Some(history.line),
                &group,
                time.clone(),
                model.clone(),
            );
            builder.text(&mut card, &text);
            builder.cards.push(card);
        }
        // Persisted request variables record automatically attached prompt files
        // and the generated instruction/skill descriptor lists. Never load the
        // referenced files from the current disk or expose surrounding prompts.
        let mut attached = HashSet::new();
        for (variable_index, variable) in request.variable_data.variables.into_iter().enumerate() {
            let Some(raw) = variable.value else {
                continue;
            };
            if variable.kind.as_deref() == Some("promptFile") {
                if let Some(path) = decode::<ChatUri>(&raw).and_then(ChatUri::file_path) {
                    if !attached.insert(path.clone()) {
                        continue;
                    }
                    let kind = context_file_kind(&path).unwrap_or("instruction");
                    let label = if kind == "skill" {
                        Path::new(&path)
                            .parent()
                            .and_then(Path::file_name)
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.clone())
                    } else {
                        variable
                            .name
                            .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(&path).into())
                    };
                    let mut card = builder.card(
                        format!("{id}:variable:{variable_index}"),
                        kind,
                        label,
                        Some(history.variables_line),
                        &group,
                        time.clone(),
                        model.clone(),
                    );
                    card.state = "observed".into();
                    card.status = Some("Attached".into());
                    card.reference = Some(path);
                    builder.cards.push(card);
                }
            } else if variable.kind.as_deref() == Some("promptText")
                && variable.name.as_deref() == Some("prompt:instructionsList")
            {
                let Some(text) = decode::<String>(&raw) else {
                    continue;
                };
                for (descriptor_index, descriptor) in elements(&text, "skill").enumerate() {
                    let (Some(name), Some(path)) = (
                        elements(descriptor, "name").next(),
                        elements(descriptor, "file").next(),
                    ) else {
                        continue;
                    };
                    if !path.ends_with("SKILL.md") {
                        continue;
                    }
                    let mut card = builder.card(
                        format!("{id}:variable:{variable_index}:skill:{descriptor_index}"),
                        "skill",
                        name.to_owned(),
                        Some(history.variables_line),
                        &group,
                        time.clone(),
                        model.clone(),
                    );
                    card.state = "discovered".into();
                    card.status = Some("Saved prompt skill descriptor".into());
                    card.reference = Some(path.to_owned());
                    builder.text(&mut card, descriptor);
                    builder.cards.push(card);
                }
                for (descriptor_index, descriptor) in elements(&text, "instruction").enumerate() {
                    let Some(path) = elements(descriptor, "file").next() else {
                        continue;
                    };
                    let mut card = builder.card(
                        format!("{id}:variable:{variable_index}:instruction:{descriptor_index}"),
                        "instruction",
                        path.rsplit('/').next().unwrap_or(path).into(),
                        Some(history.variables_line),
                        &group,
                        time.clone(),
                        model.clone(),
                    );
                    card.state = "discovered".into();
                    card.status = Some("Saved prompt instruction descriptor".into());
                    card.reference = Some(path.to_owned());
                    builder.cards.push(card);
                }
            }
        }
        for (index, reference) in request.content_references.into_iter().enumerate() {
            let Some(path) = reference
                .reference
                .as_deref()
                .and_then(decode::<ChatUri>)
                .and_then(ChatUri::file_path)
            else {
                continue;
            };
            let Some(kind) = context_file_kind(&path) else {
                continue;
            };
            let label = if kind == "skill" {
                Path::new(&path)
                    .parent()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone())
            } else {
                path.rsplit('/').next().unwrap_or(&path).into()
            };
            let mut card = builder.card(
                format!("{id}:reference:{index}"),
                kind,
                label,
                Some(history.references_line),
                &group,
                time.clone(),
                model.clone(),
            );
            card.state = "referenced".into();
            card.reference = Some(path);
            card.status = Some("Saved content reference".into());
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
                    if let Some(raw) = part.invocation_message {
                        let text = decode::<String>(&raw).or_else(|| {
                            decode::<ChatMessageValue>(&raw).and_then(|value| value.value)
                        });
                        if let Some(text) = text {
                            builder.text(&mut card, &text);
                        }
                    }
                    if let Some(raw) = part.tool_specific_data {
                        let paths = referenced_context_paths(raw.get());
                        if !paths.is_empty() {
                            builder.context_for_tool(&card, &paths.join(" "), false);
                        }
                    }
                    if part.is_complete == Some(true) {
                        card.status = Some("Recorded complete".into());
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
        for (index, detail) in request.prompt_token_details.into_iter().enumerate() {
            let Some(label) = detail.label else {
                continue;
            };
            // Saved breakdown categories identify context, without exposing the body.
            let mut card = builder.card(
                format!("{id}:prompt-category:{index}"),
                "context_category",
                label,
                Some(history.details_line),
                &group,
                time.clone(),
                model.clone(),
            );
            card.state = "included".into();
            card.reference = detail.category;
            card.prompt_share = detail
                .percentage_of_prompt
                .filter(|p| p.is_finite() && (0.0..=100.0).contains(p));
            card.preview = card
                .prompt_share
                .map(|p| format!("Saved prompt share: {p:.2}%"));
            builder.cards.push(card);
        }
        if request.completion_tokens.is_some() || request.prompt_tokens.is_some() {
            let mut card = builder.card(
                format!("{id}:usage"),
                "usage",
                "Saved chat turn token totals".into(),
                Some(history.usage_line),
                &group,
                time,
                model,
            );
            card.reference = Some(format!(
                "promptTokens: line {}; completionTokens: line {}",
                history.prompt_usage_line, history.output_usage_line
            ));
            card.usage = Some(Usage {
                input: request.prompt_tokens,
                output: request.completion_tokens,
                cached: None,
                scope: "Saved chat turn token totals",
            });
            builder.cards.push(card);
        }
    }
    builder.diagnostics.push("VS Code saved chat history: token totals are saved per chat turn; individual model request boundaries, cache split and some tool bodies are unavailable".into());
    if incomplete > 0 {
        builder
            .diagnostics
            .push(format!("{incomplete} incomplete or unsupported records"));
    }
    Ok(builder.finish())
}
