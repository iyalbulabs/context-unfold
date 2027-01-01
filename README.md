# Context Unfold

**Understand your agent’s context, step by step, inside VS Code.**

Context Unfold is a free, MIT-licensed, local-first context session inspector by Iyalbu Labs. It automatically discovers session metadata in known local agent stores and reads selected session evidence and current workspace configuration without starting coding agents or making model requests.

The VS Code-first flow is **native harness session sidebar → token profiler → chronological evidence cards**. The editor shows reported token spend with a cumulative token-scale flame chart, an expandable agent invocation tree, and capability chips with invocation counts and evidence references. See the [specification](docs/SPEC.md).

## Install locally

Requires Rust 1.85+, Node 22+, and desktop VS Code 1.96+.

```sh
cargo build --release --locked
cd vscode-extension
npm ci
npm run build
npm run package
cd ..
code --install-extension target/context-unfold-linux-x64-v0.7.1.vsix --force
```

The Linux x64 filename is an example; the packaging command prints the platform-specific VSIX location.

In VS Code, select the **Context Unfold** Activity Bar icon. Each detected **Agent harness** appears as a top-level group with its sessions ordered by recorded creation time descending and labeled by origin. Linked subagents and guardian review traces appear inside their parent session. The filter button controls standalone background records. You can move this view using VS Code's standard Secondary Sidebar controls.

- **Refresh Sessions** rescans known roots and imported files.
- **Add Session File** imports additional local evidence.
- **Add Session Directory** adds a nonstandard session store.
- **Open Workspace Baseline** shows current workspace configuration.
- **Open Synthetic Demo** adds bundled synthetic parent/child and Copilot OTLP examples.

Automatic discovery is on by default. Set `contextUnfold.autoDiscover` to false to use only additional sources. Set `contextUnfold.codexHome` to an optional explicitly authorized configuration directory. Discovery enumerates only known harness roots and session file patterns, without whole-drive scanning, credential inspection, or loading conversation bodies. Additional sources are stored locally and can be cleared via **Clear Additional Sources**.

## Evidence coverage

| Surface | Implemented |
| --- | --- |
| Discovery | Standard Codex, archived Codex, Copilot CLI, VS Code, Claude Code, Gemini CLI and Antigravity stores; creation-time sorting across workspaces; metadata-only detection of additional known harnesses. |
| Startup | Current workspace instruction chain, skill frontmatter, MCP declarations, configured memory, relative Markdown references; historical inclusion remains unknown. |
| Codex rollout | Explicit turn boundaries, messages, function/custom tool calls and results, compaction markers, model, usage observations, call-ID links and explicit spawn-result/child-thread linkage. |
| Copilot CLI | Persisted session events, assistant turns, user/assistant messages, tool baseline and tool call/result links, reported usage, instruction metadata, explicit skill and subagent events. |
| VS Code Chat | Recorded chat snapshots and supported append/set patches, user/assistant visible text, serialized tool invocations and file references. This is saved chat history; request envelopes and tool result bodies are unavailable. |
| Claude Code / Gemini CLI | Supported JSONL transcript and saved session types; explicit text/tool/usage records; hidden reasoning omitted. Tested with synthetic fixtures. |
| Antigravity and other opaque stores | Session metadata where known files can be enumerated; proprietary and credential-bearing databases are detected without decoding them. |
| Copilot OTLP | Supported `gen_ai.operation.name` trace spans for chat requests, tool invocations and agent invocations, scalar usage/model/tool fields, span parentage for subagents. Debug log variants without these fields remain unsupported. |
| Text accounting | Embedded tiktoken-rs BPE for known cl100k/o200k model mappings, exact character/byte counts, safe short excerpts, explicit previews, distinct scoped totals. Redacted and opaque bodies remain unknown. |
| Editor | Harness-grouped session tree with origin labels and background filter; spend-first **Where Tokens Are Spent** workspace with interactive **Token Flame Chart** (Session Token Spend & Context Window Stack lenses, click-to-zoom, optional subagent root bars), **Biggest Context Window Jumps (+Δ)**, ranked component & heaviest-item breakdown, step-by-step **Back-and-Forth Request Flow** (carried-over prefix vs newly added items), and full **Raw Evidence & Skills** inspector. |

The adapter never fabricates request context from chronological proximity. Provider-reported usage is shown separately from isolated known text counts. Copilot user-turn boundaries and Codex full request envelopes can be unavailable. Child text is scoped separately; missing child traces are marked unavailable. The local discovery and read adapters were checked against consented Codex, Copilot CLI and VS Code Chat records; counts and coverage only were inspected for validation. Claude Code and Gemini CLI adapters are fixture-tested. The bundled demo and regression fixtures are synthetic.

Text previews omit common sensitive patterns conservatively. Provider/developer messages and private reasoning are excluded. A bounded local Rust subprocess uses private JSON-lines stdio, with no HTTP listener, cloud service, or persistence layer. Approved session files are read-only; selected files above 128 MiB are rejected visibly.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
cd vscode-extension
npm ci
npm run build
npm test
```

The tests exercise reproducible source mapping, Unicode and code counts, invalid/truncated input, explicit child linkage, OTLP spans, scoped counters, private worker requests and incremental paging of a generated 5,000-action session. On the development machine, the release worker returned the first 60-card page of that synthetic fixture in approximately 0.7 seconds; the Node integration harness and worker peaked at approximately 75 MiB RSS. These are local synthetic measurements, not general production performance claims.

Reference surfaces: [VS Code Tree View](https://code.visualstudio.com/api/extension-guides/tree-view), [VS Code Webviews](https://code.visualstudio.com/api/extension-guides/webview), [Copilot Agent Debug Logs](https://github.com/microsoft/vscode-docs/blob/main/docs/agents/agent-troubleshooting/chat-debug-view.md), [Copilot telemetry spans](https://github.com/microsoft/vscode/blob/main/extensions/copilot/docs/monitoring/agent_monitoring.md), [Codex protocol](https://github.com/openai/codex/blob/main/codex-rs/protocol/src/protocol.rs), [tiktoken](https://github.com/openai/tiktoken).

## Contributing

Fork, open a focused pull request and use sanitized fixtures. See [CONTRIBUTING.md](CONTRIBUTING.md) and [LICENSE](LICENSE).
