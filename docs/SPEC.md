# Context Unfold | Product & Architecture Specification

**Product and MVP specification · v0.4 discovery update · 1 January 2027 · VS Code-first design target**

Context Unfold is a free, MIT-licensed, local-first context debugger by Iyalbu Labs. **Understand your agent’s context, step by step, inside VS Code.** The application has one job: make the available evidence about an agent’s context understandable. This is not a cost dashboard, an agent manager, or a context optimization product.

## 1. The five questions

1. What is configured or loaded before I type my first prompt?

2. What context items are visible in each subsequent request or turn?

3. How are instructions, skills, memory, files, tools and results connected?

4. Why did an item appear, if the evidence identifies a loading trigger or a plausible relationship?

5. How many tokens would each accessible instruction or context item occupy?

No coding-agent call, remote model request, prompt injection or proxy is required. The app reads existing authorized local configuration and session evidence; it cannot see content the provider does not expose.

## 2. VS Code-first workflow

Install Context Unfold as a VS Code extension. Its own Activity Bar icon opens a native session tree alongside existing coding agents without modifying their views. The user may move the view to the right-hand Secondary Sidebar using VS Code’s standard layout controls. The [VS Code Sidebar guide](https://code.visualstudio.com/api/ux-guidelines/sidebars) documents that extensions cannot directly contribute to the Secondary Sidebar by default. The extension opens a reusable Webview editor tab in the main editor area when a session is selected.

- **Native sidebar — Sessions:** automatically discover sessions under known local harness roots across workspaces. The default All sessions list is sorted by recorded creation time descending, with file creation as a labeled fallback and unknown creation last. A separate Agent harnesses group shows sessions by provider and detected store coverage. Each row shows session name, time, and coverage; selection opens or updates the Context Unfold editor tab. Discover metadata only under known session roots automatically, or additional explicitly selected files/directories, with Refresh and Add session file actions. No whole-drive scan; unsupported or inaccessible stores are marked unavailable. Do not require agents to be running. Automatic discovery may be disabled in settings. Opening a session reads its authorized record; current baseline configuration remains workspace-scoped.

- **Main editor — Context Unfold:** title, selected session name, provider, actual session-record location, workspace location, and a source/coverage label. Sticky stats row: Instructions, Skills, Tool calls, Agents, Turns, each with count and locally measured token subtotal when available. Beneath it, a chronological, vertically scrollable list grouped by startup and turn, with expandable request boundaries where recorded. Every card has a type badge, token badge, short redacted text, source/time/scope, and evidence state. Expand in place to reveal the authorized text and source reference, why it was loaded (or unknown), and related events; no dedicated graph or inspector pane is necessary. Tool call and result cards link to each other. User messages, observed assistant output, file references, configuration, and compaction events can appear when evidenced.

- **Compact editor rail — Loaded skills and tools:** a narrow collapsible list inside the editor showing observed loaded/invoked skills and tools, with separate configured/discovered labels where loading is not proven. Click a list item or a stats category to filter or jump to relevant cards; clear restores chronology. Keep the rail responsive and hide it when narrow. Do not add a separate analytics dashboard.

The stats header defaults to the selected parent session, and a visible scope selector can narrow to a turn/request or child branch. Distinct instruction/skill identities count once per scope; tool calls, spawned agents and turns count distinct observed event/agent/turn IDs. Token subtotals are sums of locally measured, distinct accessible text records within that scope, labeled **known text tokens** (not total billed input). Missing text/tokenizers leave a partial total and unknown-item count. Only show provider-reported input/output/cached usage separately when available, with the correct request/session scope. No duplicate cumulative usage snapshots, repeated renderings or parent/child double counts. Clicking any metric filters cards rather than initiating a model call.

### Layout reference (illustrative, not captured telemetry)

```text
VS CODE  |  Context Unfold: Session A                          | CONTEXT UNFOLD
         |  Location: /…/session.jsonl                        | ▾ Codex
         |  Instructions  Skills  Tool calls  Agents  Turns  |   Session A
         |  count + tokens (known / partial)                  |   Session B
         |  ───────────────────────────────────────────────  | ▾ Copilot
         |  Startup (configured / observed separately)        |   Session C
         |  [Instruction] [tokens: …]  text preview          |
         |  [Skill]       [tokens: …]  text preview          |
         |  Turn 1                                           |
         |  [Tool call] → [Tool result]                       |
         |  ▸ Subagent: name · child counts / tokens          |
         |  [Assistant message]                              |
         |  Turn 2…                 Loaded skills / tools ▸   |
```

**Subagents:** insert a collapsible child branch card at its observed spawn/invocation event in the parent's chronological sequence. Show the child name/ID, status/time interval where evidenced, child turns and known tokens. On expansion, render the child’s own sequential cards with an indented rail and nesting for descendants; concurrent siblings remain independent and ordered by observed spawn time, not an invented execution order. Link returned results back to the parent. Use explicit IDs/parent-child evidence only; unlinked or missing child traces show an unavailable/unknown state, not guessed flow. In parent-only scope child token subtotals remain separate; an optional 'include descendants' scope aggregates distinct child sessions exactly once. Relations are displayed via source links and contextual cross-references; a full graph is not an MVP requirement.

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

## 4. Per-item and category token accounting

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

- **Rust core:** reuse the existing local Rust parser, normalizer, evidence model, session discovery and tokenizer. Add provider-specific read-only adapters and parent-child identifiers as needed; no graph database or inference runtime.

- **Lightweight editor framework:** a small TypeScript VS Code extension host using native TreeDataProvider, commands and WebviewPanel APIs. Use Preact + TypeScript for the card-based webview, bundled at build time using Vite, with VS Code theme tokens and local CSS. No Electron instance, external CDN, heavy chart/graph library or separate browser requirement. Use virtualized/windowed rendering or incremental paging for long sessions, compact collapsed cards, lazy loading and cancellation on selection changes. Reuse the existing Rust local transport (loopback only with access controls) or a bounded local subprocess interface; do not start a new backend per card. Measure startup time, memory and large-session responsiveness before adding dependencies.

- **Integration:** discover all known local harness stores, prioritizing Codex, Copilot CLI and VS Code Chat where supported; the existing Codex adapter is the starting point. Copilot adapter reads supported persisted user-authorized Agent Debug Log/session exports (including OTLP JSON where supported), with a version-aware local discovery path only after validation. Claude Code and other tools use the same adapter contract as independently validated records become available. No new agent execution, instrumentation changes, or paid model requests to populate the UI. Distinguish session history from actual captured request context.

- **Data:** in-memory/indexed local data only as needed. If persistent indexing is necessary, keep it local, metadata-first, workspace-scoped and removable. No ingestion of credentials, unrelated conversations, hidden reasoning or protected provider-side content. Treat logs as untrusted inert data.

A normalized session needs provider, ID, title, record/workspace location, last observed time, coverage, and optional parent session ID. An item needs an ID, kind, source reference, scope, hash (when accessible), timestamp, state and optional token measurement with tokenizer/version. An event needs stable ordering, session/turn/request IDs, optional linked tool-call/result or spawn/child IDs, source reference, certainty and reported counts. Derive category counters from these records; do not fabricate missing fields.

Reference surfaces: [VS Code Tree View](https://code.visualstudio.com/api/extension-guides/tree-view), [Webview](https://code.visualstudio.com/api/ux-guidelines/webviews), [Copilot debug logs](https://code.visualstudio.com/docs/agents/agent-troubleshooting/chat-debug-view), [Codex App Server](https://developers.openai.com/codex/app-server/), [Claude Code hooks](https://code.claude.com/docs/en/hooks). These establish available surfaces, not a promise that all requests or messages can be reconstructed.

## 6. Acceptance criteria for the first release

| Check | Required result |
|---|---|
| Sidebar | Install VSIX; native Activity Bar icon and provider/workspace session tree appear; move view to the right using standard VS Code controls. Selecting a session opens the correct reusable main editor tab. |
| Discovery | Known local harness session evidence across workspaces appears automatically without starting agents, sorted by creation time; additional authorized imports and unsupported stores are labeled. No unrelated directories are scanned. |
| Session header | Correct title, location, provider and coverage; five category counts and known-token subtotals reconcile to distinct records; unknowns are not zero. |
| Sequential cards | Startup, turns and requests display in observed order; click a metric/rail item to filter; expand any card to inspect authorized evidence. Tool call/results link correctly. |
| Child flow | Parent has a collapsed spawn branch; expand to see child cards with nested/concurrent flow and return links. Unlinked children aren't guessed; inclusion of descendants cannot duplicate tokens or usage snapshots. |
| Token accounting | Known Unicode/code/tokenizer fixtures reconcile; distinguish exact offline text count from estimated request attribution; cached input is a subset. |
| Performance | Large fixture opens progressively; card list is responsive and memory bounded; measure on representative hardware. No unnecessary runtime, network or agent calls. |
| Safety | No unauthorized reads, outbound uploads, agent execution, credential or hidden reasoning inspection, or source modification. |
| Reproducibility | Repeated imports produce identical normalized records, source links and totals. Test missing/truncated records and unsupported schemas. |

Validate actual adapter coverage against consented local records before claiming support. Use synthetic fixtures only as clearly labeled test inputs, not as real results. The tool is successful when a developer can inspect a session’s chronological context, totals, and child branches without hunting through logs or spending model tokens.

## 7. Scope guardrails

Do **not** build agent orchestration, prompt editing/refinement, automatic skill optimization, cost/FinOps dashboards, model benchmarking, benchmarking leaderboards, workspace management, enterprise analytics, a cross-team cloud service, or a generic static analysis suite. No automated fixes or LLM-generated recommendations in the MVP. A user can judge their context and change their own configuration independently.

The earlier v0.1 and v0.2 graph-oriented designs are historical reference (available in Git history); v0.3 is the implementation target. Treat the existing runnable v0.2 prototype as reusable code, not as the approved layout. No feature expansion beyond this focused inspector.

## 8. Open-source workflow

Public [Context Unfold repository](https://github.com/iyalbulabs/context-unfold), MIT license, no CLA. Community members work in forks and submit focused PRs. Main is protected: non-admin direct pushes are blocked; PRs require one approving review from the designated sole code owner @ramanathan23, dismissal of stale reviews, and resolved conversations. The administrator may bypass PR requirements during initial development. Force pushes and branch deletion are disabled in the configured protection. Keep the app free and focused.
