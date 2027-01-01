//! Antigravity stores conversation payloads in a binary format. The companion
//! brain directory is keyed by the same conversation ID and contains artifacts.
use super::*;

pub fn antigravity(session: Session, encoding: Option<String>) -> Document {
    let mut builder = Builder::new(session.clone(), encoding);
    builder.diagnostics.push("Antigravity conversation binary has no validated decoder; prompt, turn, invocation and token usage remain unavailable. Associated artifact references are recorded separately.".into());
    let Some(conversations) = session
        .path
        .parent()
        .filter(|p| p.file_name().is_some_and(|name| name == "conversations"))
    else {
        return builder.finish();
    };
    let Some(root) = conversations
        .parent()
        .filter(|p| p.file_name().is_some_and(|name| name == "antigravity"))
    else {
        return builder.finish();
    };
    let Some(id) = session.path.file_stem() else {
        return builder.finish();
    };
    let brain = root.join("brain");
    let artifacts = brain.join(id);
    if ![&brain, &artifacts]
        .iter()
        .all(|path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()))
    {
        return builder.finish();
    }
    let mut paths = Vec::new();
    let mut directories = vec![(artifacts, 0)];
    while let Some((dir, depth)) = directories.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok).take(256) {
            let Ok(ty) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if ty.is_dir() && depth < 3 && directories.len() < 64 {
                directories.push((path, depth + 1));
            } else if ty.is_file()
                && matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("md" | "txt" | "json" | "png" | "webp")
                )
            {
                paths.push(path);
            }
            if paths.len() >= 256 {
                break;
            }
        }
        if paths.len() >= 256 {
            break;
        }
    }
    paths.sort();
    for (index, path) in paths.into_iter().enumerate() {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let mut card = builder.card(
            format!("artifact:{index}"),
            "artifact",
            name.into(),
            None,
            "Associated Antigravity artifacts",
            None,
            None,
        );
        card.source.path = path.to_string_lossy().into_owned();
        card.reference = Some(format!("Conversation artifact directory: {}", session.id));
        card.state = "referenced".into();
        card.status = Some("Associated artifact".into());
        if path.extension().is_some_and(|ext| ext == "json") {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Metadata {
                summary: Option<String>,
                artifact_type: Option<String>,
                updated_at: Option<String>,
            }
            if let Ok(meta) = std::fs::symlink_metadata(&path) {
                if meta.is_file() && meta.len() <= 64 * 1024 {
                    if let Some(metadata) = File::open(&path).ok().and_then(|file| {
                        serde_json::from_reader::<_, Metadata>(BufReader::new(
                            file.take(64 * 1024 + 1),
                        ))
                        .ok()
                    }) {
                        card.timestamp = metadata.updated_at;
                        if let Some(kind) = metadata.artifact_type {
                            card.status = Some(format!("Associated artifact · {kind}"));
                        }
                        if let Some(summary) = metadata.summary {
                            card.preview = Some(excerpt(&baseline::redact(&summary).0));
                        }
                    }
                }
            }
        }
        builder.cards.push(card);
    }
    builder.finish()
}
