//! Provider-specific persisted history adapter.
use super::*;

#[derive(Deserialize)]
struct ClaudeRecord {
    #[serde(rename = "type")]
    kind: String,
    uuid: Option<String>,
    timestamp: Option<String>,
    message: Option<ClaudeMessage>,
    #[serde(rename = "isMeta", default)]
    is_meta: bool,
    data: Option<ClaudeProgress>,
    #[serde(rename = "toolUseResult")]
    tool_use_result: Option<ClaudeToolResult>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeProgress {
    #[serde(rename = "type")]
    kind: Option<String>,
    hook_event: Option<String>,
    hook_name: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeToolResult {
    agent_id: Option<String>,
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
    is_error: Option<bool>,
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
        if record.kind == "progress" {
            if let Some(data) = record
                .data
                .filter(|data| data.kind.as_deref() == Some("hook_progress"))
            {
                let mut card = builder.card(
                    record.uuid.unwrap_or_else(|| format!("line:{line}")),
                    "hook",
                    data.hook_name
                        .or(data.hook_event)
                        .unwrap_or_else(|| "Hook".into()),
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                card.status = Some("Invoked".into());
                builder.cards.push(card);
            }
            return;
        }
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
            && !record.is_meta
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
                if record.kind == "user" && record.is_meta {
                    "User-role metadata".into()
                } else if record.kind == "user" {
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
                                if record.kind == "user" && record.is_meta {
                                    "User-role metadata".into()
                                } else if record.kind == "user" {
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
                        let child_id = record
                            .tool_use_result
                            .as_ref()
                            .and_then(|result| result.agent_id.clone());
                        let call_index = block
                            .tool_use_id
                            .as_ref()
                            .and_then(|id| builder.calls.get(id))
                            .copied()
                            .filter(|index| {
                                matches!(builder.cards[*index].label.as_str(), "Agent" | "Task")
                            });
                        if let (Some(child_id), Some(call_index)) = (child_id, call_index) {
                            builder.cards[call_index].child_id = Some(child_id);
                            builder.cards[call_index].spawn = true;
                        }
                        card.status = block
                            .is_error
                            .map(|error| if error { "Failed" } else { "Completed" }.into());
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
