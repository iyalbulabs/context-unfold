# Context Unfold | Product & Architecture Specification

**Product and MVP specification · v0.2 · 1 January 2027 · Design only**

Context Unfold is a free, MIT-licensed, local-first context debugger by Iyalbu Labs. **See what your agent sees, turn by turn.** The application has one job: make the available evidence about an agent’s context understandable. This is not a cost dashboard, an agent manager, or a context optimization product.

## 1. The five questions

1. What is configured or loaded before I type my first prompt?
2. What context items are visible in each subsequent request or turn?
3. How are instructions, skills, memory, files, tools and results connected?
4. Why did an item appear, if the evidence identifies a loading trigger or a plausible relationship?
5. How many tokens would each accessible instruction or context item occupy?

No coding-agent call, remote model request, prompt injection or proxy is required. The app reads existing authorized local configuration and session evidence; it cannot see content the provider does not expose.

## 2. One window, one workflow

A desktop-friendly local web interface opens with a workspace and an existing session selector. The primary view has three synchronized areas:

- **Left — Startup / timeline:** select the expected pre-prompt baseline, the first observed model request, or a subsequent request. Group multiple requests under a user turn. Mark incomplete capture visibly. Selecting another turn updates the graph and item inspector.
- **Center — Context graph:** a clean, interactive, layered graph showing request, instruction, skill, memory, file, tool definition, tool call and tool result nodes. Expand groups on demand, zoom/pan, search by source, and filter to the selected turn or an item’s connections. Show an optional previous-request comparison (added, changed, confirmed removed, or unknown). Avoid a dense hairball.
- **Right — Evidence inspector:** selected item's type, source file/event, scope, load state, timestamp, character count, bytes, token estimate, tokenizer/model, and reason/evidence. Show original authorized text only on explicit selection, with sensitive content omitted or redacted.

A compact summary above the graph shows the currently selected request's reported input tokens (if available), locally estimated known items, unknown items/coverage, and baseline-versus-request selection. This is context composition, not cumulative billing.

### Example visual structure (illustrative, not captured telemetry)

```mermaid
flowchart LR
  W[Workspace] -->|configured| I[AGENTS.md]
  W -->|configured| S[Skill descriptor]
  I -->|references| F[Project file]
  S -.->|possible trigger| T[Tool invocation]
  T -->|returned| R[Tool result]
  I -->|included when evidenced| Q[Selected request]
  R -->|included when evidenced| Q
```

Clicking an edge opens the specific event/file evidence and the relationship label. Solid connections represent observed relationships; dashed connections are scoped configuration or explicitly identified hypotheses, not facts.

## 3. What the debugger can actually establish

| Status | Meaning |
|---|---|
| Configured | Found in authorized configuration and potentially applicable; not necessarily sent to the model. |
| Discovered | A file, skill descriptor or tool definition became visible to the agent; its full content is not necessarily loaded. |
| Observed action | An invocation, read or tool result exists in the session trace. |
| Included | Documented request evidence establishes inclusion in that specific model request. |
| Unknown | Data is absent, opaque or insufficient to support a conclusion. |

Startup combines a **current expected baseline** (local config, applicable scoped instructions, declared skills/tools) with a **historical observed first request** when available. They are not interchangeable. The timeline distinguishes user turns, multiple model requests, tool calls and results; child-agent events are scoped to their own sessions rather than silently merged.

Reason display is deliberately factual. An explicit inclusion or invocation trigger is labeled **Observed** and cites an event. A direct file reference can be labeled **Reference**. A deterministic inference from scope or preceding events is labeled **Possible reason**, with its evidence and uncertainty. Without a supporting relationship, display **Unknown**. Never infer a model’s hidden chain of thought or claim that chronological proximity proves causation. Never reconstruct protected provider instructions.

## 4. Per-item token accounting

For accessible text, count Unicode characters and UTF-8 bytes, then tokenize the exact text with a locally available, versioned tokenizer appropriate for the identified model/encoding. A token may be a character, punctuation, part of a word or several characters; there is no universal characters-per-token conversion. Use [tiktoken’s documented BPE encoding](https://github.com/openai/tiktoken) or another explicitly model-compatible offline tokenizer implementation as appropriate. No inference API may be called to count tokens.

| Metric | Display rule |
|---|---|
| Text tokens | Local count for that exact text and named tokenizer. Label estimated attribution to the actual request. |
| Full request input | Provider-reported total, when the authorized trace supplies it. |
| Item contribution | Count attributed only if inclusion in that request is evidenced; distinguish full file from excerpt. |
| Unknown | Missing content or unknown tokenizer: null / not available, not zero. |
| Cached input | Separate reported subset; never add it again to total input. |

Token counts may differ by model, Unicode text, serialization, role framing, tool schemas and message boundaries. Do not add counts from isolated fragments and claim a precise full-context value. Do not imply that a skill descriptor charges for its unseen body, that a tool call implies its definition was included, or that a file read automatically occupies the next request. If a compatible tokenizer is unavailable, show characters/bytes and unknown tokens; an optional clearly marked coarse estimate must never be reported as actual usage.

## 5. Minimal implementation

- **Rust core:** read-only adapter for authorized session records and configuration, normalized event/item records, graph projection, local tokenizer interface.
- **Local UI:** a small bundled web interface and loopback-only read API. No account, cloud backend, paid service, or model key.
- **Integration:** start with one well-understood adapter for existing Codex records and configuration; add Claude Code through its documented user-visible records only after validating the same semantics. Shared event format enables future adapters without changing the UI. No new coding-agent execution to collect data.
- **Data:** in-memory/indexed local data only as needed. If persistent indexing is necessary, keep it local, metadata-first, workspace-scoped and removable. No ingestion of credentials, unrelated conversations, hidden reasoning or protected provider-side content. Treat logs as untrusted inert data.

A normalized item needs an ID, kind, source reference, scope, content hash (when accessible), timestamp, state and optional token measurement with tokenizer/version. A relationship needs source/target IDs, relation type, evidence reference and certainty. A request needs session/turn/request IDs, observed item links, reported counts and a coverage marker. Store enough to reproduce the view; avoid an elaborate platform or graph database.

Adapter documentation: [Codex App Server](https://developers.openai.com/codex/app-server/), [VS Code context](https://code.visualstudio.com/docs/agents/concepts/context), [Claude Code hooks](https://code.claude.com/docs/en/hooks). These establish available surfaces, not a promise that all requests or messages can be reconstructed.

## 6. Acceptance criteria for the first release

| Check | Required result |
|---|---|
| Baseline | Open a selected workspace without starting an agent; show applicable instructions, skill/tool configuration and clear configured-versus-loaded states. |
| Timeline | Open an existing session and select a turn/request; show trace-backed tool invocations and results. |
| Graph | Click any displayed node/edge and trace it to the available source. Mark hypotheses and unavailable evidence explicitly. |
| Token accounting | On known fixture text, count with a named compatible tokenizer; distinguish exact offline text count from estimated request attribution. Include Unicode and code examples, opaque data and cached counts. |
| Comparison | Show evidenced changes between captures; absence from a partial capture is not proof of removal. |
| Safety | No agent invocation, no additional model/token consumption, no unauthorized outbound network traffic, no credentials or private reasoning read; original source data stays untouched. |
| Reproducibility | Import the same sanitized fixture twice and obtain identical normalized events and graph relationships. Test missing records and unsupported schemas. |

Validate actual adapter coverage against consented local records before claiming support. Use synthetic fixtures only as clearly labeled test inputs, not as real results. The tool is successful when a developer can answer the five questions without hunting through logs or spending model tokens.

## 7. Scope guardrails

Do **not** build agent orchestration, prompt editing/refinement, automatic skill optimization, cost/FinOps dashboards, model benchmarking, benchmarking leaderboards, workspace management, enterprise analytics, a cross-team cloud service, or a generic static analysis suite. No automated fixes or LLM-generated recommendations in the MVP. A user can judge their context and change their own configuration independently.

The [earlier v0.1 design](https://github.com/iyalbulabs/context-unfold/blob/768a91b1867d7fdc1ea93220fc24e8b516d27b0d/docs/SPEC.md) is historical research; it is not a larger backlog that must be implemented. This v0.2 scope is the implementation target.

## 8. Open-source workflow

Public [Context Unfold repository](https://github.com/iyalbulabs/context-unfold), MIT license, no CLA. Community members work in forks and submit focused pull requests. Main is protected: non-administrator direct pushes are blocked; pull requests require one approving review, dismissal of stale reviews and resolved conversations. The sole current administrator may bypass the pull-request requirement during initial development. Force pushes and branch deletion are disabled in the configured protection. Do not require CI jobs that do not exist yet. Add tests and status checks as the implementation matures. Keep the app free and focused.
