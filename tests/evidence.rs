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

#[test]
fn offline_tokenizer_and_unknown_encoding() {
    use context_unfold::measure_text;
    assert_eq!(
        measure_text("hello world", Some("o200k_base")).tokens,
        Some(2)
    );
    assert_eq!(
        measure_text("hello world", Some("cl100k_base")).tokens,
        Some(2)
    );
    let code = measure_text("fn main() { println!(\"café 🦀\"); }", Some("o200k_base"));
    assert!(code.tokens.unwrap() > 0);
    assert!(code.bytes > code.characters);
    assert!(code.tokenizer.unwrap().contains("0.7.0"));
    assert_eq!(measure_text("anything", Some("unknown")).tokens, None);
}

#[test]
fn configured_scope_chain_and_safe_preview() {
    use context_unfold::baseline::{discover, instruction_preview};
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let workspace = root.path().join("child");
    fs::create_dir(root.path().join(".git")).unwrap();
    fs::create_dir(&workspace).unwrap();
    fs::create_dir_all(workspace.join(".agents/skills/example")).unwrap();
    fs::write(
        workspace.join(".agents/skills/example/SKILL.md"),
        "---\nname: example\n---\nbody",
    )
    .unwrap();
    fs::write(root.path().join("AGENTS.md"), "hello world").unwrap();
    fs::write(
        workspace.join("AGENTS.md"),
        "Use Rust.\npassword=synthetic-secret\n",
    )
    .unwrap();
    fs::write(home.path().join("AGENTS.md"), "Global instruction").unwrap();
    fs::write(home.path().join("config.toml"), "model = 'gpt-5'\n[mcp_servers.example]\ncommand = 'synthetic-command'\n[mcp_servers.disabled]\nenabled = false").unwrap();
    let evidence = discover(&workspace, Some(home.path()), None).unwrap();
    assert_eq!(evidence.items.len(), 5);
    assert_eq!(evidence.model.as_deref(), Some("gpt-5"));
    let instructions: Vec<_> = evidence
        .items
        .iter()
        .filter(|item| item.kind == Kind::Instruction)
        .collect();
    assert_eq!(instructions.len(), 3);
    assert_eq!(
        instructions[1].measurement.as_ref().unwrap().tokens,
        Some(2)
    );
    assert_eq!(
        instruction_preview(instructions[2]).unwrap().as_deref(),
        Some("Use Rust.\n[redacted]\n")
    );
    let serialized = serde_json::to_string(&evidence).unwrap();
    assert!(!serialized.contains("synthetic-command"));
    assert!(!serialized.contains("synthetic-secret"));
    assert!(!serialized.contains("disabled"));
    fs::write(workspace.join("AGENTS.md"), "changed").unwrap();
    assert!(instruction_preview(instructions[2]).unwrap().is_none());
}

#[test]
fn usage_is_reported_per_event_and_cache_is_a_subset() {
    let fixture = include_str!("fixtures/demo-session.jsonl");
    let evidence = parse_codex(Cursor::new(fixture), Path::new("demo.jsonl")).unwrap();
    assert_eq!(evidence.turns.len(), 2);
    assert_eq!(evidence.usage.len(), 2);
    assert_eq!(evidence.usage[0].input_tokens, 1240);
    assert_eq!(evidence.usage[0].cached_input_tokens, Some(320));
    assert_eq!(evidence.usage[0].model.as_deref(), Some("gpt-5"));
    assert_eq!(
        evidence.turns[0].usage_ids,
        vec![evidence.usage[0].id.clone()]
    );
    assert_eq!(evidence.items.len(), 6);
    assert_eq!(evidence.relationships.len(), 3);
    assert!(
        evidence
            .items
            .iter()
            .all(|item| item.state == State::ObservedAction)
    );
}

#[test]
fn explicit_tool_preview_counts_text_but_rejects_changed_or_sensitive_records() {
    use context_unfold::{codex_session, tool_preview};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.jsonl");
    let fixture = include_str!("fixtures/demo-session.jsonl");
    fs::write(&path, fixture).unwrap();
    let capture = codex_session(&path).unwrap();
    let preview = tool_preview(&capture.items[1], None).unwrap().unwrap();
    assert_eq!(preview.text, "hello world");
    assert_eq!(preview.measurement.unwrap().tokens, Some(2));
    fs::write(
        &path,
        fixture.replace("hello world", "password=synthetic-secret"),
    )
    .unwrap();
    assert!(tool_preview(&capture.items[1], None).unwrap().is_none());
    let capture = codex_session(&path).unwrap();
    let preview = tool_preview(&capture.items[1], None).unwrap().unwrap();
    assert_eq!(preview.text, "[redacted]");
    assert!(preview.redacted);
    assert!(preview.measurement.is_none());
}

#[test]
fn malformed_large_and_unmatched_records_remain_partial() {
    let oversized = "x".repeat(4 * 1024 * 1024 + 10);
    let input = format!(
        "{oversized}\n{{\"type\":\"response_item\",\"payload\":{{\"type\":\"function_call_output\",\"call_id\":\"missing\"}}}}\n"
    );
    let evidence = parse_codex(Cursor::new(input), Path::new("partial.jsonl")).unwrap();
    assert_eq!(evidence.diagnostics.len(), 1);
    assert_eq!(evidence.items[0].source.line, Some(2));
    assert!(evidence.relationships.is_empty());
    assert!(evidence.turns.is_empty());
}

#[test]
fn direct_file_references_and_skill_frontmatter_have_scoped_evidence() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join(".agents/skills/example")).unwrap();
    fs::write(
        dir.path().join(".agents/skills/example/SKILL.md"),
        "---\nname: example\ndescription: hello\n---\nBODY-NEVER-ACCOUNTED",
    )
    .unwrap();
    fs::write(dir.path().join("guide.md"), "file contents are not read").unwrap();
    fs::write(
        dir.path().join("AGENTS.md"),
        "Read [guide](guide.md).\nIgnore [outside](../private.md).",
    )
    .unwrap();
    let evidence =
        context_unfold::baseline::discover(dir.path(), None, Some("o200k_base")).unwrap();
    assert_eq!(evidence.relationships.len(), 1);
    assert_eq!(evidence.relationships[0].relation, "references");
    assert_eq!(evidence.relationships[0].evidence.line, Some(1));
    let file = evidence
        .items
        .iter()
        .find(|item| item.kind == Kind::File)
        .unwrap();
    assert!(file.measurement.is_none());
    let skill = evidence
        .items
        .iter()
        .find(|item| item.kind == Kind::Skill)
        .unwrap();
    assert_eq!(
        skill.measurement.as_ref().unwrap().characters,
        "---\nname: example\ndescription: hello\n---\n"
            .chars()
            .count()
    );
    let preview = context_unfold::baseline::instruction_preview(skill)
        .unwrap()
        .unwrap();
    assert!(!preview.contains("BODY-NEVER-ACCOUNTED"));
}

#[test]
fn visible_messages_are_observed_and_provider_or_reasoning_content_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("messages.jsonl");
    fs::write(&path, concat!(
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"fixture\",\"cwd\":\"/synthetic\"}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"turn_started\"}}\n",
        "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-5\"}}\n",
        "{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"developer\",\"content\":[{\"type\":\"input_text\",\"text\":\"private-provider-instruction\"}]}}\n",
        "{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"hello world\"}]}}\n",
        "{\"type\":\"response_item\",\"payload\":{\"type\":\"reasoning\",\"summary\":\"hidden\"}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"turn_completed\"}}\n"
    )).unwrap();
    let evidence = context_unfold::codex_session(&path).unwrap();
    assert_eq!(evidence.session_id.as_deref(), Some("fixture"));
    assert_eq!(evidence.session_cwd.as_deref(), Some("/synthetic"));
    assert_eq!(evidence.items.len(), 1);
    assert_eq!(evidence.items[0].kind, Kind::Message);
    assert_eq!(evidence.items[0].state, State::ObservedAction);
    assert_eq!(
        context_unfold::tool_preview(&evidence.items[0], None)
            .unwrap()
            .unwrap()
            .measurement
            .unwrap()
            .tokens,
        Some(2)
    );
    let serialized = serde_json::to_string(&evidence).unwrap();
    assert!(!serialized.contains("private-provider-instruction"));
    assert!(!serialized.contains("hidden"));
}

#[test]
fn catalog_sorts_by_created_record_time_across_workspaces() {
    use context_unfold::catalog::{ApprovedSource, Provider, discover};
    let dir = tempfile::tempdir().unwrap();
    let older = dir.path().join("rollout-older.jsonl");
    let newer = dir.path().join("rollout-newer.jsonl");
    fs::write(&newer, r#"{"type":"session_meta","timestamp":"2027-01-01T00:00:00Z","payload":{"id":"new","cwd":"/other"}}"#).unwrap();
    fs::write(&older, r#"{"type":"session_meta","timestamp":"2026-01-01T00:00:00Z","payload":{"id":"old","cwd":"/different"}}"#).unwrap();
    let source = ApprovedSource {
        provider: Provider::Codex,
        path: dir.path().to_owned(),
        directory: true,
        workspace_hint: None,
        title_index: None,
    };
    let catalog = discover(&[source], &[dir.path().to_owned()]);
    assert_eq!(catalog.sessions.len(), 2);
    assert_eq!(catalog.sessions[0].id, "new");
    assert_eq!(catalog.sessions[0].created_source, "session record");
    assert!(catalog.sessions[0].created_ms > catalog.sessions[1].created_ms);
}

#[test]
fn canonical_codex_usage_replaces_legacy_snapshot_in_same_turn() {
    let records = r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"turn"}}
{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":100}}}}
{"type":"token_usage_record","payload":{"response_id":"a","turn_id":"turn","model":"gpt-5","usage":{"input_tokens":100,"cached_input_tokens":10,"output_tokens":5}}}
{"type":"token_usage_record","payload":{"response_id":"a","turn_id":"turn","model":"gpt-5","usage":{"input_tokens":100,"cached_input_tokens":10,"output_tokens":5}}}
"#;
    let evidence = parse_codex(Cursor::new(records), Path::new("synthetic.jsonl")).unwrap();
    assert_eq!(evidence.usage.len(), 1);
    assert_eq!(evidence.usage[0].coverage, "response");
    assert_eq!(evidence.usage[0].input_tokens, 100);
    assert_eq!(evidence.usage[0].output_tokens, Some(5));
    assert_eq!(evidence.turns[0].usage_ids.len(), 1);
}

#[test]
fn supported_harnesses_exclude_hidden_reasoning_and_link_tools() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for (provider, filename) in [
        (Provider::CopilotCli, "copilot-cli.jsonl"),
        (Provider::VscodeChat, "vscode-chat.jsonl"),
        (Provider::ClaudeCode, "claude.jsonl"),
        (Provider::GeminiCli, "gemini.json"),
    ] {
        let path = root.join(filename);
        let session = session_metadata(&path, provider, true).unwrap();
        assert_eq!(session.created_source, "session record");
        let doc = inspector::open(session, None, None, Some("o200k_base".into())).unwrap();
        let page = doc.page(None, "all", "", 0);
        assert_eq!(page.stats.tool_calls.count, 1, "{filename}");
        assert_eq!(page.stats.turns.count, 1, "{filename}");
        let output = serde_json::to_string(&page).unwrap();
        assert!(!output.contains("SYNTHETIC-HIDDEN-REASONING"));
        assert!(!output.contains("SYNTHETIC-PROTECTED-CONTENT"));
        if provider == Provider::VscodeChat {
            assert_eq!(doc.session.title, "Synthetic saved chat");
        }
        if provider != Provider::VscodeChat {
            assert!(
                page.cards
                    .iter()
                    .any(|card| card.kind == "tool_result" && !card.related.is_empty())
            );
        }
    }
}

#[test]
fn codex_tool_discovery_and_configuration_are_metadata_only() {
    let fixture = r#"{"type":"session_meta","payload":{"id":"synthetic"}}
{"type":"response_item","payload":{"type":"additional_tools","role":"developer","tools":[{"name":"example","description":"SYNTHETIC-PROTECTED-SCHEMA","tools":[{"name":"read","description":"SYNTHETIC-PRIVATE"}]}]}}
{"type":"response_item","payload":{"type":"configuration_update","reasoning":{"effort":"high"}}}
{"type":"response_item","payload":{"type":"compaction","encrypted_content":"SYNTHETIC-ENCRYPTED"}}
"#;
    let evidence = parse_codex(Cursor::new(fixture), Path::new("fixture.jsonl")).unwrap();
    assert_eq!(evidence.items[0].label, "example.read");
    assert_eq!(evidence.items[0].state, State::Discovered);
    assert_eq!(evidence.items[1].kind, Kind::Configuration);
    assert_eq!(evidence.items[2].kind, Kind::Compaction);
    assert!(
        !serde_json::to_string(&evidence)
            .unwrap()
            .contains("SYNTHETIC-PROTECTED")
    );
}
