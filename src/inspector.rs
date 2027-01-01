//! Chronological projections and scoped, distinct-record measurements.
mod codex_events;
mod harness;
mod summary;
pub use summary::ChildSpend;
pub fn spend_cards(cards: &[&Card]) -> summary::Spend {
    summary::spend(cards).0
}
use crate::{
    Evidence, Item, Kind, Measurement, Source, baseline,
    catalog::{self, Provider, Session},
    codex_session, measure_text, preview_record, tool_preview,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

const PAGE_SIZE: usize = 60;
const MAX_PREVIEW_CHARS: usize = 220;

#[derive(Debug, Clone, Serialize)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached: Option<u64>,
    pub scope: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Card {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub state: String,
    pub source: Source,
    pub reference: Option<String>,
    pub scope: String,
    pub timestamp: Option<String>,
    pub model: Option<String>,
    pub group: String,
    pub request: Option<String>,
    pub preview: Option<String>,
    pub measurement: Option<Measurement>,
    pub related: Vec<String>,
    pub child_id: Option<String>,
    pub spawn: bool,
    pub usage: Option<Usage>,
    pub context_window: Option<u64>,
    pub status: Option<String>,
    pub ended: Option<String>,
    pub tool_references: Vec<String>,
    pub tool_identity: Option<String>,
    pub prompt_share: Option<f64>,
    #[serde(skip)]
    detail: Option<String>,
    #[serde(skip)]
    item_index: Option<(bool, usize)>,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Metric {
    pub count: usize,
    pub known_tokens: Option<u64>,
    pub estimated_tokens: Option<u64>,
    pub unknown: usize,
}
#[derive(Debug, Default, Clone, Serialize)]
pub struct Stats {
    pub instructions: Metric,
    pub skills: Metric,
    pub tool_calls: Metric,
    pub agents: Metric,
    pub turns: Metric,
}

#[derive(Debug, Serialize)]
pub struct Scope {
    pub id: String,
    pub title: String,
}
#[derive(Debug, Serialize)]
pub struct Page<'a> {
    pub cards: Vec<&'a Card>,
    pub stats: Stats,
    pub scopes: Vec<Scope>,
    pub invocation_chips: Vec<InvocationChip>,
    pub prompt_breakdowns: Vec<&'a Card>,
    pub total: usize,
    pub known_text_tokens: Option<u64>,
    pub estimated_text_tokens: Option<u64>,
    pub unknown_text_items: usize,
    pub spend: summary::Spend,
    pub requests: Vec<summary::RequestSummary>,
    pub turn_summaries: Vec<summary::TurnSummary>,
    pub capabilities: summary::Capabilities,
    pub composition: Vec<summary::Composition>,
    pub top_items: Vec<summary::HeavyItem>,
    pub top_spikes: Vec<summary::RequestSpike>,
    pub child_spend: Vec<summary::ChildSpend>,
    pub next: Option<usize>,
}
#[derive(Debug, Serialize)]
pub struct InvocationReference {
    pub id: String,
    pub source: Source,
    pub reference: Option<String>,
    pub state: String,
    pub status: Option<String>,
    pub group: String,
}

#[derive(Debug, Serialize)]
pub struct InvocationChip {
    pub kind: String,
    pub label: String,
    pub invocations: usize,
    pub reads: usize,
    pub attachments: usize,
    pub references: Vec<InvocationReference>,
}

/// Extract only explicit filename references in authorized tool arguments.
fn referenced_context_paths(text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for word in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '\"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '='
            )
    }) {
        let word = word.trim_matches(|c: char| matches!(c, ':' | '\\'));
        let name = word.rsplit('/').next().unwrap_or(word);
        if word.contains('/')
            && (matches!(
                name,
                "SKILL.md"
                    | "AGENTS.md"
                    | "AGENTS.override.md"
                    | "CLAUDE.md"
                    | "GEMINI.md"
                    | "copilot-instructions.md"
            ) || name.ends_with(".instructions.md"))
            && !paths.iter().any(|p| p == word)
        {
            paths.push(word.to_owned());
        }
    }
    paths
}

fn invocation_chips(cards: &[&Card], children: &[summary::ChildSpend]) -> Vec<InvocationChip> {
    let mut chips = std::collections::BTreeMap::<(String, String), InvocationChip>::new();
    for card in cards {
        let kind = match card.kind.as_str() {
            "skill" | "instruction" | "hook" | "mcp_call" | "artifact" => card.kind.as_str(),
            "tool_definition"
                if card.label.starts_with("mcp__")
                    || card.label.starts_with("MCP server:")
                    || card.label.starts_with("Plugin MCP:") =>
            {
                "mcp_namespace"
            }
            "tool_call" | "extension_call" if !card.spawn => "tool_call",
            "agent"
                if card.spawn
                    || card.status.as_deref() == Some("started")
                    || card.state == "configured" =>
            {
                "agent"
            }
            _ if card.spawn => "agent",
            _ => continue,
        };
        let label = if kind == "agent" {
            children
                .iter()
                .find(|child| Some(child.id.as_str()) == card.child_id.as_deref())
                .map(|child| child.title.clone())
                .unwrap_or_else(|| card.label.clone())
        } else if kind == "mcp_call" {
            card.tool_identity
                .clone()
                .unwrap_or_else(|| card.label.clone())
        } else {
            card.label.clone()
        };
        let chip = chips
            .entry((kind.into(), label.clone()))
            .or_insert_with(|| InvocationChip {
                kind: kind.into(),
                label,
                invocations: 0,
                reads: 0,
                attachments: 0,
                references: Vec::new(),
            });
        if card.state == "observed" || card.state == "included" {
            match kind {
                "skill" | "instruction" if card.status.as_deref() == Some("Attached") => {
                    chip.attachments += 1
                }
                "skill" if card.status.as_deref() == Some("Invoked") => chip.invocations += 1,
                "skill" => chip.reads += 1,
                "instruction" if matches!(card.status.as_deref(), Some("Read" | "Updated")) => {
                    chip.reads += 1
                }
                "instruction" => {}
                _ => chip.invocations += 1,
            }
        }
        chip.references.push(InvocationReference {
            id: card.id.clone(),
            source: card.source.clone(),
            reference: card.reference.clone(),
            state: card.state.clone(),
            status: card.status.clone(),
            group: card.group.clone(),
        });
    }
    // Code references are distinct from observed completed MCP events.
    for card in cards {
        for name in card
            .tool_references
            .iter()
            .filter(|name| name.starts_with("mcp__"))
        {
            let chip = chips
                .entry(("mcp_call".into(), name.clone()))
                .or_insert_with(|| InvocationChip {
                    kind: "mcp_call".into(),
                    label: name.clone(),
                    invocations: 0,
                    reads: 0,
                    attachments: 0,
                    references: Vec::new(),
                });
            chip.references.push(InvocationReference {
                id: card.id.clone(),
                source: card.source.clone(),
                reference: Some(name.clone()),
                state: "referenced".into(),
                status: Some("Code-mode tool reference".into()),
                group: card.group.clone(),
            });
        }
    }
    chips.into_values().collect()
}

pub struct Document {
    pub session: Session,
    pub cards: Vec<Card>,
    pub diagnostics: Vec<String>,
    baseline: Evidence,
    observed: Evidence,
    encoding: Option<String>,
    pub inline_children: HashMap<String, Vec<Card>>,
    pub child_spend: Vec<summary::ChildSpend>,
}

fn name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Instruction => "instruction",
        Kind::Skill => "skill",
        Kind::Hook => "hook",
        Kind::Agent => "agent",
        Kind::ToolDefinition => "tool_definition",
        Kind::Memory => "memory",
        Kind::File => "file",
        Kind::ToolCall => "tool_call",
        Kind::ToolResult => "tool_result",
        Kind::Message => "message",
        Kind::Compaction => "compaction",
        Kind::Configuration => "configuration",
    }
}
fn state_name(state: &crate::State) -> &'static str {
    match state {
        crate::State::Available => "available",
        crate::State::Configured => "configured",
        crate::State::Discovered => "discovered",
        crate::State::ObservedAction => "observed",
        crate::State::Included => "included",
        crate::State::Unknown => "unknown",
    }
}
fn excerpt(text: &str) -> String {
    let chars: String = text.chars().take(MAX_PREVIEW_CHARS).collect();
    if text.chars().count() > MAX_PREVIEW_CHARS {
        chars + "…"
    } else {
        chars
    }
}
fn empty_card(id: String, kind: &str, label: String, source: Source, group: String) -> Card {
    Card {
        id,
        kind: kind.into(),
        label,
        state: "observed".into(),
        scope: source.path.clone(),
        source,
        reference: None,
        timestamp: None,
        model: None,
        group,
        request: None,
        preview: None,
        measurement: None,
        related: Vec::new(),
        child_id: None,
        spawn: false,
        usage: None,
        context_window: None,
        status: None,
        ended: None,
        tool_references: Vec::new(),
        tool_identity: None,
        prompt_share: None,
        detail: None,
        item_index: None,
    }
}
fn item_card(item: &Item, index: usize, baseline: bool, group: String) -> Card {
    let mut card = empty_card(
        item.id.clone(),
        name(&item.kind),
        item.label.clone(),
        item.source.clone(),
        group,
    );
    card.state = state_name(&item.state).into();
    card.scope = item.scope.clone();
    card.timestamp = item.timestamp.clone();
    card.model = item.model.clone();
    card.measurement = item.measurement.clone();
    card.item_index = Some((baseline, index));
    card.spawn = item.kind == Kind::ToolCall && item.label == "spawn_agent";
    card
}

pub fn current_baseline(
    workspace: &Path,
    home: Option<&Path>,
    encoding: Option<String>,
) -> io::Result<Document> {
    let baseline = baseline::discover(workspace, home, encoding.as_deref())?;
    let session = Session {
        provider: Provider::Codex,
        id: format!("baseline:{}", workspace.display()),
        title: "Current workspace baseline".into(),
        path: workspace.to_owned(),
        workspace: Some(workspace.to_owned()),
        modified_ms: None,
        created_ms: None,
        created_source: "unknown",
        timestamp: None,
        parent_id: None,
        coverage: "configured",
        imported: true,
        origin: "configuration",
    };
    let cards = baseline
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let mut card = item_card(item, index, true, "Startup · current configuration".into());
            if let Ok(Some(text)) = baseline::instruction_preview(item) {
                card.preview = Some(excerpt(&text));
            }
            card.related = baseline
                .relationships
                .iter()
                .filter_map(|rel| {
                    if rel.source_id == item.id {
                        Some(rel.target_id.clone())
                    } else if rel.target_id == item.id {
                        Some(rel.source_id.clone())
                    } else {
                        None
                    }
                })
                .collect();
            card
        })
        .collect();
    let diagnostics = baseline
        .diagnostics
        .iter()
        .map(|d| format!("{} · {}", d.source.path, d.message))
        .collect();
    Ok(Document {
        session,
        cards,
        diagnostics,
        baseline,
        observed: Evidence::default(),
        encoding,
        inline_children: HashMap::new(),
        child_spend: Vec::new(),
    })
}

fn attach_harness_inventory(
    mut doc: Document,
    workspace: Option<&Path>,
    home: Option<&Path>,
) -> Document {
    let mut baseline = if let Some(workspace) = workspace {
        baseline::discover(workspace, None, doc.encoding.as_deref()).unwrap_or_default()
    } else {
        Evidence::default()
    };
    if let Some(home) = home {
        let inventory = baseline::inventory(home, doc.encoding.as_deref());
        let offset = baseline.items.len();
        for (index, mut item) in inventory.items.into_iter().enumerate() {
            if baseline.items.iter().any(|existing| {
                existing.kind == item.kind
                    && existing.source.path == item.source.path
                    && existing.label == item.label
            }) {
                continue;
            }
            item.id = format!("inventory:{}", offset + index);
            baseline.items.push(item);
        }
        baseline.diagnostics.extend(inventory.diagnostics);
    }
    baseline::provider_configuration(
        doc.session.provider,
        workspace,
        home,
        &mut baseline,
        doc.encoding.as_deref(),
    );
    if baseline.items.is_empty() {
        return doc;
    }
    let mut startup = Vec::new();
    let mut inventory_cards = Vec::new();
    for (index, item) in baseline.items.iter().enumerate() {
        let is_inventory = item.id.starts_with("inventory:");
        let group = if is_inventory {
            "Current harness inventory"
        } else {
            "Startup · current configuration"
        };
        let mut card = item_card(item, index, true, group.into());
        if let Ok(Some(text)) = baseline::instruction_preview(item) {
            card.preview = Some(excerpt(&text));
        }
        if is_inventory {
            inventory_cards.push(card);
        } else {
            startup.push(card);
        }
    }
    startup.extend(doc.cards);
    startup.extend(inventory_cards);
    doc.cards = startup;
    doc.baseline = baseline;
    doc
}

pub fn open(
    session: Session,
    workspace: Option<&Path>,
    home: Option<&Path>,
    encoding: Option<String>,
) -> io::Result<Document> {
    catalog::regular_file(&session.path)?;
    match session.provider {
        Provider::Copilot => {
            return open_copilot(session, encoding)
                .map(|doc| attach_harness_inventory(doc, workspace, home));
        }
        Provider::CopilotCli => {
            return harness::copilot_cli(session, encoding)
                .map(|doc| attach_harness_inventory(doc, workspace, home));
        }
        Provider::VscodeChat => {
            return harness::vscode_chat(session, encoding)
                .map(|doc| attach_harness_inventory(doc, workspace, home));
        }
        Provider::ClaudeCode => {
            return harness::claude(session, encoding)
                .map(|doc| attach_harness_inventory(doc, workspace, home));
        }
        Provider::GeminiCli => {
            return harness::gemini(session, encoding)
                .map(|doc| attach_harness_inventory(doc, workspace, home));
        }
        Provider::Antigravity => return Ok(harness::antigravity(session, encoding)),
        Provider::Codex => {}
        _ => {
            return Ok(attach_harness_inventory(
                harness::opaque(session, encoding),
                workspace,
                home,
            ));
        }
    }
    let observed = codex_session(&session.path)?;
    let mut diagnostics: Vec<_> = observed
        .diagnostics
        .iter()
        .map(|d| {
            format!(
                "{}:{} · {}",
                d.source.path,
                d.source.line.unwrap_or_default(),
                d.message
            )
        })
        .collect();
    // Baseline is current configuration, not historical inclusion. A session's
    // recorded cwd is metadata, never authorization to read an arbitrary folder.
    let mut baseline = if let Some(workspace) = workspace {
        match baseline::discover(workspace, None, encoding.as_deref()) {
            Ok(evidence) => evidence,
            Err(_) => {
                diagnostics.push("Current workspace baseline unavailable".into());
                Evidence::default()
            }
        }
    } else {
        Evidence::default()
    };
    // The current harness inventory is distinct from the historical request.
    // It can be inspected even when the selected session's workspace is closed.
    if let Some(home) = home {
        let inventory = baseline::inventory(home, encoding.as_deref());
        let offset = baseline.items.len();
        for (index, mut item) in inventory.items.into_iter().enumerate() {
            if baseline.items.iter().any(|existing| {
                existing.kind == item.kind
                    && existing.source.path == item.source.path
                    && existing.label == item.label
            }) {
                continue;
            }
            item.id = format!("inventory:{}", offset + index);
            baseline.items.push(item);
        }
        baseline.diagnostics.extend(inventory.diagnostics);
    }
    baseline::provider_configuration(
        session.provider,
        workspace,
        home,
        &mut baseline,
        encoding.as_deref(),
    );
    let mut cards = Vec::new();
    let mut inventory_cards = Vec::new();
    for (index, item) in baseline.items.iter().enumerate() {
        let is_inventory = item.id.starts_with("inventory:");
        let group = if is_inventory {
            "Current harness inventory"
        } else {
            "Startup · current configuration"
        };
        let mut card = item_card(item, index, true, group.into());
        if let Ok(Some(text)) = baseline::instruction_preview(item) {
            card.preview = Some(excerpt(&text));
        }
        if is_inventory {
            inventory_cards.push(card);
        } else {
            cards.push(card);
        }
    }
    let startup_count = cards.len();
    let mut groups = HashMap::new();
    for (index, turn) in observed.turns.iter().enumerate() {
        let group = format!("Turn {}", index + 1);
        for id in turn.item_ids.iter().chain(turn.usage_ids.iter()) {
            groups.insert(id.clone(), group.clone());
        }
        cards.push(empty_card(
            turn.id.clone(),
            "turn",
            group.clone(),
            turn.source.clone(),
            group,
        ));
    }
    let mut by_line = HashMap::new();
    for (index, item) in observed.items.iter().enumerate() {
        let group = groups
            .get(&item.id)
            .cloned()
            .unwrap_or_else(|| "Observed startup / ungrouped".into());
        if let Some(line) = item.source.line {
            by_line.insert(line, cards.len());
        }
        cards.push(item_card(item, index, false, group));
    }
    for usage in &observed.usage {
        let group = groups
            .get(&usage.id)
            .cloned()
            .unwrap_or_else(|| "Observed startup / ungrouped".into());
        let mut card = empty_card(
            usage.id.clone(),
            "usage",
            if usage.coverage == "response" {
                "Model response · reported tokens".into()
            } else {
                "Reported usage observation".into()
            },
            usage.source.clone(),
            group,
        );
        card.timestamp = usage.timestamp.clone();
        card.model = usage.model.clone();
        if usage.coverage == "response" {
            card.request = Some(usage.id.clone());
        }
        card.usage = Some(Usage {
            input: Some(usage.input_tokens),
            output: usage.output_tokens,
            cached: usage.cached_input_tokens,
            scope: if usage.coverage == "response" {
                "Reported Codex response · request item set unknown"
            } else if usage.coverage == "legacy_response" {
                "Reported Codex legacy last response"
            } else {
                "Trace usage event · request item set unknown"
            },
        });
        cards.push(card);
    }
    let index_by_id: HashMap<_, _> = cards
        .iter()
        .enumerate()
        .map(|(index, card)| (card.id.clone(), index))
        .collect();
    for relation in baseline
        .relationships
        .iter()
        .chain(observed.relationships.iter())
    {
        if let (Some(&from), Some(&to)) = (
            index_by_id.get(&relation.source_id),
            index_by_id.get(&relation.target_id),
        ) {
            cards[from].related.push(relation.target_id.clone());
            cards[to].related.push(relation.source_id.clone());
        }
    }
    // Second sequential pass only over the explicitly selected file. Decode
    // known user/assistant/tool text, screen sensitive content, retain excerpts.
    let mut reader = BufReader::new(File::open(&session.path)?);
    let mut projector = codex_events::Projector::new(&session.path, &cards);
    let mut mirrored = HashMap::<String, (String, String, String)>::new();
    let selected_encoding = encoding.as_deref().or_else(|| {
        observed
            .model
            .as_deref()
            .and_then(baseline::encoding_for_model)
    });
    let mut line = 0;
    loop {
        let mut bytes = Vec::new();
        if reader
            .by_ref()
            .take(4 * 1024 * 1024 + 1)
            .read_until(b'\n', &mut bytes)?
            == 0
        {
            break;
        }
        line += 1;
        if bytes.len() > 4 * 1024 * 1024 {
            if !bytes.ends_with(b"\n") {
                reader.skip_until(b'\n')?;
            }
            continue;
        }
        projector.observe(&bytes, line, &mut cards, selected_encoding);
        let Some(&index) = by_line.get(&line) else {
            continue;
        };
        let Some((_, item_index)) = cards[index].item_index else {
            continue;
        };
        if let Some(preview) =
            preview_record(&observed.items[item_index], &bytes, selected_encoding)
        {
            cards[index].preview = Some(excerpt(&preview.text));
            if cards[index].kind == "message" {
                use sha2::{Digest, Sha256};
                let role = if cards[index].label == "User message" {
                    "user"
                } else {
                    "assistant"
                };
                if !preview.redacted {
                    mirrored.insert(
                        cards[index].id.clone(),
                        (
                            cards[index].group.clone(),
                            role.into(),
                            format!("{:x}", Sha256::digest(preview.text.as_bytes())),
                        ),
                    );
                }
                if role == "user" {
                    cards[index].label = "User-role context".into();
                }
            }
            if cards[index].kind == "tool_call" && cards[index].label == "exec" {
                cards[index].label = "Code-mode exec wrapper".into();
                cards[index].tool_references = codex_events::referenced_tools(&preview.text);
                projector.observe_skill_reference(
                    &preview.text,
                    line,
                    cards[index].timestamp.clone(),
                    false,
                );
            }
            cards[index].measurement = preview.measurement;
            if cards[index].kind == "tool_result" {
                let spawn = cards[index]
                    .related
                    .iter()
                    .filter_map(|id| index_by_id.get(id))
                    .copied()
                    .find(|&i| cards[i].spawn);
                if let Some(spawn) = spawn {
                    // Explicit child ID from a recognized spawn result, never
                    // inferred from chronology or a shared root session ID.
                    #[derive(Deserialize)]
                    struct SpawnResult {
                        agent_id: String,
                    }
                    if let Some(result) = serde_json::from_slice::<crate::ToolTextRecord>(&bytes)
                        .ok()
                        .and_then(|record| record.payload.output)
                        .and_then(|output| {
                            serde_json::from_str::<SpawnResult>(output.as_single_text()?).ok()
                        })
                    {
                        if !result.agent_id.is_empty() {
                            cards[spawn].child_id = Some(result.agent_id);
                        }
                    }
                }
            }
        }
    }
    // Coalesce an exact duplicate message representation only when the
    // completed user/assistant event independently identifies its role.
    cards.retain(|card| {
        !mirrored
            .get(&card.id)
            .is_some_and(|identity| projector.completed_messages.contains(identity))
    });
    let confirmed_prompt_groups: HashSet<_> = projector
        .extra
        .iter()
        .filter(|card| card.kind == "user_prompt")
        .map(|card| card.group.clone())
        .collect();
    for card in &mut cards {
        if card.label == "User-role context" && confirmed_prompt_groups.contains(&card.group) {
            card.label = "Additional user-role context · origin unverified".into();
            card.preview = None;
            card.measurement = None;
            card.item_index = None;
        }
    }
    cards.extend(projector.extra);
    let capacities: HashMap<_, _> = cards
        .iter()
        .filter_map(|card| {
            if card.kind == "turn" {
                card.context_window
                    .map(|capacity| (card.group.clone(), capacity))
            } else {
                None
            }
        })
        .collect();
    for card in &mut cards {
        if card.usage.is_some() {
            card.context_window = capacities.get(&card.group).copied();
        }
    }

    // Preserve the originally observed spawn call for a known child, and do
    // not count a second spawn branch or unlinked inherited spawn calls.
    let mut child_ids = HashSet::new();
    for card in &mut cards {
        if let Some(child) = &card.child_id {
            if !child_ids.insert(child.clone()) {
                card.child_id = None;
                card.spawn = false;
            }
        } else {
            card.spawn = false;
        }
    }
    let startup_end = startup_count.min(cards.len());
    cards[startup_end..].sort_by_key(|card| card.source.line.unwrap_or_default());
    cards.extend(projector.catalog_cards);
    cards.extend(inventory_cards);
    let resolved_encoding = selected_encoding.map(str::to_owned).or(encoding);
    Ok(Document {
        session,
        cards,
        diagnostics,
        baseline,
        observed,
        encoding: resolved_encoding,
        inline_children: HashMap::new(),
        child_spend: Vec::new(),
    })
}

fn add_metric(metric: &mut Metric, measurement: Option<&Measurement>) {
    metric.count += 1;
    match measurement {
        Some(Measurement {
            tokens: Some(tokens),
            ..
        }) => {
            metric.known_tokens = Some(metric.known_tokens.unwrap_or_default() + tokens);
            metric.estimated_tokens = Some(metric.estimated_tokens.unwrap_or_default() + tokens);
        }
        Some(Measurement {
            estimated_tokens: Some(est),
            ..
        }) => {
            metric.estimated_tokens = Some(metric.estimated_tokens.unwrap_or_default() + est);
            metric.unknown += 1;
        }
        _ => metric.unknown += 1,
    }
}

fn stats(cards: &[&Card]) -> Stats {
    let mut result = Stats::default();
    let mut identities = HashSet::new();
    let mut agent_ids = HashSet::new();
    let mut turns = HashSet::new();
    for card in cards {
        match card.kind.as_str() {
            "instruction" | "skill" => {
                let path_key = card
                    .reference
                    .as_deref()
                    .filter(|_| card.kind == "skill")
                    .unwrap_or(card.source.path.as_str());
                let label_key = if card.kind == "skill" {
                    ""
                } else {
                    card.label.as_str()
                };
                if identities.insert((card.kind.as_str(), path_key, label_key)) {
                    let metric = if card.kind == "instruction" {
                        &mut result.instructions
                    } else {
                        &mut result.skills
                    };
                    add_metric(metric, card.measurement.as_ref());
                }
            }
            "tool_call" | "extension_call" => {
                add_metric(&mut result.tool_calls, card.measurement.as_ref())
            }
            _ => {}
        }
        if let Some(child) = &card.child_id {
            if agent_ids.insert(child) {
                add_metric(&mut result.agents, None);
            }
        }
        if card.kind == "turn" && turns.insert(&card.group) {
            add_metric(&mut result.turns, None);
        }
    }
    // Turn totals measure distinct accessible records in observed turns, without
    // treating the turn marker itself as an unknown body.
    if result.turns.count > 0 {
        result.turns.unknown = 0;
        for card in cards.iter().filter(|card| {
            card.group.starts_with("Turn ") && !matches!(card.kind.as_str(), "turn" | "usage")
        }) {
            match card.measurement.as_ref() {
                Some(Measurement {
                    tokens: Some(tokens),
                    ..
                }) => {
                    result.turns.known_tokens =
                        Some(result.turns.known_tokens.unwrap_or_default() + tokens);
                    result.turns.estimated_tokens =
                        Some(result.turns.estimated_tokens.unwrap_or_default() + tokens);
                }
                Some(Measurement {
                    estimated_tokens: Some(est),
                    ..
                }) => {
                    result.turns.estimated_tokens =
                        Some(result.turns.estimated_tokens.unwrap_or_default() + est);
                    result.turns.unknown += 1;
                }
                _ => result.turns.unknown += 1,
            }
        }
    }
    result
}

impl Document {
    pub fn page(&self, branch: Option<&str>, scope: &str, filter: &str, offset: usize) -> Page<'_> {
        let cards = branch
            .and_then(|id| self.inline_children.get(id))
            .map(Vec::as_slice)
            .unwrap_or(&self.cards);
        let include_inventory = scope == "Current harness inventory"
            || filter == "available_skills"
            || filter.starts_with("id:inventory:");
        let scoped: Vec<_> = cards
            .iter()
            .filter(|card| {
                if scope == "all" {
                    include_inventory || card.group != "Current harness inventory"
                } else {
                    card.group == scope || card.request.as_deref() == Some(scope)
                }
            })
            .collect();
        let mut scopes = vec![Scope {
            id: "all".into(),
            title: "Selected session".into(),
        }];
        let mut seen = HashSet::new();
        for card in cards {
            if seen.insert(card.group.as_str()) {
                scopes.push(Scope {
                    id: card.group.clone(),
                    title: card.group.clone(),
                });
            }
            if let Some(request) = &card.request {
                if seen.insert(request.as_str()) {
                    scopes.push(Scope {
                        id: request.clone(),
                        title: format!("Request {}", request.chars().take(12).collect::<String>()),
                    });
                }
            }
        }
        let chip_cards = if scope == "all" && branch.is_none() {
            cards.iter().collect::<Vec<_>>()
        } else {
            scoped.clone()
        };
        let invocation_chips = invocation_chips(
            &chip_cards,
            if branch.is_none() {
                &self.child_spend
            } else {
                &[]
            },
        );
        let prompt_breakdowns = scoped
            .iter()
            .copied()
            .filter(|card| card.prompt_share.is_some())
            .collect();
        let stats = stats(&scoped);
        let (spend, requests) = summary::spend(&scoped);
        let turn_summaries = summary::turns(cards);
        let capabilities = summary::capabilities(&scoped, cards);
        let composition = summary::composition(&scoped);
        let top_items = summary::top_items(&scoped);
        let top_spikes = summary::top_spikes(&turn_summaries, &capabilities);
        let mut known_text_tokens = None;
        let mut estimated_text_tokens = None;
        let mut unknown_text_items = 0;
        let mut unique = HashSet::new();
        for card in scoped
            .iter()
            .filter(|card| !matches!(card.kind.as_str(), "turn" | "usage" | "request" | "agent"))
        {
            if !unique.insert(&card.id) {
                continue;
            }
            if let Some(m) = card.measurement.as_ref() {
                if let Some(tokens) = m.tokens {
                    known_text_tokens = Some(known_text_tokens.unwrap_or_default() + tokens);
                    estimated_text_tokens =
                        Some(estimated_text_tokens.unwrap_or_default() + tokens);
                } else if let Some(est) = m.estimated_tokens {
                    estimated_text_tokens = Some(estimated_text_tokens.unwrap_or_default() + est);
                    unknown_text_items += 1;
                } else {
                    unknown_text_items += 1;
                }
            } else {
                unknown_text_items += 1;
            }
        }
        let filtered: Vec<_> = scoped
            .into_iter()
            .filter(|card| {
                filter.is_empty()
                    || match filter {
                        "instructions" => card.kind == "instruction",
                        "skills" => card.kind == "skill",
                        "tool_definition" => card.kind == "tool_definition",
                        "tool_calls" => {
                            matches!(card.kind.as_str(), "tool_call" | "extension_call")
                        }
                        "tool_results" => card.kind == "tool_result",
                        "user_prompts" => {
                            card.kind == "user_prompt"
                                || (card.kind == "message" && card.label == "User message")
                        }
                        "messages" => matches!(
                            card.kind.as_str(),
                            "message" | "assistant_message" | "assistant_answer"
                        ),
                        "files" => card.kind == "file",
                        "mcp_calls" => card.kind == "mcp_call",
                        "commands" => card.kind == "command",
                        "available_skills" => {
                            card.kind == "skill"
                                && matches!(card.state.as_str(), "available" | "configured")
                        }
                        "discovered_skills" => card.kind == "skill" && card.state == "discovered",
                        "observed_skills" => {
                            card.kind == "skill"
                                && matches!(card.state.as_str(), "observed" | "included")
                        }
                        "skill_references" => card.kind == "skill" && card.state == "referenced",
                        "agents" => card.spawn || card.child_id.is_some(),
                        "turns" => card.group.starts_with("Turn "),
                        name => name
                            .strip_prefix("id:")
                            .map_or(card.label == name, |id| card.id == id),
                    }
            })
            .collect();
        let total = filtered.len();
        let entries = filtered.into_iter().skip(offset).take(PAGE_SIZE).collect();
        Page {
            cards: entries,
            stats,
            scopes,
            invocation_chips,
            prompt_breakdowns,
            total,
            known_text_tokens,
            estimated_text_tokens,
            unknown_text_items,
            spend,
            requests,
            turn_summaries,
            capabilities,
            composition,
            top_items,
            top_spikes,
            child_spend: if let Some(id) = branch {
                self.child_spend
                    .iter()
                    .find(|child| child.id == id)
                    .map(|child| child.children.clone())
                    .unwrap_or_default()
            } else {
                self.child_spend.clone()
            },
            next: (offset + PAGE_SIZE < total).then_some(offset + PAGE_SIZE),
        }
    }

    pub fn preview(&self, branch: Option<&str>, id: &str) -> io::Result<Option<String>> {
        let cards = branch
            .and_then(|branch| self.inline_children.get(branch))
            .map(Vec::as_slice)
            .unwrap_or(&self.cards);
        let Some(card) = cards.iter().find(|card| card.id == id) else {
            return Ok(None);
        };
        if let Some((baseline, index)) = card.item_index {
            if baseline {
                return baseline::instruction_preview(&self.baseline.items[index]);
            }
            return Ok(
                tool_preview(&self.observed.items[index], self.encoding.as_deref())?
                    .map(|preview| preview.text),
            );
        }
        Ok(card.detail.clone())
    }
}

// OTLP JSON trace exports: decode only explicitly supported scalar attributes.
// System prompts, input/output message arrays, and reasoning attributes are ignored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    resource_spans: Vec<ResourceSpans>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResourceSpans {
    scope_spans: Vec<ScopeSpans>,
}
#[derive(Deserialize)]
struct ScopeSpans {
    spans: Vec<Span>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Span {
    trace_id: String,
    span_id: String,
    #[serde(default)]
    parent_span_id: String,
    name: String,
    start_time_unix_nano: Option<String>,
    end_time_unix_nano: Option<String>,
    #[serde(default)]
    attributes: Vec<Attribute>,
}
#[derive(Deserialize)]
struct Attribute {
    key: String,
    value: Box<serde_json::value::RawValue>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttributeValue {
    string_value: Option<String>,
    int_value: Option<serde_json::Value>,
}
impl Span {
    fn attr(&self, key: &str) -> Option<AttributeValue> {
        let value = self.attributes.iter().find(|attr| attr.key == key)?;
        serde_json::from_str(value.value.get()).ok()
    }
    fn string(&self, key: &str) -> Option<String> {
        self.attr(key)?.string_value
    }
    fn number(&self, key: &str) -> Option<u64> {
        let value = self.attr(key)?.int_value?;
        value.as_u64().or_else(|| value.as_str()?.parse().ok())
    }
    fn id(&self) -> String {
        format!("{}:{}", self.trace_id, self.span_id)
    }
    fn parent(&self) -> String {
        format!("{}:{}", self.trace_id, self.parent_span_id)
    }
}

fn open_copilot(mut session: Session, encoding: Option<String>) -> io::Result<Document> {
    let export: Export = serde_json::from_reader(BufReader::new(File::open(&session.path)?))
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported Copilot OTLP JSON export",
            )
        })?;
    let mut spans: Vec<_> = export
        .resource_spans
        .into_iter()
        .flat_map(|resource| resource.scope_spans)
        .flat_map(|scope| scope.spans)
        .collect();
    spans.sort_by_key(|span| {
        span.start_time_unix_nano
            .as_deref()
            .and_then(|time| time.parse::<u64>().ok())
            .unwrap_or_default()
    });
    let mut seen_spans = HashSet::new();
    spans.retain(|span| seen_spans.insert(span.id()));
    let operations: HashMap<_, _> = spans
        .iter()
        .map(|span| {
            (
                span.id(),
                span.string("gen_ai.operation.name").unwrap_or_default(),
            )
        })
        .collect();
    let parents: HashMap<_, _> = spans
        .iter()
        .map(|span| (span.id(), span.parent()))
        .collect();
    let mut children = HashMap::<String, Vec<String>>::new();
    for span in &spans {
        if operations
            .get(&span.id())
            .is_some_and(|op| op == "invoke_agent")
            && operations
                .get(&span.parent())
                .is_some_and(|op| op == "execute_tool")
        {
            children.entry(span.parent()).or_default().push(span.id());
        }
    }
    fn branch_for(
        id: &str,
        parents: &HashMap<String, String>,
        branches: &HashSet<String>,
    ) -> Option<String> {
        let mut current = id.to_owned();
        let mut visited = HashSet::new();
        while visited.insert(current.clone()) {
            if branches.contains(&current) {
                return Some(current);
            }
            current = parents.get(&current)?.clone();
        }
        None
    }
    let branches: HashSet<_> = children.values().flatten().cloned().collect();
    let mut cards = Vec::new();
    let mut inline_children = HashMap::<String, Vec<Card>>::new();
    let mut detail_budget = 4 * 1024 * 1024;
    for span in &spans {
        let id = span.id();
        let op = operations.get(&id).map(String::as_str).unwrap_or_default();
        let kind = match op {
            "execute_tool" => "tool_call",
            "chat" => "request",
            "invoke_agent" => "agent",
            _ => continue,
        };
        let mut card = empty_card(
            id.clone(),
            kind,
            span.string("gen_ai.tool.name")
                .or_else(|| span.string("gen_ai.agent.name"))
                .unwrap_or_else(|| span.name.clone()),
            Source {
                path: session.path.to_string_lossy().into_owned(),
                line: None,
            },
            "Recorded spans".into(),
        );
        card.reference = Some(format!("trace {} · span {}", span.trace_id, span.span_id));
        card.timestamp = span.start_time_unix_nano.clone();
        card.model = span.string("gen_ai.request.model");
        if kind == "request" {
            card.request = Some(id.clone());
            let input = span.number("gen_ai.usage.input_tokens");
            let cached = span
                .number("gen_ai.usage.cache_read.input_tokens")
                .or_else(|| span.number("gen_ai.usage.cached_input_tokens"))
                .filter(|cached| input.is_some_and(|input| *cached <= input));
            card.usage = Some(Usage {
                input,
                output: span.number("gen_ai.usage.output_tokens"),
                cached,
                scope: "Recorded model request span",
            });
        }
        card.child_id = children.get(&id).and_then(|ids| ids.first().cloned());
        card.spawn = card.child_id.is_some();
        if let Some(text) = span.string("gen_ai.tool.call.arguments") {
            let (text, redacted) = baseline::redact(&text);
            card.preview = Some(excerpt(&text));
            if !redacted {
                card.measurement = Some(measure_text(
                    &text,
                    encoding
                        .as_deref()
                        .or_else(|| card.model.as_deref().and_then(baseline::encoding_for_model)),
                ));
            }
            if text.len() <= detail_budget {
                detail_budget -= text.len();
                card.detail = Some(text);
            }
        }
        let branch = branch_for(&id, &parents, &branches);
        let selected = if let Some(branch) = branch {
            inline_children.entry(branch).or_default()
        } else {
            &mut cards
        };
        let extra_branches: Vec<_> = children
            .get(&id)
            .into_iter()
            .flatten()
            .skip(1)
            .map(|child| {
                let mut extra = empty_card(
                    format!("{id}:spawn:{child}"),
                    "agent",
                    "Additional child agent".into(),
                    card.source.clone(),
                    card.group.clone(),
                );
                extra.reference = card.reference.clone();
                extra.timestamp = spans
                    .iter()
                    .find(|candidate| candidate.id() == *child)
                    .and_then(|candidate| candidate.start_time_unix_nano.clone());
                extra.child_id = Some(child.clone());
                extra.spawn = true;
                extra
            })
            .collect();
        if let Some(text) = span.string("gen_ai.tool.call.result") {
            let result_id = format!("{id}:result");
            let mut result = empty_card(
                result_id.clone(),
                "tool_result",
                "Tool result".into(),
                card.source.clone(),
                card.group.clone(),
            );
            result.reference = card.reference.clone();
            result.timestamp = span.end_time_unix_nano.clone();
            result.model = card.model.clone();
            let (text, redacted) = baseline::redact(&text);
            result.preview = Some(excerpt(&text));
            if !redacted {
                result.measurement = Some(measure_text(
                    &text,
                    encoding.as_deref().or_else(|| {
                        result
                            .model
                            .as_deref()
                            .and_then(baseline::encoding_for_model)
                    }),
                ));
            }
            if text.len() <= detail_budget {
                detail_budget -= text.len();
                result.detail = Some(text);
            }
            card.related.push(result_id);
            result.related.push(id);
            selected.push(card);
            selected.extend(extra_branches);
            selected.push(result);
        } else {
            selected.push(card);
            selected.extend(extra_branches);
        }
    }
    if cards.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "no supported Copilot agent spans found",
        ));
    }
    fn chronological(cards: &mut [Card]) {
        // Known span times determine order. Unknown result times remain
        // explicitly unknown and are placed after timestamped observations.
        cards.sort_by_key(|card| {
            card.timestamp
                .as_deref()
                .and_then(|time| time.parse::<u64>().ok())
                .unwrap_or(u64::MAX)
        });
    }
    chronological(&mut cards);
    for branch in inline_children.values_mut() {
        chronological(branch);
    }
    session.coverage = "partial";
    Ok(Document {
        session,
        cards,
        diagnostics: vec![
            "OTLP trace spans: user turn boundaries and request content may be unavailable".into(),
        ],
        baseline: Evidence::default(),
        observed: Evidence::default(),
        encoding,
        inline_children,
        child_spend: Vec::new(),
    })
}
