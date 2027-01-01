//! Provider-reported request usage and local observable context composition.
//! Never sum historical cumulative snapshots or infer request item inclusion.
use super::*;

#[derive(Debug, Default, Serialize, Clone)]
pub struct Spend {
    pub requests: usize,
    pub input: Option<u64>,
    pub cached: Option<u64>,
    pub fresh_input: Option<u64>,
    pub output: Option<u64>,
    pub peak_input: Option<u64>,
    pub context_window: Option<u64>,
    pub legacy_observations: usize,
}
#[derive(Debug, Serialize)]
pub struct RequestSummary {
    pub id: String,
    pub line: Option<usize>,
    pub timestamp: Option<String>,
    pub model: Option<String>,
    pub input: Option<u64>,
    pub cached: Option<u64>,
    pub output: Option<u64>,
    pub fresh_input: Option<u64>,
}
#[derive(Debug, Serialize)]
pub struct TurnSummary {
    pub group: String,
    pub prompt: Option<String>,
    pub prompt_line: Option<usize>,
    pub answer: Option<String>,
    pub started: Option<String>,
    pub ended: Option<String>,
    pub status: Option<String>,
    pub context_window: Option<u64>,
    pub records: usize,
    pub tools: usize,
    pub commands: usize,
    pub mcp: usize,
    pub mcp_references: usize,
    pub agents: usize,
    pub spend: Spend,
    pub requests: Vec<RequestSummary>,
}
#[derive(Debug, Default, Serialize)]
pub struct Capabilities {
    pub configured_instructions: usize,
    pub available_skills: usize,
    pub discovered_skills: usize,
    pub observed_skills: usize,
    pub discovered_tools: usize,
    pub configured_mcp: usize,
    pub observed_mcp: usize,
    pub mcp_references: usize,
    pub executed_commands: usize,
    pub agent_branches: usize,
}
#[derive(Debug, Serialize)]
pub struct Composition {
    pub category: &'static str,
    pub items: usize,
    pub characters: usize,
    pub bytes: usize,
    pub tokens: Option<u64>,
    pub unknown: usize,
}

fn canonical(usage: &Usage) -> bool {
    usage.scope.starts_with("Reported Codex response")
        || usage.scope == "Copilot CLI reported API usage"
        || usage.scope == "Recorded model request span"
        || usage.scope == "Reported Claude input plus cache read/write components"
        || usage.scope == "Gemini recorded message usage"
        || usage.scope == "Saved chat history · input context not captured"
}
fn sum_known(values: &[Option<u64>]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values
        .iter()
        .try_fold(0u64, |sum, value| sum.checked_add((*value)?))
}
pub fn spend(cards: &[&Card]) -> (Spend, Vec<RequestSummary>) {
    let mut seen = HashSet::new();
    let mut requests = Vec::new();
    let mut legacy = 0;
    for card in cards {
        let Some(usage) = &card.usage else {
            continue;
        };
        if !canonical(usage) {
            legacy += 1;
            continue;
        }
        if !seen.insert(&card.id) {
            continue;
        }
        requests.push(RequestSummary {
            id: card.id.clone(),
            line: card.source.line,
            timestamp: card.timestamp.clone(),
            model: card.model.clone(),
            input: usage.input,
            cached: usage.cached,
            output: usage.output,
            fresh_input: usage
                .input
                .zip(usage.cached)
                .and_then(|(input, cached)| input.checked_sub(cached)),
        });
    }
    let input: Vec<_> = requests.iter().map(|r| r.input).collect();
    let cached: Vec<_> = requests.iter().map(|r| r.cached).collect();
    let fresh: Vec<_> = requests.iter().map(|r| r.fresh_input).collect();
    let output: Vec<_> = requests.iter().map(|r| r.output).collect();
    let result = Spend {
        requests: requests.len(),
        input: sum_known(&input),
        cached: sum_known(&cached),
        fresh_input: sum_known(&fresh),
        output: sum_known(&output),
        peak_input: input.into_iter().flatten().max(),
        context_window: cards.iter().filter_map(|card| card.context_window).max(),
        legacy_observations: legacy,
    };
    (result, requests)
}
pub fn turns(cards: &[Card]) -> Vec<TurnSummary> {
    let mut groups = Vec::<(&str, Vec<&Card>)>::new();
    let mut indexes = HashMap::new();
    for card in cards.iter().filter(|card| card.group.starts_with("Turn ")) {
        let index = *indexes.entry(card.group.as_str()).or_insert_with(|| {
            groups.push((&card.group, Vec::new()));
            groups.len() - 1
        });
        groups[index].1.push(card);
    }
    groups
        .into_iter()
        .map(|(group, items)| {
            let marker = items.iter().find(|card| card.kind == "turn");
            let has_text = |card: &&Card| {
                card.preview
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
            };
            let prompt = items
                .iter()
                .find(|card| card.kind == "user_prompt" && has_text(card))
                .or_else(|| {
                    items.iter().find(|card| {
                        card.kind == "message" && card.label == "User message" && has_text(card)
                    })
                });
            let answer = items
                .iter()
                .rev()
                .find(|card| card.kind == "assistant_answer" && has_text(card))
                .or_else(|| {
                    items.iter().rev().find(|card| {
                        (card.kind == "assistant_message"
                            || (card.kind == "message" && card.label == "Assistant message"))
                            && has_text(card)
                    })
                });
            let mut mcp_refs = HashSet::new();
            for card in &items {
                for name in &card.tool_references {
                    if name.starts_with("mcp__") {
                        mcp_refs.insert(name.as_str());
                    }
                }
            }
            let (spend, requests) = spend(&items);
            TurnSummary {
                group: group.into(),
                prompt: prompt.and_then(|card| card.preview.clone()),
                prompt_line: prompt.and_then(|card| card.source.line),
                answer: answer.and_then(|card| card.preview.clone()),
                started: marker.and_then(|card| card.timestamp.clone()),
                ended: marker.and_then(|card| card.ended.clone()),
                status: marker.and_then(|card| card.status.clone()),
                context_window: marker.and_then(|card| card.context_window),
                records: items.len(),
                tools: items.iter().filter(|card| card.kind == "tool_call").count(),
                commands: items.iter().filter(|card| card.kind == "command").count(),
                mcp: items.iter().filter(|card| card.kind == "mcp_call").count(),
                mcp_references: mcp_refs.len(),
                agents: items.iter().filter(|card| card.child_id.is_some()).count(),
                spend,
                requests,
            }
        })
        .collect()
}
pub fn capabilities(scoped: &[&Card], all_cards: &[Card]) -> Capabilities {
    let mut result = Capabilities::default();
    let mut skill_ids = HashSet::new();
    let mut mcp_declarations = HashSet::new();
    let mut instruction_ids = HashSet::new();
    for card in all_cards {
        match card.kind.as_str() {
            "instruction" if card.state == "configured" => {
                if instruction_ids.insert((&card.source.path, &card.label)) {
                    result.configured_instructions += 1;
                }
            }
            "skill" if matches!(card.state.as_str(), "available" | "configured") => {
                let key = card.reference.as_deref().unwrap_or(&card.source.path);
                if skill_ids.insert(key) {
                    result.available_skills += 1;
                }
            }
            "tool_definition"
                if card.label.starts_with("MCP server:")
                    || card.label.starts_with("Plugin MCP:") =>
            {
                if mcp_declarations.insert((&card.label, &card.scope)) {
                    result.configured_mcp += 1;
                }
            }
            _ => {}
        }
    }
    let mut discovered_skill_ids = HashSet::new();
    let mut observed_skill_ids = HashSet::new();
    let mut agent_ids = HashSet::new();
    let mut mcp_refs = HashSet::new();
    for card in scoped {
        match card.kind.as_str() {
            "skill" if card.state == "discovered" => {
                let key = card.reference.as_deref().unwrap_or(&card.label);
                if discovered_skill_ids.insert(key) {
                    result.discovered_skills += 1;
                }
            }
            "skill" if card.state == "observed" || card.state == "included" => {
                let key = card.reference.as_deref().unwrap_or(&card.label);
                if observed_skill_ids.insert(key) {
                    result.observed_skills += 1;
                }
            }
            "tool_definition" if card.state == "discovered" => result.discovered_tools += 1,
            "command" => result.executed_commands += 1,
            "mcp_call" => result.observed_mcp += 1,
            _ => {}
        }
        if let Some(id) = &card.child_id {
            if agent_ids.insert(id) {
                result.agent_branches += 1;
            }
        }
        for name in &card.tool_references {
            if name.starts_with("mcp__") {
                mcp_refs.insert(name);
            }
        }
    }
    result.mcp_references = mcp_refs.len();
    result
}
pub fn composition(cards: &[&Card]) -> Vec<Composition> {
    let mut groups =
        std::collections::BTreeMap::<&'static str, (usize, usize, usize, Option<u64>, usize)>::new(
        );
    for card in cards {
        // Current inventory is not historical model context.
        if matches!(card.state.as_str(), "available" | "configured") {
            continue;
        }
        let name = match card.kind.as_str() {
            "instruction" => "Instructions",
            "skill" if card.state == "discovered" => {
                "Skill catalog descriptors (<skills_instructions>)"
            }
            "skill" => "Activated skills (SKILL.md read)",
            "user_prompt" => "User prompts",
            "message" | "assistant_message" | "assistant_answer" => "Conversation messages",
            "tool_call" => "Tool calls / arguments",
            "tool_result" => "Tool results",
            "tool_definition" => "Tool definitions",
            "file" => "File references",
            "command" => "Observed commands",
            "mcp_call" => "Observed MCP executions",
            _ => continue,
        };
        let entry = groups.entry(name).or_default();
        entry.0 += 1;
        if let Some(measurement) = card.measurement.as_ref() {
            entry.1 += measurement.characters;
            entry.2 += measurement.bytes;
            if let Some(tokens) = measurement.tokens {
                entry.3 = Some(entry.3.unwrap_or_default() + tokens);
            } else {
                entry.4 += 1;
            }
        } else {
            entry.4 += 1;
        }
    }
    groups
        .into_iter()
        .map(
            |(category, (items, characters, bytes, tokens, unknown))| Composition {
                category,
                items,
                characters,
                bytes,
                tokens,
                unknown,
            },
        )
        .collect()
}
