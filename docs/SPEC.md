# Context Observatory | Product & Architecture Specification

**Product and architecture specification · v0.1 · 1 January 2027 · Draft for community review**

Context Observatory is the working product name for this Iyalbu Labs project. The project is planned as a free, MIT-licensed, community-maintained tool with no contributor license agreement (CLA). It is not implemented yet.

# 1. Executive summary

Context Observatory is a passive, editor-independent context flight recorder for coding agents. It answers **what contributes to the context of an agent, from where, at which point, and with what evidence**. It exposes the startup baseline, the evolution of context at individual model-request boundaries, the relationships between instructions, skills, files, tools, and subagents, and the observable effects of changes or conflicting rules. It is designed for developers, maintainers, architects and teams using terminal, desktop, or IDE coding agents.

The core experience is inspection, not optimization. The application never asks a model to explain its behavior or initiates model requests. It does not inject text, tools, skills, prompts, or instructions into any agent. All inspection is deterministic and local by default. The developer may use evidence to refine their configuration independently.

# 2. Problem statement and motivation

Coding agents combine static instructions, loaded customizations, discovered files, tool catalog definitions, conversation history, tool results, subagent handoffs, memory and provider-specific scaffolding. A person can usually see their own prompt and the final answer but often cannot explain why a particular artifact appeared, which instructions were available versus actually loaded, or why context grew. A flat token counter does not explain composition. An ordinary transcript does not establish what was retained in subsequent model requests.

Public discussion has identified agents forgetting [architectural decisions](https://www.reddit.com/r/codex/comments/1uzo3jq), large [persistent context files](https://www.reddit.com/r/codex/comments/1wgkx6l), and difficulty navigating an indexed [knowledge vault](https://www.reddit.com/r/ClaudeCode/comments/1xixsh5/). Recent [context rot research](https://arxiv.org/abs/2606.09090) and a [controlled conflicting-instruction experiment](https://arxiv.org/abs/2610.30571) motivate inspecting source consistency and precedence. These are evidence of problems, not proof of market size or that this proposed product solves them.

Current viewers such as [Model Context Lens](https://marketplace.visualstudio.com/items?itemName=sidsoftstudio.model-context-lens), [Agent Context Trail](https://marketplace.visualstudio.com/items?itemName=VectorMind.agent-context-trail), and [SkillTrace](https://marketplace.visualstudio.com/items?itemName=masanori-satake.skilltrace-solo) demonstrate overlap. The differentiator is structured, cross-agent context provenance, request-by-request comparison, explicit evidence and deterministic diagnostics, not another generic cost dashboard. Validate this differentiation before claiming novelty.

# 3. Product principles and scope

- **Passive by design:** zero extra model requests, zero model-generated diagnostics, zero prompt or MCP-injected tokens, zero autonomous agent execution. Never automatically invoke a coding agent, including native commands that might start a model session.
- **Provider-neutral:** observability at the agent/harness boundary, not a wrapper around a particular IDE or model.
- **Evidence first:** distinguish observed facts, estimates, configured state, and unknowns. Never claim access to protected provider instructions or private reasoning or reconstruct unknown context.
- **Local first:** user-authorized workspace and session scopes only; no outbound telemetry; sensitive content capture explicitly opt-in; no cloud dependency or paid service.
- **Reproducible:** deterministic parsing, immutable observation provenance, documented adapter versions, fixture-based regression tests and explicit limits.
- **Open by default:** free project, MIT, no CLA. No opaque commercial telemetry or proprietary data format required to inspect traces.

## Non-goals

- Agent orchestration, shared memory, a new LLM harness, auto-remediation, prompt editing, tool execution, policy enforcement, model benchmarking by invoking a provider, or reconstructing hidden chain-of-thought.
- Guaranteeing that a document was used simply because it was open, discovered or read; inferring a model's hidden decision process; guaranteeing completeness of a provider's request data.
- Providing a universal correctness, helpfulness or causal relevance score. We may show measurable consistency and candidate signals. User review remains authoritative.

# 4. Personas and jobs to be done

| Persona | Primary question | Desired outcome |
|---|---|---|
| Individual developer | Why did context grow? | Locate the contributing artifact or tool result in seconds. |
| Skill author | Is my skill discovered, invoked and actually exposed? | See activation, scope, repeated inclusion and references with evidence. |
| Architect | Which project rules were available or conflicted? | Review observable policy mismatches and stale references. |
| Maintainer | Is an adapter accurately representing events? | Reproduce ingestion, verify source evidence and share sanitized fixtures. |
| Team lead | How does context vary across agents or workspaces? | Compare equivalent captured sessions without sending source data to a service. |

The product is successful when a user can answer those questions without asking the coding agent to introspect itself.

# 5. Terminology and evidence semantics

An **agent harness** assembles the model request; an **interface** (CLI, desktop, IDE) presents a session. One user turn may produce multiple model requests, parallel child sessions and tool interactions. A **context item** is one identified source artifact, message, result, definition or summary. A **snapshot** is a model-request-boundary representation of what is observable; an incomplete snapshot is not a reconstructed full prompt.

| State | Definition |
|---|---|
| Configured | Artifact exists in the selected scope and possibly matches known discovery rules. |
| Discovered | A recorded event indicates that the harness located it. |
| Available | Evidence that a definition or descriptor was advertised to the agent. |
| Invoked | An observed skill/tool/subagent activation event. |
| Read | Observable file or resource access, not proof of model-request inclusion. |
| Included | Captured request or explicit metadata verifies inclusion for that request. |
| Retained | The item is independently observed again in a later request. |
| Compacted | A compaction event was recorded; exact retained/removed detail only when exposed. |
| Removed | Confirmed absence from a complete comparable snapshot or explicit removal event. |
| Unknown | Evidence insufficient to determine the state. |

Evidence levels: **Observed** (direct event/content), **Reported** (provider aggregate), **Estimated** (deterministic/local calculation), **Configured** (static discovery), **Unavailable** (not supplied), and **User annotated** (human verdict, not runtime fact). These are evidence classes rather than a confidence probability. Every value shows source, adapter version, timestamp and coverage. A missing observation cannot be treated as absence or zero.

# 6. Context composition model

Track separately: system/harness categories when exposed by documented user-facing telemetry, user and workspace instructions, scoped directory instructions, skill descriptors and full bodies, custom agents, hooks and their recorded contributions, memory, tool descriptors/schema, attached file or text excerpts, discovery events, tool result payload sizes, assistant/user conversation, subagent handoffs, compaction summaries and unknown overhead. Do not double-count a file read as a request item unless inclusion is separately established. Do not display protected provider-side instructions or private reasoning.

A startup inventory can be produced before any user prompt using only permitted configuration and static resolution. It is labeled **expected**, not actual runtime inclusion. Once a captured first request arrives, reconcile the baseline with evidence. An agent may employ deferred loading or different precedence semantics; adapters own provider-specific rules and must state when a rule is unsupported or approximate.

# 7. User experience specification

## 7.1 Workspace and session selector

Start with an explicit workspace picker and supported agents. Display agent, harness version, model name when reported, host/source, workspace, branch/commit if available and session time. Use partial-capture badges and explain unavailable surfaces. Local session import should support historical snapshots without starting a new agent. Select one session, compare two sessions or drill down to a distinct subagent. Do not mix different workspaces by default.

## 7.2 Cold Start / Baseline

**Goal:** understand the default context contribution before the conversation begins. Display a treemap of contributor categories (area represents measured or estimated token size only if comparable) and scope bands for global, project, directory, agent and deferred resources. Beside it, show top contributors, configured count, observed inclusion count, and unattributed remainder where reconcilable. Filters: always-on, conditional, deferred, unknown; scope; source kind; provider; version.

Each tile opens source metadata, activation/loading condition, file path and line or event reference, byte count, tokenizer and estimation method. Show discovery-only entries distinctly; do not suggest they consume full body tokens. On an already completed session, provide both the historical first-request view and the current expected baseline; never silently use current files as historical content.

## 7.3 Context Timeline

**Goal:** identify what changed in every model request, including multiple requests per user turn. Use a zoomable stacked area or bar display when category attribution is comparable, with an adjacent request-level event strip. Show provider-reported input, output and cached token fields as distinct measures. Context-window occupancy, lifetime usage and cache reuse are not interchangeable. Compaction markers show when it occurred; summaries and removed/retained details appear only when recorded. If attribution is incomplete, show an unknown segment or omit the composition chart rather than fill it with artificial zeroes.

Click a spike, select a subagent lane, filter by event kind, navigate previous/next request, inspect source evidence and compare selected snapshots. All charts must have accessible table equivalents, readable color legends and keyboard navigation.

## 7.4 Evidence Graph

**Goal:** explain connections, not infer private reasoning. Use a navigable layered directed graph with task, scope, instruction, skill, agent, tool, document, observed request and result node classes. A graph edge is an asserted observable relationship such as `configured_in`, `discovered`, `references`, `invoked`, `read`, `attached`, `returned`, `included_in`, `observed_again`, `compacted_by` or `policy_conflict_candidate`. Edge rendering distinguishes direct and inferred relationships using labels and line patterns, not color alone.

Select any node to inspect identity, source location, content hash, scope, observed lifecycle, size, version and related events. Select an edge to inspect the explicit reason and supporting event ID, timestamp and source. Search, pan, zoom, collapse groups by scope or turn, filter to one path, and surface disconnected/no-evidence nodes. The graph is derived from evidence; it does not say why a model internally chose an action.

```mermaid
flowchart LR
    A[User task] -->|observed invocation| B[Skill descriptor]
    B -->|explicit reference| C[Runbook]
    C -->|observed read| D[File/resource result]
    D -->|captured inclusion| E[Model request]
    F[Workspace instruction] -->|captured inclusion| E
    G[Configured MCP server] -.->|availability unknown| H[Tool descriptor]
    E --> I[Next observed events]
```

## 7.5 Instruction Inspector and Diagnostics

**Goal:** distinguish relevant evidence from tentative correlations. A searchable sortable table includes title/type, scope, source location, activation rule, static state, discovered/invoked/read/included state, first/last observed request, repeat count, estimated size, associated tool or change events and diagnostic state. Click a row for the evidence chain and versioned source excerpt if authorized.

Diagnostic rules: exact duplicate normalized content, oversized payload (user-configurable threshold), repeated observed same-content read, missing referenced file, dead/broken link, versioned source drift, explicit contradictory structured policies, and potential policy deviation where an observed action conflicts with a testable rule. Label uncertain matches as candidates. For prose-only instructions, do not use a model to classify intent. Human review can record helpful, irrelevant, conflicting or unclear without altering the original evidence.

Example: an active rule requires an integer monetary representation, and a changed schema explicitly introduces a floating-point column in the matching scope. Show the observed change and rule as a potential conflict. A task might legitimately change that rule, so the user must adjudicate. A skill with zero *observed* invocations may be unnecessary for that captured set of tasks, but is not proved globally unused.

## 7.6 Context Diff and Evidence Drawer

Select two requests from a compatible session or two selected sessions. Show Added, Changed, Retained, Confirmed Removed, Compacted and Unknown. Compare stable item identities and content hashes; preserve version and source evidence. A partial snapshot cannot prove removal. Distinguish repeated content from duplicate attribution. If a change is detected in a current configuration file, report the current-vs-recorded version mismatch; never replace recorded history.

Every details drawer includes source origin, location or event ID, event time, capture method, coverage, evidence class, redacted or omitted payload status and a copyable sanitized summary. Opening an original source or including raw content requires explicit workspace and content scope. Export is manual, previewed, local and redacted by default.

# 8. Functional requirements and acceptance criteria

| ID | Requirement | Acceptance criterion |
|---|---|---|
| FR-01 | Explicit workspace/session import | Import only selected sources, preserve source bytes and do not launch any agent. |
| FR-02 | Read-only startup inventory | Show scoped concepts and expected loading rules with evidence labels before any prompt. |
| FR-03 | Canonical event normalization | Parse known adapter versions, preserve raw references and retain unrecognized events as unknown. |
| FR-04 | Request and turn separation | Correlate multiple model requests within one user turn and isolate subagents. |
| FR-05 | Token accounting | Keep actual provider counts, local estimates, cache counts and cumulative usage separate. Unknowns are null. |
| FR-06 | Context snapshots | Reconstruct only what evidence permits; clearly identify incomplete snapshots. |
| FR-07 | Graph provenance | Every rendered relationship is grounded in a source event or marked inferred/configured. |
| FR-08 | Diff | Never report removal from a partial capture solely because an item is absent. |
| FR-09 | Diagnostics | Deterministic findings cite exact evidence; qualitative judgments stay tentative or user-authored. |
| FR-10 | Local web UI and CLI | The same core serves interactive visualization and machine-readable offline export. |
| FR-11 | Passive observation | No AI calls, prompt injection, automatic skill invocations or unauthorized configuration modifications. |
| FR-12 | Privacy and redaction | Metadata-only default; scope isolation, opt-in content, manual export preview and delete derived data. |
| FR-13 | Adapters | Adapter manifest declares version, supported fields, sources, limitations and fixtures. |
| FR-14 | Reproducible results | Replay fixture twice with identical normalized output, excluding documented run timestamps. |

# 9. Integration plan

Each adapter must use documented or explicitly user-authorized existing artifacts. Never read authentication secrets, browser storage, internal protected prompt material, hidden reasoning, or unconsented personal conversations. No interception of TLS or private APIs. A version-sensitive local file parser is a best-effort integration with compatibility fixtures, not a guaranteed stable API.

| Harness | Passive observation route | Limits and release priority |
|---|---|---|
| Codex | User-selected historical session events; existing authorized App Server notifications when available. | P0: token and compaction boundaries, observable tool/file events. No app-server command invoking a session for inspection. |
| Claude Code | Selected historical transcripts, existing user-enabled hooks/status records and permitted static configuration. | P0/P1: skill/tool discovery and context composition only where recorded. No automatic `/context` invocation or background Claude process. |
| GitHub Copilot | User-exported Agent Debug Logs/Chat Debug data; optional existing local OpenTelemetry exports. | P1: explicit supported request evidence when available; no invasive extension scraping. |
| OpenCode | Documented existing plugin context/event stream, optional passive observation integration. | P2: implement and test per released API version. Never change model request. |
| Other clients | Import normalized traces, manual documented export or approved adapter. | Community extensions; report unsupported capture. No pretend universal support. |

Sources: [Codex App Server](https://developers.openai.com/codex/app-server/), [Claude hooks](https://code.claude.com/docs/en/hooks), [Copilot debug views](https://code.visualstudio.com/docs/agents/agent-troubleshooting/chat-debug-view), [OpenCode plugin migration reference](https://opencode.ai/docs/build/plugins/migrate-v1/), [OpenTelemetry GenAI observability](https://opentelemetry.io/blog/2026/genai-observability/). These establish possible integration surfaces, not proven local support. Verify against exact installed versions and consented existing traces before claiming a supported adapter.

# 10. System architecture

Use a Rust workspace with strict module boundaries and a small TypeScript frontend. The product is not a VS Code extension first: the standalone loopback-only web UI and local CLI are peer clients; an optional VS Code thin adapter opens a selected workspace/session in that same UI.

```mermaid
flowchart TD
    A[Authorized local traces and config] --> B[Read-only provider adapters]
    B --> C[Event parser and normalizer]
    C --> D[Append-only observed event ledger]
    D --> E[Context snapshot projector]
    D --> F[Provenance graph projector]
    E --> G[Deterministic diagnostics]
    F --> G
    E --> H[Local query service]
    F --> H
    G --> H
    H --> I[Standalone web UI]
    H --> J[CLI and local export]
    H --> K[Optional VS Code adapter]
```

## 10.1 Proposed repository layout

```text
context-observatory/
  README.md
  LICENSE
  CONTRIBUTING.md
  SECURITY.md
  CODE_OF_CONDUCT.md
  docs/SPEC.md
  docs/adr/
  schemas/context-event-v1.json
  crates/context-core/
  crates/context-schema/
  crates/adapter-codex/
  crates/adapter-claude/
  crates/context-store/
  crates/context-graph/
  crates/context-diagnostics/
  crates/context-cli/
  crates/context-server/
  web/
  integrations/vscode/
  fixtures/synthetic/
  fixtures/consented-redacted/
  tests/
```

Candidate technologies (evaluate before pinning): Tokio for bounded asynchronous ingestion, Serde for schema conversion, SQLite for local event/index storage and transactions, fast content hashing for identity, an appropriate local tokenizer for explicitly estimated sizes, Axum for a loopback query service, a typed frontend with accessible SVG/canvas graph rendering. The data model is not tied to a graph DB. No LLM runtime or subscription required. Audit dependency licenses and pin lockfiles. Rust must deliver maintainability and resource-bounded performance, not merely serve as a branding decision.

## 10.2 Event and snapshot contracts

Canonical event schema includes `schema_version`, `adapter_id`, `adapter_version`, `source_locator`, `workspace_id`, `session_id`, optional `parent_session_id`, `turn_id`, `request_id`, stable `event_id`, observed and ingestion timestamps, `event_type`, `item_id`, `item_kind`, `origin`, `scope`, `activation`, `content_hash`, `evidence_level`, `coverage`, source reference, payload visibility, optional token fields and diagnostic detail. Raw user-provided IDs should only be persisted where needed, and exports should pseudonymize them. Use namespaced provider extension keys so loss of fidelity is explicit rather than hidden.

Illustrative synthetic event (not a live trace):

```json
{
  "schema_version": 1,
  "event_id": "demo-0004",
  "adapter_id": "fixture",
  "adapter_version": "0.1",
  "workspace_id": "demo-workspace",
  "session_id": "demo-session",
  "turn_id": "turn-1",
  "request_id": "request-2",
  "event_type": "context_item_included",
  "item_id": "skill:database-migrate:rev1",
  "item_kind": "skill_body",
  "origin": "workspace",
  "scope": "billing",
  "activation": "invoked",
  "evidence_level": "observed",
  "source_ref": "fixture:events.jsonl#line4",
  "coverage": "partial",
  "content_hash": null,
  "tokens": {"estimated": null, "reported": null}
}
```

The store maintains append-only normalized events, source checkpoints, reconstruction coverage, deterministic derived snapshots and graph edges. Track file offsets, generation/inode where supported, deduplicate replay and tolerate partial JSON lines, truncation, rotation, out-of-order timestamps and missing events. Source events remain unmodified. Store derived metadata independently and do not duplicate sensitive raw content by default.

## 10.3 Token accounting rules

Separate request input, output, cached input/read, cache write where exposed, current context-window estimate or reported usage, and cumulative usage. Store values with units, source, tokenizer/model/version and evidence class. Never sum cache subsets into their parent total twice. Never sum the same retained item across requests and describe that result as current window size. Do not equate model byte counts to tokens except as an explicitly documented estimate. A cached item may still occupy context. No API calls to count tokens. Per-item attribution must not masquerade as provider-reported totals. Use null for missing values and disclose unattributed remainder only when totals and components are comparable.

## 10.4 Local interface

Proposed read-only commands: `context scan --workspace`, `context import --source`, `context sessions`, `context inspect --session --request`, `context graph --session`, `context diff --from --to`, `context diagnostics`, `context export --redacted`, and `context serve --local`. Commands are product-managed, not coding-agent commands. No agent invocation, workspace edits or tool calls occur. The HTTP query service binds to loopback with same-origin and local authentication defenses; remote serving is out of scope for v0.1. Export requires destination selection and redaction preview. Use pagination and bounded event streaming to keep browser memory stable.

# 11. Privacy, security and safety requirements

- Permit user-scoped workspaces and explicitly selected local trace paths; workspace trust and symlink/path confinement. No default recursive crawl of private files or unrelated projects. No automatic reading of API keys, tokens, credentials, passwords, hidden provider data or encrypted reasoning. Raw trace evidence is untrusted data, never executable instructions.
- Metadata-only default, opt-in text/excerpt retention by workspace, configurable retention, manual deletion of derived stores, and redacted local export with allowlisted fields. Do not claim redaction is infallible or expose proprietary code in public fixtures.
- Treat HTML/Markdown/log content as untrusted: render as text or sanitized Markdown, strict CSP, no automatic remote asset loads, escaped labels, bounded input and output sizes, query parameter validation, fuzz malformed logs. No permission grants, tool execution or network calls to model endpoints. Optional observations must not modify agent context or approvals.
- No cloud accounts, model gateway, tracking pixels, telemetry upload, paid API dependency or paid CI. Minimize CPU/RAM overhead of watchers; no mandatory resident daemon. Signed/checksummed release packages and audit dependencies. Document the limits of local-user trust: local traces can be incomplete, edited or forged, and hashes do not establish the truth of a claim.

# 12. Validation and release gates

Start from existing user-approved or public redacted traces and clearly labeled synthetic fixtures. Synthetic fixtures are appropriate for parser/diagnostic QA only, not evidence of real behavior, accuracy or adoption. Do not invoke live coding agents in tests or CI. Community contributions should include expected outcomes and reproducible sanitized input.

| Test group | Required cases |
|---|---|
| Startup inventory | Directory scope, global/project overlap, deferred skills, unobserved configuration, unknown precedence. |
| Event parsing | Partial lines, malformed records, unknown schema/version, duplicate records, out-of-order timestamps, rotation/truncation, interruption. |
| Evidence truth | Available vs invoked vs read vs included; absent from partial snapshot vs confirmed removal; compaction with and without summary. |
| Accounting | Cached subset, cumulative vs current input, retries, opaque/unattributed counts, unavailable model/tokenizer, multiple requests per turn, child sessions. |
| Graph | Explicit links vs inferred paths, stale source versions, cycles, isolated nodes, missing evidence, scoped child-agent context. |
| Diagnostics | Exact duplicates, irrelevant-looking activation marked tentative, missing references, structured contradictory rules, allowed change vs real policy conflict; no automatic helpfulness ratings. |
| Privacy | Test secrets in payloads, path escape, malicious HTML, untrusted log instructions, private workspace isolation, opt-out, preview/export redaction, no network/model calls. |
| UI and performance | Large traces, streaming updates, filter/search correctness, keyboard/screen-reader alternatives, responsive views, memory and CPU measurement. |

Release gate targets (proposed, benchmark before claiming performance): 100% of required deterministic fixture expectations; no unauthorized outbound network access or agent invocations; no fabricated telemetry; exact reproducibility across repeated fixture imports; all supported graphs preserve evidence links; UI supports at least 100,000 normalized events with bounded memory and paged rendering on benchmark hardware; Linux/macOS/Windows CI and package smoke tests. Performance targets are goals, not measured results. Verify product usefulness with opt-in developer feedback on ability to trace unexpected contributors back to evidence. No collection analytics by default.

# 13. Roadmap and community governance

**Milestone 0 — Open design:** Publish this draft, define event schema and sample fixture format, collect maintainer feedback through GitHub discussions and issues. Check competitors and supported interfaces before claiming differentiation. No fake testimonials or promotional spam.

**Milestone 1 — Core proof:** Rust parser, selected Codex recorded traces, synthetic test suite, deterministic event ledger, static baseline, CLI inspection and explicit evidence coverage. No agent requests or active instrumentation.

**Milestone 2 — Visual MVP:** Local web UI with Cold Start treemap, Timeline, Evidence Graph, Instruction Inspector and Context Diff, accessible visualizations, sanitized export. Validate all displayed metrics against fixtures and consented real traces. Add properly qualified Claude adapter.

**Milestone 3 — Ecosystem:** Optional VS Code interface, Copilot, OpenCode and community adapters as supported. Stable trace format and versioned compatibility tests; open quality fixtures. Add integrations only after documented-source verification. No feature bloat, no agent invocation, no product-managed optimization.

Publish code under MIT with no CLA. Repositories owned by an organization rather than an individual project namespace; contributor identities are attributed by GitHub. CONTRIBUTING explains human-review expectations, test-driven changes, issue-first discussions, no proprietary traces, no token-consuming CI and respect for upstream licenses. Use standard free public GitHub Actions runners, public Issues and Discussions, reproducible releases and explicit security reporting. Adopt a clear maintainer policy; decisions affecting compatibility and privacy should be recorded publicly. Iyalbu Labs is the GitHub organization; the Marketplace publisher remains a separate decision.

# 14. Open decisions and definition of done

- Which initial Codex and Claude record formats are stable enough to support? Confirm the fields through consented historical session samples; do not promise live request completeness.
- What source windows/retention defaults balance privacy, usefulness and storage? Decide with community feedback.
- Which tokenizer and graph UI library satisfy license and cross-platform constraints? Run offline benchmarks against known inputs.
- Which canonical event fields map directly to OpenTelemetry GenAI versus a project-specific extension? Document version negotiation and loss of fidelity.
- Final product name, publisher identity and first contributor issue scope.

**Definition of a successful first release:** an engineer can select an existing session without sending a model request, inspect the default startup configuration versus recorded initial context, trace a surprising contribution to its source event, understand the difference between configured and included items, inspect a policy/freshness candidate with cited evidence, compare two snapshots, and export a sanitized report. The tool explains observable state and clearly acknowledges gaps. That is the product.
