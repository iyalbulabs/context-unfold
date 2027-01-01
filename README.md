# Context Unfold

**See what your agent sees, turn by turn.**

Context Unfold is a free, MIT-licensed, local-first context debugger by Iyalbu Labs. Inspect current configuration and existing session evidence, follow relationships back to their sources, and count accessible text with an offline tokenizer.

Target UX: **native VS Code session sidebar → Context Unfold editor → chronological context cards**. A compact stats header summarizes instructions, skills, tool calls, agents and turns with known text token subtotals. Subagent flows expand inline at their spawn event. Every observed relationship has source evidence; historical capture and request inclusion may be incomplete.

## Status

Specification v0.3 · VS Code-first design target; the existing runnable v0.2 prototype remains available while the new layout and adapters are implemented. [Read the specification](docs/SPEC.md). The Codex rollout adapter supports the event types listed below. Full request envelopes and provider-side context are generally unavailable in rollout files.

## Try the synthetic demo

Install Rust 1.85 or newer and clone this repository.

```sh
cargo run --locked -- serve tests/fixtures/workspace tests/fixtures/demo-session.jsonl
```

Open the printed loopback URL in your browser. Select the startup baseline or the synthetic session, then click individual turns, usage events, nodes and relationships. The demo is entirely synthetic and makes no agent calls.

## Inspect your own workspace

```sh
cargo run --locked -- serve /path/to/workspace --codex-home ~/.codex --session-dir ~/.codex/sessions
```

You can also pass specific authorized JSONL files instead of a session directory, provide additional `--workspace <dir>` arguments, or choose an explicit `--encoding o200k_base` or `--encoding cl100k_base` for offline text counting. Codex home discovery is opt-in. Session directories are enumerated for filenames and records are parsed only when a session is selected.

For machine-readable JSON:

```sh
cargo run --locked -- baseline /path/to/workspace --codex-home ~/.codex
cargo run --locked -- session /path/to/session.jsonl
```

Stop the server with Ctrl+C. The server binds to an ephemeral port on `127.0.0.1` and serves bundled assets. It has no cloud account, inference service, CDN or persistence layer.

## VS Code extension

The current prototype opens the debugger in an editor tab. The v0.3 target adds a native Context Unfold Activity Bar session tree that can be moved to the Secondary Sidebar. Build and install a local VSIX for your platform:

```sh
cargo build --release --locked
node vscode-extension/package.mjs
code --install-extension target/context-unfold-linux-x64.vsix
```

Use the Command Palette and select **Context Unfold: Open Demo**, **Open Workspace**, or **Open Session**. The demo uses bundled synthetic records. The example VSIX filename is for Linux x64; the packager prints the filename for the current platform.

## Evidence and coverage

| Surface | Supported |
| --- | --- |
| Baseline | Selected working directory's Git-root instruction chain, optional Codex home instructions, configured fallback names, conventional skill directories, MCP server declarations, explicit memory configuration |
| Skills | Local descriptor frontmatter measurement and preview, with unknown loaded/included state |
| File references | Relative Markdown links in instruction files, with source line evidence; referenced file content is not automatically opened |
| Codex rollout | Session metadata, turn boundaries, user/assistant message metadata, function/custom tool calls and outputs, call-ID relationships, turn model and reported usage events |
| Token estimates | Embedded `cl100k_base` and `o200k_base` BPE via pinned tiktoken-rs, Unicode character count, UTF-8 bytes, and cached-input subset from reported usage |
| Comparison | Previous-turn observed actions and current-only observations; absence from partial records leaves inclusion unknown |
| Inspector | Source file/line, scope, state, timestamp, model, measurements and explicit source previews |

Configuration items are possible inputs, and full-file counts may exceed what an agent actually loads. A reported usage event provides total input and optional cached input; the rollout does not necessarily establish its request item set. No tokens are attributed to a request without inclusion evidence. Unknown models and opaque text have unavailable token counts. Tool and message bodies are fetched only through explicit preview, and sensitive-pattern matches are redacted. When redaction affects a tool/message body, original-text counts remain unavailable. Redaction is conservative and heuristic; review any evidence before sharing it.

The adapter uses a bounded JSONL reader and ignores provider/developer messages and hidden reasoning. Unknown or malformed records do not become invented context. It never starts an agent, calls a model, executes MCP commands or mutates the source files. It handles only explicitly selected files and directories. Child-session files are selected individually.

Reference surfaces: [Codex instructions](https://developers.openai.com/codex/guides/agents-md), [skills](https://developers.openai.com/codex/skills), [configuration](https://developers.openai.com/codex/config-reference), [Codex protocol source](https://github.com/openai/codex/blob/main/codex-rs/protocol/src/protocol.rs), [tiktoken model mapping](https://github.com/openai/tiktoken/blob/main/tiktoken/model.py).

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
node --check web/app.js
node tests/browser-smoke.mjs # requires Node 22+ and Chrome
```

The tests include synthetic JSONL, Unicode and code token accounting, incomplete/unsupported records, source links, redaction, changed source files, scoped configuration and API access controls. Actual-session compatibility must be validated against consented records before broad support claims. Claude Code remains a subsequent adapter.

## Contributing

Fork, open a focused pull request and use sanitized fixtures. Main is protected; the administrator may bypass PR requirements during initial development. MIT licensed, no CLA. See [CONTRIBUTING.md](CONTRIBUTING.md) and [LICENSE](LICENSE).
