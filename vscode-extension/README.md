# Context Unfold 0.7

Understand where your coding agent spends tokens with a local, interactive context debugger inside VS Code.

- **Sessions:** harness groups with newest top-level sessions first. Linked child agents appear within their parent session.
- **Token spend:** reported input, cached input, uncached input, and output, with a token-scale flame chart, hover inspection and click-to-zoom. Observable context text and saved prompt composition have separate views.
- **Agent invocation tree:** expand a child session to inspect its own token spend, capabilities, turns, and descendants.
- **Capability chips:** skill invocations and reads, instruction updates, hooks, agents, and MCP calls, with references to the recorded evidence. Current configuration and catalog entries are labeled separately.
- **Evidence:** chronological records, source references, and turn/request flow. Coverage depends on the harness and record format.

Codex rollout, Copilot CLI event, VS Code Chat history, Copilot OTLP export, Claude Code transcript and Gemini CLI saved session formats have focused adapters. Codex world-state catalogs and VS Code saved prompt variables expose historical skill descriptors, instruction attachments, and MCP namespace references. Antigravity conversation binaries remain undecoded; matching artifact references are available as metadata. Other opaque stores have unavailable coverage.

The extension reads local records through a bundled Rust subprocess. It does not start agents, inspect credentials, or require a remote service. Unknown request context remains labeled explicitly.

See the [project repository](https://github.com/iyalbulabs/context-unfold) for build instructions and coverage.
