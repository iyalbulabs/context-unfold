# Context Unfold 0.4

Inspect agent context in the native VS Code session sidebar and a reusable chronological editor tab.

Select **Context Unfold** in the Activity Bar. Known local session stores are discovered automatically across workspaces. The **All sessions** group is sorted newest-created first, and **Agent harnesses** shows detected providers and their session counts. Use **Refresh Sessions**, **Add Session File**, or **Add Session Directory** for additional evidence.

Codex rollout, Copilot CLI event, VS Code Chat history, Copilot OTLP export, Claude Code transcript and Gemini CLI saved session formats have focused adapters. Antigravity conversation files and other opaque harness stores are shown with metadata-only or unavailable coverage.

The extension reads local records through a bundled Rust subprocess. It does not start agents, inspect credentials, or require a remote service. Unknown request context remains labeled explicitly.

See the [project repository](https://github.com/iyalbulabs/context-unfold) for build instructions and coverage.
