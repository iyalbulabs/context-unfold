# Context Unfold 0.3

Inspect your agent's context in the native VS Code session sidebar and a reusable chronological editor tab.

Select **Context Unfold** in the Activity Bar. Use **Add Session File** to inspect authorized Codex JSONL or Copilot OTLP exports, or use **Open Synthetic Demo** from the Command Palette to explore the bundled examples. Use **Open Workspace Baseline** for current configuration evidence.

The extension reads local records through a bundled Rust subprocess. It does not start coding agents or require an inference API, account or cloud service. Full request context and some provider-specific fields may be unavailable; unknown values are labeled explicitly.

See the [project repository](https://github.com/iyalbulabs/context-unfold) for the v0.3 specification, supported record types, and development workflow.
