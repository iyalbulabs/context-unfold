//! Bounded local JSON-lines transport. All requests arrive from the extension
//! host over private stdio; no listener or model runtime is created.
use crate::{
    catalog::{self, ApprovedSource, Catalog},
    inspector::{self, Document},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};

#[derive(Deserialize)]
struct Request {
    id: u64,
    #[serde(flatten)]
    operation: Operation,
}
#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
enum Operation {
    Discover {
        sources: Vec<ApprovedSource>,
        workspaces: Vec<PathBuf>,
    },
    Baseline {
        workspace: PathBuf,
        codex_home: Option<PathBuf>,
        encoding: Option<String>,
    },
    Open {
        path: PathBuf,
        workspace: Option<PathBuf>,
        codex_home: Option<PathBuf>,
        encoding: Option<String>,
    },
    Page {
        path: PathBuf,
        branch: Option<String>,
        scope: String,
        filter: String,
        offset: usize,
    },
    Preview {
        path: PathBuf,
        branch: Option<String>,
        card: String,
    },
    Child {
        path: PathBuf,
        child: String,
        encoding: Option<String>,
    },
}

#[derive(Default)]
struct Worker {
    catalog: Catalog,
    documents: std::collections::HashMap<PathBuf, Document>,
    workspaces: Vec<PathBuf>,
}

impl Worker {
    fn handle(&mut self, operation: Operation) -> Result<Value, String> {
        match operation {
            Operation::Discover {
                sources,
                workspaces,
            } => {
                self.workspaces = workspaces;
                self.catalog = catalog::discover(&sources, &self.workspaces);
                self.documents.clear();
                serde_json::to_value(&self.catalog).map_err(|error| error.to_string())
            }
            Operation::Baseline {
                workspace,
                codex_home,
                encoding,
            } => {
                if !self.workspaces.contains(&workspace) {
                    return Err("Workspace was not approved".into());
                }
                let doc = inspector::current_baseline(&workspace, codex_home.as_deref(), encoding)
                    .map_err(|error| error.to_string())?;
                self.documents.clear();
                let result = json!({"session":doc.session,"diagnostics":doc.diagnostics,"page":doc.page(None,"all","",0)});
                self.documents.insert(workspace, doc);
                Ok(result)
            }
            Operation::Open {
                path,
                workspace,
                codex_home,
                encoding,
            } => {
                let session = self
                    .catalog
                    .sessions
                    .iter()
                    .find(|session| session.path == path)
                    .cloned()
                    .ok_or("Session was not approved")?;
                let workspace = workspace.filter(|path| self.workspaces.contains(path));
                let mut document = inspector::open(
                    session,
                    workspace.as_deref(),
                    codex_home.as_deref(),
                    encoding.clone(),
                )
                .map_err(|error| error.to_string())?;
                // Summarize linked child subagent token spend without merging child cards into parent totals.
                let mut seen_children = std::collections::HashSet::new();
                for card in &document.cards {
                    let Some(child_id) = card.child_id.as_deref() else {
                        continue;
                    };
                    if !seen_children.insert(child_id.to_owned()) {
                        continue;
                    }
                    if let Some(inline_cards) = document.inline_children.get(child_id) {
                        let refs: Vec<_> = inline_cards.iter().collect();
                        let spend = inspector::spend_cards(&refs);
                        let title = inline_cards
                            .first()
                            .map(|c| c.label.clone())
                            .unwrap_or_else(|| child_id.to_owned());
                        document.child_spend.push(inspector::ChildSpend {
                            id: child_id.to_owned(),
                            title,
                            turns: 0,
                            spend,
                        });
                        continue;
                    }
                    let child_session = self
                        .catalog
                        .sessions
                        .iter()
                        .find(|candidate| {
                            candidate.id == child_id
                                && candidate.provider == document.session.provider
                                && candidate.parent_id.as_deref()
                                    == Some(document.session.id.as_str())
                        })
                        .cloned();
                    if let Some(child_session) = child_session {
                        if child_session.path != path {
                            if let Ok(child_doc) =
                                inspector::open(child_session, None, None, encoding.clone())
                            {
                                let (turns, spend) = {
                                    let child_page = child_doc.page(None, "all", "", 0);
                                    (child_page.stats.turns.count, child_page.spend)
                                };
                                document.child_spend.push(inspector::ChildSpend {
                                    id: child_doc.session.id,
                                    title: child_doc.session.title,
                                    turns,
                                    spend,
                                });
                            }
                        }
                    }
                }
                self.documents.clear();
                let result = json!({"session":document.session,"diagnostics":document.diagnostics,"page":document.page(None,"all","",0)});
                self.documents.insert(path, document);
                Ok(result)
            }
            Operation::Page {
                path,
                branch,
                scope,
                filter,
                offset,
            } => {
                let document = self.documents.get(&path).ok_or("Open session first")?;
                if branch
                    .as_ref()
                    .is_some_and(|id| !document.inline_children.contains_key(id))
                {
                    return Err("Unknown child branch".into());
                }
                if offset > 10_000_000 {
                    return Err("Invalid page offset".into());
                }
                serde_json::to_value(document.page(branch.as_deref(), &scope, &filter, offset))
                    .map_err(|error| error.to_string())
            }
            Operation::Preview { path, branch, card } => {
                let document = self.documents.get(&path).ok_or("Open session first")?;
                if branch
                    .as_ref()
                    .is_some_and(|id| !document.inline_children.contains_key(id))
                {
                    return Err("Unknown child branch".into());
                }
                let text = document
                    .preview(branch.as_deref(), &card)
                    .map_err(|error| error.to_string())?;
                Ok(json!({"text":text}))
            }
            Operation::Child {
                path,
                child,
                encoding,
            } => {
                let parent = self
                    .documents
                    .get(&path)
                    .ok_or("Open parent session first")?;
                if parent.inline_children.contains_key(&child) {
                    let mut session = parent.session.clone();
                    session.id = child.clone();
                    session.parent_id = Some(parent.session.id.clone());
                    session.title = parent.inline_children[&child]
                        .first()
                        .map(|card| card.label.clone())
                        .unwrap_or_else(|| "Child agent".into());
                    return Ok(
                        json!({"session":session,"branch":child,"page":parent.page(Some(&child),"all","",0)}),
                    );
                }
                let session = self
                    .catalog
                    .sessions
                    .iter()
                    .find(|session| {
                        session.id == child
                            && session.provider == parent.session.provider
                            && session.parent_id.as_deref() == Some(parent.session.id.as_str())
                    })
                    .cloned();
                let Some(session) = session else {
                    return Ok(json!({"unavailable":true}));
                };
                if session.path == path {
                    return Ok(json!({"unavailable":true}));
                }
                let child_path = session.path.clone();
                if !self.documents.contains_key(&child_path) {
                    // Bound the number of retained open child captures.
                    if self.documents.len() >= 32 {
                        return Err("Child capture limit reached".into());
                    }
                    let doc = inspector::open(session, None, None, encoding)
                        .map_err(|error| error.to_string())?;
                    self.documents.insert(child_path.clone(), doc);
                }
                let doc = &self.documents[&child_path];
                Ok(
                    json!({"session":doc.session,"diagnostics":doc.diagnostics,"page":doc.page(None,"all","",0)}),
                )
            }
        }
    }
}

pub fn run(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut worker = Worker::default();
    loop {
        let mut line = Vec::new();
        let n = input
            .by_ref()
            .take(1024 * 1024 + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(());
        }
        if line.len() > 1024 * 1024 {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            serde_json::to_writer(
                &mut output,
                &json!({"id":null,"error":"request exceeds size limit"}),
            )?;
        } else {
            let response = match serde_json::from_slice::<Request>(&line) {
                Ok(request) => match worker.handle(request.operation) {
                    Ok(data) => json!({"id":request.id,"data":data}),
                    Err(error) => json!({"id":request.id,"error":error}),
                },
                Err(_) => json!({"id":null,"error":"invalid request"}),
            };
            serde_json::to_writer(&mut output, &response)?;
        }
        output.write_all(b"\n")?;
        output.flush()?;
    }
}
