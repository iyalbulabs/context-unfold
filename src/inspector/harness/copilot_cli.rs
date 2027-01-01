//! Provider-specific persisted history adapter.
use super::*;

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
    #[serde(alias = "skillName")]
    name: Option<String>,
    usage: Option<CliUsage>,
    agent_name: Option<String>,
    agent_display_name: Option<String>,
    #[serde(alias = "skillPath")]
    path: Option<String>,
    tools: Option<Box<RawValue>>,
    hook_invocation_id: Option<String>,
    hook_type: Option<String>,
    success: Option<bool>,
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
    let mut hook_ids = HashSet::new();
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
                | "hook.start"
                | "hook.end"
                | "assistant.turn_end"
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
        if record.kind == "assistant.turn_end" {
            if let Some(marker) = builder
                .cards
                .iter_mut()
                .rev()
                .find(|c| c.kind == "turn" && c.group == group)
            {
                marker.ended = record.timestamp;
                marker.status = Some("Completed".into());
            }
            return;
        }
        if record.kind == "hook.start"
            && data
                .hook_invocation_id
                .as_ref()
                .is_some_and(|id| !hook_ids.insert(id.clone()))
        {
            return;
        }
        if record.kind == "hook.end" {
            if data.hook_invocation_id.is_none() {
                return;
            }
            if let Some(marker) = builder
                .cards
                .iter_mut()
                .rev()
                .find(|c| c.kind == "hook" && c.reference == data.hook_invocation_id)
            {
                marker.ended = record.timestamp;
                marker.status = data
                    .success
                    .map(|ok| if ok { "Completed" } else { "Failed" }.into());
            }
            return;
        }
        let mut card = match record.kind.as_str() {
            "hook.start" => {
                let mut card = builder.card(
                    id,
                    "hook",
                    data.hook_type.unwrap_or_else(|| "Hook".into()),
                    Some(line),
                    &group,
                    record.timestamp,
                    model.clone(),
                );
                card.reference = data.hook_invocation_id;
                card.status = Some("Invoked".into());
                card
            }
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
                card.status = data
                    .success
                    .map(|ok| if ok { "Completed" } else { "Failed" }.into());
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
                card.status = Some("Invoked".into());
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
            card.status = Some("Updated".into());
        }
        builder.cards.push(card);
    })?;
    builder.diagnostics.push(
        "Copilot CLI event history; provider instructions and all reasoning are excluded".into(),
    );
    Ok(builder.finish())
}
