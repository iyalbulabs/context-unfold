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
    fn context_for_tool(&mut self, card: &Card, arguments: &str, completed: bool) {
        let name = card.label.as_str();
        let reader = matches!(
            name,
            "Read" | "read_file" | "view" | "copilot_readFile" | "readFile"
        );
        let value = serde_json::from_str::<serde_json::Value>(arguments).ok();
        if matches!(name, "Skill" | "skill" | "activate_skill") {
            let skill = value
                .as_ref()
                .and_then(|v| v.get("skill").or_else(|| v.get("name")))
                .and_then(|v| v.as_str());
            if let Some(skill) = skill {
                let mut event = card.clone();
                event.id = format!("{}:skill", card.id);
                event.kind = "skill".into();
                event.label = skill.into();
                event.status = Some("Invoked".into());
                event.measurement = None;
                event.detail = None;
                event.preview = None;
                self.cards.push(event);
            }
        }
        for path in referenced_context_paths(arguments) {
            if self.cards.iter().rev().take(20).any(|event| {
                event.id.starts_with(&format!("{}:context:", card.id))
                    && event.reference.as_deref() == Some(path.as_str())
            }) {
                continue;
            }
            let mut event = card.clone();
            event.id = format!("{}:context:{}", card.id, crate::hash(&path));
            event.kind = if path.ends_with("SKILL.md") {
                "skill"
            } else {
                "instruction"
            }
            .into();
            event.label = if event.kind == "skill" {
                Path::new(&path)
                    .parent()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone())
            } else {
                path.rsplit('/').next().unwrap_or(&path).into()
            };
            event.reference = Some(path);
            event.state = if reader && completed {
                "observed"
            } else {
                "referenced"
            }
            .into();
            event.status = (reader && completed).then(|| "Read".into());
            event.measurement = None;
            event.detail = None;
            event.preview = None;
            self.cards.push(event);
        }
    }
    fn call(&mut self, mut card: Card, call_id: Option<&str>) {
        if let Some(id) = call_id {
            if self.calls.contains_key(id) {
                return;
            }
            self.calls.insert(id.into(), self.cards.len());
        }
        if card.label.starts_with("mcp__") || card.label.starts_with("mcp_") {
            card.kind = "mcp_call".into();
        }
        // Preserve the call index before appending context references.
        let arguments = card.detail.clone();
        let completed = card.status.as_deref() == Some("Completed");
        self.cards.push(card.clone());
        if let Some(arguments) = arguments {
            self.context_for_tool(&card, &arguments, completed);
        }
    }
    fn result(&mut self, mut card: Card, call_id: Option<&str>) {
        if let Some(index) = call_id.and_then(|id| self.calls.get(id)).copied() {
            card.related.push(self.cards[index].id.clone());
            self.cards[index].related.push(card.id.clone());
            if card.status.as_deref() == Some("Completed") {
                let prefix = format!("{}:context:", self.cards[index].id);
                if matches!(
                    self.cards[index].label.as_str(),
                    "Read" | "read_file" | "view" | "copilot_readFile" | "readFile"
                ) {
                    for event in &mut self.cards {
                        if event.id.starts_with(&prefix) {
                            event.state = "observed".into();
                            event.status = Some("Read".into());
                        }
                    }
                }
            }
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

mod antigravity;
mod claude;
mod copilot_cli;
mod gemini;
mod vscode_chat;
pub use antigravity::antigravity;
pub use claude::claude;
pub use copilot_cli::copilot_cli;
pub use gemini::gemini;
pub use vscode_chat::vscode_chat;

pub fn opaque(session: Session, encoding: Option<String>) -> Document {
    let mut builder = Builder::new(session, encoding);
    builder.diagnostics.push("Found a local harness session record, but this format has no validated decoder. Its contents have not been opened.".into());
    builder.finish()
}
