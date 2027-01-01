use context_unfold::{Kind, State, parse_codex, workspace_baseline};
use std::{fs, io::Cursor, path::Path};

#[test]
fn baseline_measures_unicode_and_prefers_override() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("AGENTS.md"), "ignored").unwrap();
    fs::write(dir.path().join("AGENTS.override.md"), "é🦀\n").unwrap();
    let evidence = workspace_baseline(dir.path()).unwrap();
    assert_eq!(evidence.items.len(), 1);
    let item = &evidence.items[0];
    assert_eq!(item.state, State::Configured);
    let count = item.measurement.as_ref().unwrap();
    assert_eq!(count.characters, 3);
    assert_eq!(count.bytes, 7);
    assert_eq!(count.tokens, None);
    assert_eq!(evidence, workspace_baseline(dir.path()).unwrap());
}

#[cfg(unix)]
#[test]
fn baseline_does_not_follow_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("AGENTS.md")).unwrap();
    let evidence = workspace_baseline(dir.path()).unwrap();
    assert!(evidence.items.is_empty());
    assert_eq!(evidence.diagnostics.len(), 1);
}

#[test]
fn session_links_only_matching_calls_and_omits_private_content() {
    let fixture = include_str!("fixtures/codex-synthetic.jsonl");
    let path = Path::new("synthetic.jsonl");
    let evidence = parse_codex(Cursor::new(fixture), path).unwrap();
    assert_eq!(evidence, parse_codex(Cursor::new(fixture), path).unwrap());
    assert_eq!(evidence.items.len(), 3);
    assert_eq!(evidence.items[0].kind, Kind::ToolCall);
    assert_eq!(evidence.items[1].kind, Kind::ToolResult);
    assert_eq!(evidence.relationships.len(), 1);
    assert_eq!(evidence.relationships[0].evidence.line, Some(5));
    assert_eq!(evidence.turns[0].item_ids.len(), 2);
    assert_eq!(evidence.turns[0].coverage, "partial");
    assert_eq!(evidence.diagnostics.len(), 2);
    assert!(
        !serde_json::to_string(&evidence)
            .unwrap()
            .contains("synthetic-private")
    );
}
