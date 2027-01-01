# Context Unfold

**Understand your agent’s context, step by step, inside VS Code.**

Context Unfold is a free, MIT-licensed, local-first context session inspector by Iyalbu Labs. It reads explicitly approved local session evidence and current workspace configuration without starting coding agents or making model requests.

The v0.3 flow is **native VS Code session sidebar → reusable editor → chronological evidence cards**. The editor shows scoped counts and known text token subtotals, with inline child-agent branches and a compact skills/tool rail. See the [v0.3 specification](docs/SPEC.md).

## Install locally

Requires Rust 1.85+, Node 22+, and desktop VS Code 1.96+.

```sh
cargo build --release --locked
cd vscode-extension
npm ci
npm run build
npm run package
cd ..
code --install-extension target/context-unfold-linux-x64-v0.3.vsix --force
```

The Linux x64 filename is an example; the packaging command prints the platform-specific VSIX location.

In VS Code, select the **Context Unfold** Activity Bar icon. You can move its view to the Secondary Sidebar using VS Code's standard layout controls.

- **Refresh Sessions** updates the scoped catalog.
- **Add Session File** imports explicitly chosen Codex JSONL or Copilot Agent Debug Log OTLP JSON exports.
- **Approve Session Directory** lists supported records under an explicitly chosen root. Codex discovery looks for rollout filenames and filters by the active workspace; Copilot exports without workspace metadata are labeled unverified.
- **Open Workspace Baseline** shows the current applicable instructions and configured skills/tools before a session exists.
- **Open Synthetic Demo** adds bundled synthetic Codex parent/child and Copilot export examples.

Optionally set `contextUnfold.codexHome` to an explicitly approved configuration directory. Sources are stored in workspace-local extension state and can be cleared with **Clear Approved Sources**. No agent needs to be running.

## Evidence coverage

| Surface | Implemented |
| --- | --- |
| Discovery | Approved files/directories, provider/workspace native tree, file modification times, explicit Codex thread/parent metadata. Copilot export filenames are cataloged without reading bodies until selection. |
| Startup | Current workspace instruction chain, skill frontmatter, MCP declarations, configured memory, relative Markdown references; historical inclusion remains unknown. |
| Codex rollout | Explicit turn boundaries, messages, function/custom tool calls and results, compaction markers, model, usage observations, call-ID links and explicit spawn-result/child-thread linkage. |
| Copilot OTLP | Supported `gen_ai.operation.name` trace spans for chat requests, tool invocations and agent invocations, scalar usage/model/tool fields, span parentage for subagents. Debug log variants without these fields remain unsupported. |
| Text accounting | Embedded tiktoken-rs BPE for known cl100k/o200k model mappings, exact character/byte counts, safe short excerpts, explicit previews, distinct scoped totals. Redacted and opaque bodies remain unknown. |
| Editor | Native session tree, sticky scope metrics, chronological cards, inline child branches, source references, related-event links, incremental 60-card pages and skills/tools filter rail. |

The adapter never fabricates request context from chronological proximity. Provider-reported usage is shown separately from isolated known text counts. Copilot user-turn boundaries and Codex full request envelopes can be unavailable. Child text is scoped separately; missing child traces are marked unavailable. Real-session compatibility requires consented-record validation before broad compatibility claims. The bundled demo and test records are synthetic.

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
