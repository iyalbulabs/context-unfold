//! Provider-specific persisted history adapter.
use super::*;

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
            if tool.result.is_some() {
                card.status = Some("Completed".into());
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
