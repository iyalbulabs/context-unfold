//! Provider-reported request usage, context spikes, back-and-forth request steps,
//! and local observable context composition.
//! Never sum historical cumulative snapshots or fabricate exact request envelopes.
use super::*;

#[derive(Debug, Default, Serialize, Clone)]
pub struct Spend {
    pub requests: usize,
    pub input: Option<u64>,
    pub reported_input_subtotal: u64,
    pub reported_output_subtotal: u64,
    pub input_records: usize,
    pub output_records: usize,
    pub cached: Option<u64>,
    pub fresh_input: Option<u64>,
    pub output: Option<u64>,
    pub first_input: Option<u64>,
    pub peak_input: Option<u64>,
    pub context_window: Option<u64>,
    pub legacy_observations: usize,
}

#[derive(Debug, Serialize, Clone)]
pub struct RequestSummary {
    pub id: String,
    pub scope: &'static str,
    pub line: Option<usize>,
    pub timestamp: Option<String>,
    pub model: Option<String>,
    pub input: Option<u64>,
    pub cached: Option<u64>,
    pub output: Option<u64>,
    pub fresh_input: Option<u64>,
    /// Previous recorded input size, not proven context carry-over.
    pub carried_input: Option<u64>,
    pub window_delta: Option<i64>,
}

#[derive(Debug, Serialize, Clone)]
pub struct StepItem {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub line: Option<usize>,
    pub tokens: Option<u64>,
    pub estimated: bool,
    pub bytes: usize,
    pub preview: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct RequestStep {
    pub index: usize,
    pub request: RequestSummary,
    pub added_items: Vec<StepItem>,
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
    pub steps: Vec<RequestStep>,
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
    pub filter: &'static str,
    pub items: usize,
    pub characters: usize,
    pub bytes: usize,
    pub tokens: Option<u64>,
    pub estimated_tokens: Option<u64>,
    pub unknown: usize,
}

#[derive(Debug, Serialize)]
pub struct HeavyItem {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub group: String,
    pub line: Option<usize>,
    pub tokens: u64,
    pub estimated: bool,
    pub bytes: usize,
    pub preview: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RequestSpike {
    pub request_index: usize,
    pub group: String,
    pub id: String,
    pub line: Option<usize>,
    pub model: Option<String>,
    pub input: u64,
    pub delta: i64,
    pub fresh_input: Option<u64>,
    pub cached: Option<u64>,
    pub output: Option<u64>,
    pub drivers: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChildSpend {
    pub id: String,
    pub title: String,
    pub turns: usize,
    pub spend: Spend,
    pub source: Option<Source>,
    pub children: Vec<ChildSpend>,
    pub available: bool,
    pub origin: String,
}

fn canonical(usage: &Usage) -> bool {
    usage.scope.starts_with("Reported Codex response")
        || usage.scope == "Copilot CLI reported API usage"
        || usage.scope == "Recorded model request span"
        || usage.scope == "Reported Claude input plus cache read/write components"
        || usage.scope == "Gemini recorded message usage"
        || usage.scope == "Saved chat turn token totals"
        || usage.scope == "Reported Codex legacy last response"
}

fn sum_known(values: &[Option<u64>]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values
        .iter()
        .try_fold(0u64, |sum, value| sum.checked_add((*value)?))
}

fn card_token_count(card: &Card) -> Option<(u64, bool)> {
    let m = card.measurement.as_ref()?;
    if let Some(exact) = m.tokens {
        Some((exact, false))
    } else {
        m.estimated_tokens.map(|est| (est, true))
    }
}

fn short_preview(text: Option<&str>, limit: usize) -> Option<String> {
    let raw = text?.trim();
    if raw.is_empty() {
        return None;
    }
    let single_line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let truncated: String = single_line.chars().take(limit).collect();
    if single_line.chars().count() > limit {
        Some(truncated + "…")
    } else {
        Some(truncated)
    }
}

pub fn spend(cards: &[&Card]) -> (Spend, Vec<RequestSummary>) {
    let mut seen = HashSet::new();
    let mut requests = Vec::new();
    let mut legacy = 0;
    let mut prev_input: Option<u64> = None;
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
        let window_delta = match (usage.input, prev_input) {
            (Some(curr), Some(prev)) => Some(curr as i64 - prev as i64),
            (Some(_), None) => None,
            _ => None,
        };
        let window_delta = window_delta.filter(|_| usage.scope != "Saved chat turn token totals");
        let carried_input = prev_input.filter(|_| usage.scope != "Saved chat turn token totals");
        if usage.input.is_some() {
            prev_input = usage.input;
        }
        requests.push(RequestSummary {
            id: card.id.clone(),
            scope: usage.scope,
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
            carried_input,
            window_delta,
        });
    }
    let input: Vec<_> = requests.iter().map(|r| r.input).collect();
    let cached: Vec<_> = requests.iter().map(|r| r.cached).collect();
    let fresh: Vec<_> = requests.iter().map(|r| r.fresh_input).collect();
    let output: Vec<_> = requests.iter().map(|r| r.output).collect();
    let first_input = requests
        .iter()
        .filter(|r| r.scope != "Saved chat turn token totals")
        .find_map(|r| r.input);
    let peak_request = cards
        .iter()
        .filter(|card| {
            card.usage
                .as_ref()
                .is_some_and(|u| canonical(u) && u.scope != "Saved chat turn token totals")
        })
        .filter_map(|card| Some((card.usage.as_ref()?.input?, card.context_window)))
        .max_by_key(|(input, _)| *input);
    let result = Spend {
        requests: requests.len(),
        input: sum_known(&input),
        reported_input_subtotal: input.iter().flatten().copied().sum(),
        reported_output_subtotal: output.iter().flatten().copied().sum(),
        input_records: input.iter().flatten().count(),
        output_records: output.iter().flatten().count(),
        cached: sum_known(&cached),
        fresh_input: sum_known(&fresh),
        output: sum_known(&output),
        first_input,
        peak_input: peak_request.map(|(input, _)| input),
        context_window: peak_request.and_then(|(_, capacity)| capacity),
        legacy_observations: legacy,
    };
    (result, requests)
}

fn to_step_item(card: &Card) -> StepItem {
    let (tokens, estimated) = card_token_count(card)
        .map(|(t, e)| (Some(t), e))
        .unwrap_or((None, false));
    let bytes = card.measurement.as_ref().map(|m| m.bytes).unwrap_or(0);
    StepItem {
        id: card.id.clone(),
        kind: card.kind.clone(),
        label: card.label.clone(),
        line: card.source.line,
        tokens,
        estimated,
        bytes,
        preview: short_preview(card.preview.as_deref(), 90),
    }
}

fn build_steps(items: &[&Card], requests: &[RequestSummary]) -> Vec<RequestStep> {
    if requests.is_empty() {
        return Vec::new();
    }
    let mut pending = Vec::<StepItem>::new();
    let req_ids: HashSet<&str> = requests.iter().map(|r| r.id.as_str()).collect();
    let mut req_iter = requests.iter().enumerate().peekable();
    let mut steps = Vec::with_capacity(requests.len());

    for card in items {
        if card.kind == "turn" {
            continue;
        }
        if req_ids.contains(card.id.as_str()) {
            if let Some((idx, req)) = req_iter.next() {
                steps.push(RequestStep {
                    index: idx + 1,
                    request: req.clone(),
                    added_items: std::mem::take(&mut pending),
                });
            }
            continue;
        }
        if card.usage.is_some() {
            continue;
        }
        pending.push(to_step_item(card));
    }
    for (idx, req) in req_iter {
        steps.push(RequestStep {
            index: idx + 1,
            request: req.clone(),
            added_items: std::mem::take(&mut pending),
        });
    }
    steps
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
    let mut prev_session_input: Option<u64> = None;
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
            let (spend, mut requests) = spend(&items);
            if let Some(first) = requests.first_mut() {
                if let Some((curr, prev)) = first
                    .input
                    .zip(prev_session_input)
                    .filter(|_| first.scope != "Saved chat turn token totals")
                {
                    first.carried_input = Some(prev);
                    first.window_delta = Some(curr as i64 - prev as i64);
                }
            }
            if let Some(last_in) = requests.iter().rev().find_map(|r| r.input) {
                prev_session_input = Some(last_in);
            }
            let steps = build_steps(&items, &requests);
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
                steps,
            }
        })
        .collect()
}

pub fn top_items(cards: &[&Card]) -> Vec<HeavyItem> {
    let mut items: Vec<_> = cards
        .iter()
        .filter(|card| {
            !(matches!(card.state.as_str(), "available" | "configured")
                || matches!(
                    card.kind.as_str(),
                    "turn" | "usage" | "request" | "agent" | "command"
                )
                || (card.kind == "skill" && card.state == "discovered"))
        })
        .filter_map(|card| {
            let (tokens, estimated) = card_token_count(card)?;
            if tokens == 0 {
                return None;
            }
            let bytes = card.measurement.as_ref().map(|m| m.bytes).unwrap_or(0);
            Some(HeavyItem {
                id: card.id.clone(),
                kind: card.kind.clone(),
                label: card.label.clone(),
                group: card.group.clone(),
                line: card.source.line,
                tokens,
                estimated,
                bytes,
                preview: short_preview(card.preview.as_deref(), 100),
            })
        })
        .collect();
    items.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| b.bytes.cmp(&a.bytes)));
    items.truncate(8);
    items
}

pub fn top_spikes(turns: &[TurnSummary], _capabilities: &Capabilities) -> Vec<RequestSpike> {
    let mut global_idx = 0usize;
    let mut spikes = Vec::new();
    for turn in turns {
        for step in &turn.steps {
            global_idx += 1;
            let Some(input) = step.request.input else {
                continue;
            };
            let Some(delta) = step.request.window_delta else {
                continue;
            };
            if delta <= 0 {
                continue;
            }
            let mut drivers = Vec::new();
            let mut sorted_added = step.added_items.clone();
            sorted_added.sort_by(|a, b| {
                b.tokens
                    .unwrap_or(0)
                    .cmp(&a.tokens.unwrap_or(0))
                    .then_with(|| b.bytes.cmp(&a.bytes))
            });
            for item in sorted_added.into_iter().take(3) {
                if item.kind == "command" {
                    continue;
                }
                let tok_note = match item.tokens {
                    Some(t) if item.estimated => format!(" (~{t} est. tok)"),
                    Some(t) => format!(" ({t} tok)"),
                    None => String::new(),
                };
                drivers.push(format!("{}{}", item.label, tok_note));
            }
            if drivers.is_empty() {
                drivers.push("No adjacent observable text item identifies the increase".into());
            }
            spikes.push(RequestSpike {
                request_index: global_idx,
                group: turn.group.clone(),
                id: step.request.id.clone(),
                line: step.request.line,
                model: step.request.model.clone(),
                input,
                delta,
                fresh_input: step.request.fresh_input,
                cached: step.request.cached,
                output: step.request.output,
                drivers,
            });
        }
    }
    spikes.sort_by(|a, b| b.delta.cmp(&a.delta).then_with(|| b.input.cmp(&a.input)));
    spikes.truncate(6);
    spikes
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
    #[derive(Default)]
    struct Bucket {
        filter: &'static str,
        items: usize,
        characters: usize,
        bytes: usize,
        tokens: Option<u64>,
        estimated_tokens: Option<u64>,
        unknown: usize,
    }
    let mut groups = std::collections::BTreeMap::<&'static str, Bucket>::new();
    for card in cards {
        // Current inventory is not historical model context.
        if matches!(card.state.as_str(), "available" | "configured") {
            continue;
        }
        let (name, filter) = match card.kind.as_str() {
            "tool_result" => ("Tool & command results", "tool_results"),
            "tool_call" => ("Tool calls / arguments", "tool_calls"),
            "skill" if card.state == "discovered" => (
                "Skill catalog descriptors (<skills_instructions>)",
                "discovered_skills",
            ),
            "skill" if card.state == "observed" => {
                ("Observed skill reads / invocations", "observed_skills")
            }
            "skill" => ("Skill file references", "skill_references"),
            "message" | "assistant_message" | "assistant_answer" => {
                ("Assistant & conversation messages", "messages")
            }
            "user_prompt" => ("User prompts", "user_prompts"),
            "instruction" => ("System & developer instructions", "instructions"),
            "tool_definition" => ("Tool & MCP namespace definitions", "tool_definition"),
            "mcp_call" => ("Observed MCP executions", "mcp_calls"),
            "command" => ("Observed shell commands (via exec)", "commands"),
            "file" => ("File references", "files"),
            _ => continue,
        };
        let entry = groups.entry(name).or_default();
        entry.filter = filter;
        entry.items += 1;
        if let Some(measurement) = card.measurement.as_ref() {
            entry.characters += measurement.characters;
            entry.bytes += measurement.bytes;
            if let Some(tokens) = measurement.tokens {
                entry.tokens = Some(entry.tokens.unwrap_or_default() + tokens);
            } else if let Some(est) = measurement.estimated_tokens {
                entry.estimated_tokens = Some(entry.estimated_tokens.unwrap_or_default() + est);
                entry.unknown += 1;
            } else {
                entry.unknown += 1;
            }
        } else {
            entry.unknown += 1;
        }
    }
    let mut out: Vec<_> = groups
        .into_iter()
        .map(|(category, b)| Composition {
            category,
            filter: b.filter,
            items: b.items,
            characters: b.characters,
            bytes: b.bytes,
            tokens: b.tokens,
            estimated_tokens: b.estimated_tokens,
            unknown: b.unknown,
        })
        .collect();
    out.sort_by(|a, b| {
        let a_tok = a
            .tokens
            .unwrap_or_default()
            .saturating_add(a.estimated_tokens.unwrap_or_default());
        let b_tok = b
            .tokens
            .unwrap_or_default()
            .saturating_add(b.estimated_tokens.unwrap_or_default());
        b_tok
            .cmp(&a_tok)
            .then_with(|| b.bytes.cmp(&a.bytes))
            .then_with(|| b.items.cmp(&a.items))
    });
    out
}
