# Context Unfold

**See what your agent sees, turn by turn.**

Context Unfold is a focused, local-first context debugger by Iyalbu Labs. Inspect what is configured before the first prompt, what is observed in an existing session, how context items relate, and the offline token estimate for accessible text.

One window: **turn timeline → interactive evidence graph → item inspector**. Every observed connection has evidence; plausible reasons and unknowns are labeled honestly. No additional model calls, prompt injection, agent orchestration, optimization or cloud services.

## Status

Specification v0.2 · initial implementation. [Read the focused MVP specification](docs/SPEC.md).

The first milestone is a Rust evidence core and a local JSON CLI. It discovers the selected workspace root's instruction file, measures Unicode characters and UTF-8 bytes, and parses supported Codex JSONL tool events into partial turns and trace-backed relationships. Session payload bodies are omitted from the output. No private session files are used in tests.

## Development

Install Rust 1.85 or newer, then run:

```sh
cargo test --locked
cargo run --locked -- baseline /path/to/workspace
cargo run --locked -- session tests/fixtures/codex-synthetic.jsonl
```

Only select session files you are authorized to inspect. The included fixture is synthetic. The CLI emits source paths and line numbers as local evidence; review them before sharing output.

Current limits include root-only instruction discovery, a fixture-tested subset of Codex events, partial turn coverage, and unavailable token counts. Model request reconstruction, skill/tool configuration discovery, compatible tokenizers, and the bundled web UI are future milestones. Actual adapter coverage still requires validation against consented local records.

## Contributing

Fork, open a focused pull request and use sanitized fixtures. Main is protected; the administrator may bypass PR requirements during initial development. MIT licensed, no CLA. See [CONTRIBUTING.md](CONTRIBUTING.md) and [LICENSE](LICENSE).
