# Context Unfold 0.6

Understand where your coding agent spends tokens—with an interactive **Token Flame Chart**, context window stack breakdown, and step-by-step back-and-forth request flow inside VS Code.

Select **Context Unfold** in the Activity Bar. Known local session stores are discovered automatically across workspaces and grouped by **Agent harness**, sorted newest-created first, with explicit `User`, `Subagent`, `Guardian review`, and `Saved chat` origin labels (plus a one-click filter to hide background subagent/review threads). Use **Refresh Sessions**, **Add Session File**, or **Add Session Directory** for additional evidence.

Open any session to inspect:
- **Where Tokens Are Spent (default view):**
  - **Hero Token Ledger & Carry-Over Strip:** Total processed tokens, cached prefix carried back and forth across calls, fresh input added, output generated, Request #1 baseline overhead, and peak single-request window capacity.
  - **Interactive Token Flame Chart:** Switch between **Session Token Spend** (`Session / Subagents → Turns → Requests → Cached vs Fresh vs Output`) and **Context Window Stack** (`Request #1 Startup Baseline vs Skills vs Tool Results vs Tool Calls`), with hover readouts and click-to-zoom.
  - **Biggest Context Window Jumps (+Δ) & Heaviest Items:** Pinpoint the exact requests and tool outputs that expanded your context window, plus separate child-subagent token ledgers.
  - **Back-and-Forth Request Flow:** Inspect every request step inside a turn—what was carried over, which items entered before the call (click to preview source text inline), and the resulting window growth.
- **Raw Evidence & Skills:** Full chronological card log with inline expandable subagent branches, session skill catalog (`<skills_instructions>`), installed global/plugin skills, and skills/tools filter rail.

Codex rollout, Copilot CLI event, VS Code Chat history, Copilot OTLP export, Claude Code transcript and Gemini CLI saved session formats have focused adapters. Antigravity conversation files and other opaque harness stores are shown with metadata-only or unavailable coverage.

The extension reads local records through a bundled Rust subprocess. It does not start agents, inspect credentials, or require a remote service. Unknown request context remains labeled explicitly.

See the [project repository](https://github.com/iyalbulabs/context-unfold) for build instructions and coverage.
