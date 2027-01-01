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
    assert_eq!(evidence.items.len(), 2);
    assert_eq!(evidence.items[0].kind, Kind::Instruction);
    assert_eq!(evidence.items[1].kind, Kind::Message);
    assert_eq!(evidence.items[0].state, State::ObservedAction);
    assert_eq!(
        context_unfold::tool_preview(&evidence.items[1], None)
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

#[test]
fn turn_overview_uses_explicit_prompt_and_provider_response_usage() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.jsonl");
    let fixture = concat!(
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"synthetic\",\"thread_source\":\"user\",\"source\":\"vscode\"}}\n",
        "{\"type\":\"event_msg\",\"timestamp\":\"2027-01-01T00:00:00Z\",\"payload\":{\"type\":\"task_started\",\"turn_id\":\"t\",\"model_context_window\":1000}}\n",
        "{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"hello world\"}]}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"UserMessage\",\"id\":\"prompt\",\"content\":[{\"type\":\"text\",\"text\":\"hello world\"}]}}}\n",
        "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-5\"}}\n",
        "{\"type\":\"response_item\",\"payload\":{\"type\":\"custom_tool_call\",\"name\":\"exec\",\"call_id\":\"wrapper\",\"input\":\"await tools.mcp__example__search({});\"}}\n",
        "{\"type\":\"response_item\",\"payload\":{\"type\":\"custom_tool_call_output\",\"call_id\":\"wrapper\",\"output\":[{\"type\":\"input_text\",\"text\":\"Script completed\\nOutput:\\nok\"}]}}\n",
        "{\"type\":\"token_usage_record\",\"payload\":{\"response_id\":\"req1\",\"turn_id\":\"t\",\"usage\":{\"input_tokens\":100,\"cached_input_tokens\":20,\"output_tokens\":5}}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"McpToolCall\",\"id\":\"mcp1\",\"server\":\"example\",\"tool\":\"search\",\"status\":\"completed\"}}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"CommandExecution\",\"id\":\"cmd1\",\"command\":\"ls\",\"exit_code\":0}}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"AgentMessage\",\"id\":\"answer\",\"phase\":\"final_answer\",\"content\":[{\"type\":\"Text\",\"text\":\"Done.\"}]}}}\n",
        "{\"type\":\"token_usage_record\",\"payload\":{\"response_id\":\"req2\",\"turn_id\":\"t\",\"usage\":{\"input_tokens\":120,\"cached_input_tokens\":80,\"output_tokens\":3}}}\n",
        "{\"type\":\"event_msg\",\"timestamp\":\"2027-01-01T00:00:01Z\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"t\"}}\n"
    );
    fs::write(&path, fixture).unwrap();
    let session = session_metadata(&path, Provider::Codex, true).unwrap();
    assert_eq!(session.origin, "user");
    let doc = inspector::open(session, None, None, Some("o200k_base".into())).unwrap();
    let page = serde_json::to_value(doc.page(None, "all", "", 0)).unwrap();
    assert_eq!(page["spend"]["requests"], 2);
    assert_eq!(page["spend"]["input"], 220);
    assert_eq!(page["spend"]["cached"], 100);
    assert_eq!(page["spend"]["fresh_input"], 120);
    assert_eq!(page["spend"]["output"], 8);
    assert_eq!(page["spend"]["peak_input"], 120);
    assert_eq!(page["spend"]["context_window"], 1000);
    assert_eq!(page["turn_summaries"][0]["prompt"], "hello world");
    assert_eq!(page["turn_summaries"][0]["prompt_line"], 4);
    assert_eq!(page["turn_summaries"][0]["answer"], "Done.");
    assert_eq!(page["capabilities"]["observed_mcp"], 1);
    assert_eq!(page["capabilities"]["mcp_references"], 1);
    assert_eq!(page["capabilities"]["executed_commands"], 1);
    assert_eq!(
        doc.cards
            .iter()
            .filter(|card| card.preview.as_deref() == Some("hello world"))
            .count(),
        1
    );
}

#[test]
fn session_origin_uses_explicit_thread_metadata() {
    use context_unfold::catalog::{Provider, session_metadata};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("guardian.jsonl");
    fs::write(&path,r#"{"type":"session_meta","payload":{"id":"guardian","thread_source":"guardian_review","parent_thread_id":"parent","source":{"subagent":{"other":"guardian"}}}}"#).unwrap();
    let session = session_metadata(&path, Provider::Codex, true).unwrap();
    assert_eq!(session.origin, "guardian_review");
    assert_eq!(session.parent_id.as_deref(), Some("parent"));
}

#[test]
fn harness_inventory_stays_separate_from_session_events_and_persists_capabilities() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    fs::create_dir_all(home.path().join("skills/alpha")).unwrap();
    fs::write(
        home.path().join("skills/alpha/SKILL.md"),
        "---\nname: alpha\n---\nbody",
    )
    .unwrap();
    fs::create_dir_all(
        home.path()
            .join("plugins/cache/market/example/1.0.0/skills/beta"),
    )
    .unwrap();
    fs::write(
        home.path()
            .join("plugins/cache/market/example/1.0.0/skills/beta/SKILL.md"),
        "---\nname: beta\n---\nbody",
    )
    .unwrap();
    fs::write(
        home.path()
            .join("plugins/cache/market/example/1.0.0/.mcp.json"),
        r#"{"mcpServers":{"plugin_srv":{"command":"ignored"}}}"#,
    )
    .unwrap();
    let path = dir.path().join("session.jsonl");
    fs::write(
        &path,
        concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"inv-test\",\"thread_source\":\"user\"}}\n",
            "{\"type\":\"world_state\",\"payload\":{\"private\":\"ignored\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\",\"turn_id\":\"t1\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"UserMessage\",\"id\":\"u1\",\"content\":[{\"type\":\"text\",\"text\":\"check context\"}]}}}\n",
            "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-6.2-sol\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"t1\"}}\n"
        ),
    )
    .unwrap();
    let session = session_metadata(&path, Provider::Codex, true).unwrap();
    let doc = inspector::open(session, None, Some(home.path()), None).unwrap();
    assert!(doc.diagnostics.is_empty());
    let default_page = doc.page(None, "all", "", 0);
    assert_eq!(default_page.stats.skills.count, 0);
    assert!(default_page.capabilities.available_skills >= 2);
    assert_eq!(default_page.capabilities.configured_mcp, 1);
    assert!(
        default_page
            .cards
            .iter()
            .all(|card| card.group != "Current harness inventory")
    );
    assert!(default_page.cards.iter().any(|card| card.group == "Turn 1"));
    assert_eq!(default_page.composition[0].category, "User prompts");
    assert_eq!(default_page.composition[0].characters, 13);
    assert_eq!(default_page.composition[0].tokens, None);

    let turn_page = doc.page(None, "Turn 1", "", 0);
    assert!(turn_page.capabilities.available_skills >= 2);
    assert_eq!(turn_page.capabilities.configured_mcp, 1);

    let available = doc.page(None, "all", "available_skills", 0);
    assert!(available.total >= 2);
    assert!(available.cards.iter().all(|card| card.kind == "skill"));
}

#[test]
fn subagent_activity_links_child_without_duplicate_or_unlinked_spawn_branches() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spawns.jsonl");
    fs::write(
        &path,
        concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"parent\",\"thread_source\":\"user\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\",\"turn_id\":\"t1\"}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\",\"call_id\":\"c1\",\"name\":\"spawn_agent\",\"arguments\":\"{}\"}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"call_id\":\"c1\",\"output\":\"{\\\"task_name\\\":\\\"/root/Avicenna\\\"}\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"SubAgentActivity\",\"id\":\"a1\",\"kind\":\"started\",\"agent_thread_id\":\"child-1\",\"agent_path\":\"/root/Avicenna\"}}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"SubAgentActivity\",\"id\":\"a2\",\"kind\":\"completed\",\"agent_thread_id\":\"child-1\",\"agent_path\":\"/root/Avicenna\"}}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"t1\"}}\n"
        ),
    )
    .unwrap();
    let session = session_metadata(&path, Provider::Codex, true).unwrap();
    let doc = inspector::open(session, None, None, None).unwrap();
    let spawns: Vec<_> = doc.cards.iter().filter(|card| card.spawn).collect();
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0].child_id.as_deref(), Some("child-1"));
    assert_eq!(spawns[0].label, "Subagent started · Avicenna");
    let page = doc.page(None, "all", "", 0);
    assert_eq!(page.stats.agents.count, 1);
}

#[test]
fn copilot_cli_groups_user_prompt_with_multi_step_assistant_turns() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.jsonl");
    fs::write(
        &path,
        concat!(
            "{\"type\":\"session.start\",\"id\":\"s1\",\"timestamp\":\"2027-01-01T00:00:00Z\",\"data\":{\"sessionId\":\"cli-1\",\"startTime\":\"2027-01-01T00:00:00Z\",\"selectedModel\":\"gpt-5\"}}\n",
            "{\"type\":\"user.message\",\"id\":\"u1\",\"data\":{\"turnId\":\"0\",\"content\":\"Explain token spend\"}}\n",
            "{\"type\":\"assistant.turn_start\",\"id\":\"t0\",\"data\":{\"turnId\":\"0\"}}\n",
            "{\"type\":\"assistant.message\",\"id\":\"m0\",\"data\":{\"turnId\":\"0\",\"content\":\"\"}}\n",
            "{\"type\":\"tool.execution_start\",\"id\":\"tc1\",\"data\":{\"turnId\":\"0\",\"toolCallId\":\"c1\",\"toolName\":\"view\",\"arguments\":\"{}\"}}\n",
            "{\"type\":\"tool.execution_complete\",\"id\":\"tr1\",\"data\":{\"turnId\":\"0\",\"toolCallId\":\"c1\",\"result\":{\"content\":\"ok\"}}}\n",
            "{\"type\":\"session.usage_record\",\"id\":\"us0\",\"data\":{\"turnId\":\"0\",\"usage\":{\"serviceRequestId\":\"r1\",\"inputTokens\":1000,\"cacheReadTokens\":400,\"outputTokens\":50}}}\n",
            "{\"type\":\"assistant.turn_start\",\"id\":\"t1\",\"data\":{\"turnId\":\"1\"}}\n",
            "{\"type\":\"assistant.message\",\"id\":\"m1\",\"data\":{\"turnId\":\"1\",\"content\":\"Here is the breakdown.\"}}\n",
            "{\"type\":\"session.usage_record\",\"id\":\"us1\",\"data\":{\"turnId\":\"1\",\"usage\":{\"serviceRequestId\":\"r2\",\"inputTokens\":1200,\"cacheReadTokens\":900,\"outputTokens\":80}}}\n"
        ),
    )
    .unwrap();
    let session = session_metadata(&path, Provider::CopilotCli, true).unwrap();
    let doc = inspector::open(session, None, None, None).unwrap();
    let page = doc.page(None, "all", "", 0);
    assert_eq!(page.turn_summaries.len(), 1);
    assert_eq!(
        page.turn_summaries[0].prompt.as_deref(),
        Some("Explain token spend")
    );
    assert_eq!(
        page.turn_summaries[0].answer.as_deref(),
        Some("Here is the breakdown.")
    );
    assert_eq!(page.turn_summaries[0].spend.requests, 2);
    assert_eq!(page.turn_summaries[0].spend.input, Some(2200));
}

#[test]
fn developer_skills_catalog_and_nested_global_skills_are_discovered_and_reads_observed() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let global_skills = dir.path().join(".agents/skills");
    fs::create_dir_all(global_skills.join("caveman")).unwrap();
    fs::write(
        global_skills.join("caveman/SKILL.md"),
        "---\nname: caveman\ndescription: brief\n---\nSECRET-SKILL-BODY",
    )
    .unwrap();
    fs::create_dir_all(global_skills.join("foundry/finetuning")).unwrap();
    fs::write(
        global_skills.join("foundry/finetuning/SKILL.md"),
        "---\nname: finetuning\ndescription: tune\n---\nBODY",
    )
    .unwrap();
    let caveman_path = global_skills
        .join("caveman/SKILL.md")
        .to_string_lossy()
        .into_owned();
    let root_str = global_skills.to_string_lossy().into_owned();
    let path = dir.path().join("session.jsonl");
    let dev_text = format!(
        "PRIVATE-SYSTEM-PROSE\n<skills_instructions>\n### Skill roots\n- `r0` = `{root_str}`\n### Available skills\n- caveman: (file: r0/caveman/SKILL.md)\n- finetuning: (file: r0/foundry/finetuning/SKILL.md)\n</skills_instructions>\n<tools>\nDeferred tool namespaces:\n- mcp__codex_apps__notion:PRIVATE-TOOL-DESC\n</tools>"
    );
    let record = serde_json::json!({
        "type": "response_item",
        "payload": {
            "type": "message",
            "role": "developer",
            "content": [{"type": "input_text", "text": dev_text}]
        }
    });
    let cmd_record = serde_json::json!({
        "type": "event_msg",
        "payload": {
            "type": "item_completed",
            "item": {
                "type": "CommandExecution",
                "id": "cmd-skill",
                "command": format!("cat {caveman_path}"),
                "exit_code": 0
            }
        }
    });
    fs::write(
        &path,
        format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"s1\",\"thread_source\":\"user\"}}}}\n{record}\n{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_started\",\"turn_id\":\"t1\"}}}}\n{cmd_record}\n{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"t1\"}}}}\n"
        ),
    )
    .unwrap();
    let session = session_metadata(&path, Provider::Codex, true).unwrap();
    let doc = inspector::open(session, None, None, Some("o200k_base".into())).unwrap();
    let page = doc.page(None, "all", "", 0);
    assert_eq!(page.stats.skills.count, 2);
    assert_eq!(page.capabilities.discovered_skills, 2);
    assert_eq!(page.capabilities.observed_skills, 1);
    assert_eq!(page.capabilities.discovered_tools, 1);
    let serialized = serde_json::to_string(&page).unwrap();
    assert!(!serialized.contains("PRIVATE-SYSTEM-PROSE"));
    assert!(!serialized.contains("PRIVATE-TOOL-DESC"));
    assert!(!serialized.contains("SECRET-SKILL-BODY"));
    assert!(!serialized.contains("description: brief"));
}

#[test]
fn spend_spikes_request_steps_and_offline_estimates_reconcile() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flame.jsonl");
    fs::write(
        &path,
        concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"flame\",\"thread_source\":\"user\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\",\"turn_id\":\"t1\",\"model_context_window\":200000}}\n",
            "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-6.2-sol\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"UserMessage\",\"id\":\"u1\",\"content\":[{\"type\":\"text\",\"text\":\"inspect disk usage\"}]}}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\",\"call_id\":\"c1\",\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"df.txt\\\"}\"}}\n",
            "{\"type\":\"token_usage_record\",\"payload\":{\"response_id\":\"r1\",\"turn_id\":\"t1\",\"usage\":{\"input_tokens\":12000,\"cached_input_tokens\":10000,\"output_tokens\":80}}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"call_id\":\"c1\",\"output\":\"filesystem usage output line one two three four five\"}}\n",
            "{\"type\":\"token_usage_record\",\"payload\":{\"response_id\":\"r2\",\"turn_id\":\"t1\",\"usage\":{\"input_tokens\":15400,\"cached_input_tokens\":11900,\"output_tokens\":120}}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"t1\"}}\n"
        ),
    )
    .unwrap();
    let session = session_metadata(&path, Provider::Codex, true).unwrap();
    let doc = inspector::open(session, None, None, None).unwrap();
    let page = doc.page(None, "all", "", 0);
    assert_eq!(page.spend.first_input, Some(12000));
    assert_eq!(page.spend.peak_input, Some(15400));
    assert!(page.estimated_text_tokens.unwrap_or(0) > 0);
    assert_eq!(page.turn_summaries[0].steps.len(), 2);
    assert_eq!(page.turn_summaries[0].steps[0].request.window_delta, None);
    assert_eq!(
        page.turn_summaries[0].steps[1].request.carried_input,
        Some(12000)
    );
    assert_eq!(
        page.turn_summaries[0].steps[1].request.window_delta,
        Some(3400)
    );
    assert!(!page.top_spikes.is_empty());
    assert!(!page.top_items.is_empty());
}

#[test]
fn older_chat_turn_usage_preserves_reported_totals_and_provenance() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old-chat.jsonl");
    fs::write(&path, concat!(
        "{\"kind\":0,\"v\":{\"sessionId\":\"chat\",\"creationDate\":1000,\"requests\":[]}}\n",
        "{\"kind\":2,\"k\":[\"requests\"],\"v\":[{\"requestId\":\"r\",\"message\":{\"text\":\"First prompt\"},\"response\":[]}]}\n",
        "{\"kind\":1,\"k\":[\"requests\",0,\"promptTokens\"],\"v\":100}\n",
        "{\"kind\":1,\"k\":[\"requests\",0,\"promptTokens\"],\"v\":140}\n",
        "{\"kind\":1,\"k\":[\"requests\",0,\"promptTokenDetails\"],\"v\":[{\"label\":\"Instructions\",\"category\":\"System\",\"percentageOfPrompt\":20}]}\n",
        "{\"kind\":1,\"k\":[\"requests\",0,\"completionTokens\"],\"v\":12}\n"
    )).unwrap();
    let session = session_metadata(&path, Provider::VscodeChat, true).unwrap();
    assert_eq!(session.title, "First prompt");
    let doc = inspector::open(session, None, None, None).unwrap();
    let page = doc.page(None, "all", "", 0);
    assert_eq!(page.spend.input, Some(140));
    assert_eq!(page.spend.output, Some(12));
    assert_eq!(page.spend.peak_input, None);
    assert_eq!(page.requests[0].scope, "Saved chat turn token totals");
    assert!(
        page.cards
            .iter()
            .any(|card| card.kind == "context_category" && card.source.line == Some(5))
    );
}

#[test]
fn cli_hook_and_skill_counts_use_distinct_invocations() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.jsonl");
    fs::write(&path, concat!(
        "{\"type\":\"session.start\",\"id\":\"s\",\"data\":{\"sessionId\":\"cli\"}}\n",
        "{\"type\":\"user.message\",\"id\":\"u\",\"data\":{\"content\":\"inspect\"}}\n",
        "{\"type\":\"hook.start\",\"id\":\"h1\",\"data\":{\"hookInvocationId\":\"hook1\",\"hookType\":\"preToolUse\"}}\n",
        "{\"type\":\"hook.end\",\"id\":\"h2\",\"data\":{\"hookInvocationId\":\"hook1\",\"hookType\":\"preToolUse\",\"success\":true}}\n",
        "{\"type\":\"skill.invoked\",\"id\":\"s1\",\"data\":{\"name\":\"example\",\"path\":\"/example/SKILL.md\"}}\n",
        "{\"type\":\"skill.invoked\",\"id\":\"s2\",\"data\":{\"name\":\"example\",\"path\":\"/example/SKILL.md\"}}\n"
    )).unwrap();
    let session = session_metadata(&path, Provider::CopilotCli, true).unwrap();
    let doc = inspector::open(session, None, None, None).unwrap();
    let page = doc.page(None, "all", "", 0);
    let hook = page
        .invocation_chips
        .iter()
        .find(|chip| chip.kind == "hook")
        .unwrap();
    assert_eq!(hook.invocations, 1);
    assert_eq!(hook.references[0].status.as_deref(), Some("Completed"));
    let skill = page
        .invocation_chips
        .iter()
        .find(|chip| chip.kind == "skill")
        .unwrap();
    assert_eq!(skill.invocations, 2);
    assert_eq!(skill.references.len(), 2);
}

#[test]
fn legacy_codex_usage_with_distinct_cumulative_totals_is_reported() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.jsonl");
    fs::write(&path,concat!(
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"legacy\"}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\",\"turn_id\":\"t\"}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"input_tokens\":100,\"output_tokens\":5},\"total_token_usage\":{\"input_tokens\":100,\"output_tokens\":5}}}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"input_tokens\":100,\"output_tokens\":5},\"total_token_usage\":{\"input_tokens\":100,\"output_tokens\":5}}}}\n",
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"input_tokens\":150,\"output_tokens\":6},\"total_token_usage\":{\"input_tokens\":250,\"output_tokens\":11}}}}\n"
    )).unwrap();
    let doc = inspector::open(
        session_metadata(&path, Provider::Codex, true).unwrap(),
        None,
        None,
        None,
    )
    .unwrap();
    let page = doc.page(None, "all", "", 0);
    assert_eq!(page.spend.input, Some(250));
    assert_eq!(page.spend.requests, 2);
}

#[test]
fn codex_world_state_projects_catalogs_without_duplicate_message_descriptors() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.jsonl");
    let catalog = "### Skill roots\n- `r0` = `/test/skills`\n### Available skills\n- example: synthetic description (file: r0/example/SKILL.md)";
    let records = [
        serde_json::json!({"type":"session_meta","payload":{"id":"world"}}),
        serde_json::json!({"type":"world_state","payload":{"full":true,"state":{"host_skills":{"includeInstructions":true,"body":catalog},"tools":{"mcp__example":"SYNTHETIC-PROTECTED-SCHEMA"},"top_level_tools":{"tools":{"functions.exec":"SYNTHETIC-PROTECTED-SCHEMA"}}}}}),
        serde_json::json!({"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":format!("<skills_instructions>{catalog}</skills_instructions>\nSYNTHETIC-PROTECTED-SYSTEM")}]}}),
        serde_json::json!({"type":"event_msg","payload":{"type":"task_started","turn_id":"t"}}),
        serde_json::json!({"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","call_id":"c","input":"await tools.mcp__example__search({})"}}),
        serde_json::json!({"type":"event_msg","payload":{"type":"item_completed","item":{"type":"McpToolCall","id":"m","server":"example","tool":"search","status":"completed"}}}),
    ];
    fs::write(
        &path,
        records
            .iter()
            .map(|r| r.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
    let doc = inspector::open(
        session_metadata(&path, Provider::Codex, true).unwrap(),
        None,
        None,
        None,
    )
    .unwrap();
    let page = doc.page(None, "all", "", 0);
    let skill = page
        .invocation_chips
        .iter()
        .find(|chip| chip.kind == "skill" && chip.label == "example")
        .unwrap();
    assert_eq!(skill.references.len(), 1);
    assert_eq!(skill.references[0].source.line, Some(2));
    assert_eq!(page.capabilities.discovered_skills, 1);
    assert!(page.capabilities.discovered_tools >= 2);
    let mcp = page
        .invocation_chips
        .iter()
        .find(|chip| chip.kind == "mcp_call" && chip.label == "mcp__example__search")
        .unwrap();
    assert_eq!(mcp.invocations, 1);
    assert_eq!(mcp.references.len(), 2);
    assert!(
        !serde_json::to_string(&page)
            .unwrap()
            .contains("SYNTHETIC-PROTECTED")
    );
}

#[test]
fn vscode_saved_variables_recover_instruction_attachments_and_skill_descriptors() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chat.jsonl");
    let records = [
        serde_json::json!({"kind":0,"v":{"sessionId":"chat","requests":[]}}),
        serde_json::json!({"kind":2,"k":["requests"],"v":[{"requestId":"r","message":{"text":"hello"},"response":[],"variableData":{"variables":[{"kind":"promptFile","name":"CLAUDE.md","value":{"scheme":"file","path":"/project/CLAUDE.md"}},{"kind":"promptText","name":"prompt:instructionsList","value":"SYNTHETIC-PROTECTED-PROMPT <skills><skill><name>example</name><description>Example descriptor</description><file>/project/skills/example/SKILL.md</file></skill></skills>"}]}}]}),
        serde_json::json!({"kind":1,"k":["requests",0,"contentReferences"],"v":[{"kind":"reference","reference":{"scheme":"file","path":"/project/CLAUDE.md"}}]}),
    ];
    fs::write(
        &path,
        records
            .iter()
            .map(|r| r.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
    let doc = inspector::open(
        session_metadata(&path, Provider::VscodeChat, true).unwrap(),
        None,
        None,
        None,
    )
    .unwrap();
    let page = doc.page(None, "all", "", 0);
    let instruction = page
        .invocation_chips
        .iter()
        .find(|chip| chip.kind == "instruction" && chip.label == "CLAUDE.md")
        .unwrap();
    assert_eq!(instruction.attachments, 1);
    assert_eq!(instruction.references.len(), 2);
    assert_eq!(instruction.references[0].source.line, Some(2));
    let skill = page
        .invocation_chips
        .iter()
        .find(|chip| chip.kind == "skill" && chip.label == "example")
        .unwrap();
    assert_eq!(skill.invocations, 0);
    assert_eq!(skill.references[0].state, "discovered");
    assert!(
        !serde_json::to_string(&page)
            .unwrap()
            .contains("SYNTHETIC-PROTECTED-PROMPT")
    );
}

#[test]
fn antigravity_associated_artifact_metadata_has_no_invented_usage() {
    use context_unfold::{
        catalog::{Provider, session_metadata},
        inspector,
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("antigravity");
    fs::create_dir_all(root.join("conversations")).unwrap();
    fs::create_dir_all(root.join("brain/session/subfolder")).unwrap();
    fs::create_dir_all(root.join("brain/unrelated")).unwrap();
    let path = root.join("conversations/session.pb");
    fs::write(&path, [0xa3, 0xb6, 0xff, 0x00]).unwrap();
    fs::write(root.join("brain/session/plan.metadata.json"),r#"{"artifactType":"plan","summary":"Synthetic plan summary","updatedAt":"2027-01-01T00:00:00Z"}"#).unwrap();
    fs::write(
        root.join("brain/session/subfolder/plan.md"),
        "Synthetic artifact body",
    )
    .unwrap();
    fs::write(root.join("brain/unrelated/unrelated.md"), "Unrelated").unwrap();
    let doc = inspector::open(
        session_metadata(&path, Provider::Antigravity, true).unwrap(),
        None,
        None,
        None,
    )
    .unwrap();
    let page = doc.page(None, "all", "", 0);
    assert_eq!(
        page.cards
            .iter()
            .filter(|card| card.kind == "artifact")
            .count(),
        2
    );
    assert_eq!(page.spend.requests, 0);
    assert_eq!(page.spend.input, None);
    assert!(
        !serde_json::to_string(&page)
            .unwrap()
            .contains("Synthetic artifact body")
    );
    assert!(
        page.cards
            .iter()
            .any(|card| card.preview.as_deref() == Some("Synthetic plan summary"))
    );
}
