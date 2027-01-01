# Context Unfold for VS Code

Inspect your local agent context evidence in a VS Code editor tab.

## Commands

Open the Command Palette and choose:

- **Context Unfold: Open Demo** — a bundled synthetic workspace and session.
- **Context Unfold: Open Workspace** — inspect configured instructions and skills in the current workspace.
- **Context Unfold: Open Session** — choose existing authorized Codex JSONL session files.

Optionally set `contextUnfold.codexHome` to an explicitly authorized local Codex configuration directory.

The extension packages the Rust debugger and bundled interface. The backend listens only on loopback while its editor tab is open. No agent runs, model requests, or remote services are used. Request inclusion remains unknown where the trace cannot establish it.

See the [project repository](https://github.com/iyalbulabs/context-unfold) for the specification and coverage details.
