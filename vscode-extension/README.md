# Context Unfold 0.5

Inspect agent token spend, turn flow, and context window evidence in a native VS Code session sidebar and reusable editor tab.

Select **Context Unfold** in the Activity Bar. Known local session stores are discovered automatically across workspaces and grouped by **Agent harness**, sorted newest-created first, with explicit `User`, `Subagent`, `Guardian review`, and `Saved chat` origin labels (plus a one-click filter to hide background subagent/review threads). Use **Refresh Sessions**, **Add Session File**, or **Add Session Directory** for additional evidence.

Open any session to inspect:
- **Turn overview:** where tokens were processed across model responses (input, fresh, cached prefix, output, peak single-request window capacity) and step-by-step turn flow (`1. User prompt → 2. Agent loop & token spend → 3. Assistant response`).
- **Context window:** what makes up the context window per session, turn, or request—contrasting provider-reported request totals against observable local text volumes, available local skills, configured/plugin MCP servers, and observed executions.
- **Event timeline:** chronological cards with inline expandable subagent branches, wrapper tool references, related-event links, and an offline BPE tokenizer selector.

Codex rollout, Copilot CLI event, VS Code Chat history, Copilot OTLP export, Claude Code transcript and Gemini CLI saved session formats have focused adapters. Antigravity conversation files and other opaque harness stores are shown with metadata-only or unavailable coverage.

The extension reads local records through a bundled Rust subprocess. It does not start agents, inspect credentials, or require a remote service. Unknown request context remains labeled explicitly.

See the [project repository](https://github.com/iyalbulabs/context-unfold) for build instructions and coverage.
