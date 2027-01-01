import { render } from 'preact';
import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import './style.css';

declare function acquireVsCodeApi(): { postMessage(message: unknown): void };
const vscode = acquireVsCodeApi();

type Measurement = { tokens: number | null; estimated_tokens: number | null; characters: number; bytes: number; tokenizer: string | null };
type Metric = { count: number; known_tokens: number | null; estimated_tokens: number | null; unknown: number };
type Stats = Record<'instructions' | 'skills' | 'tool_calls' | 'agents' | 'turns', Metric>;
type Session = { id: string; title: string; provider: string; path: string; workspace: string | null; coverage: string; created_ms: number | null; created_source: string; origin: string };
type Card = { id: string; kind: string; label: string; state: string; source: { path: string; line: number | null }; reference: string | null; scope: string; timestamp: string | null; model: string | null; group: string; request: string | null; preview: string | null; measurement: Measurement | null; related: string[]; child_id: string | null; spawn: boolean; usage: { input: number | null; output: number | null; cached: number | null; scope: string } | null; status: string | null; ended: string | null; context_window: number | null; tool_references: string[] };
type Spend = { requests: number; input: number | null; cached: number | null; fresh_input: number | null; output: number | null; first_input: number | null; peak_input: number | null; context_window: number | null; legacy_observations: number };
type RequestSummary = { id: string; line: number | null; timestamp: string | null; model: string | null; input: number | null; cached: number | null; fresh_input: number | null; output: number | null; carried_input: number | null; window_delta: number | null };
type StepItem = { id: string; kind: string; label: string; line: number | null; tokens: number | null; estimated: boolean; bytes: number; preview: string | null };
type RequestStep = { index: number; request: RequestSummary; added_items: StepItem[] };
type TurnSummary = { group: string; prompt: string | null; prompt_line: number | null; answer: string | null; started: string | null; ended: string | null; status: string | null; context_window: number | null; records: number; tools: number; commands: number; mcp: number; mcp_references: number; agents: number; spend: Spend; requests: RequestSummary[]; steps: RequestStep[] };
type Capabilities = { configured_instructions: number; available_skills: number; discovered_skills: number; observed_skills: number; discovered_tools: number; configured_mcp: number; observed_mcp: number; mcp_references: number; executed_commands: number; agent_branches: number };
type Composition = { category: string; filter: string; items: number; characters: number; bytes: number; tokens: number | null; estimated_tokens: number | null; unknown: number };
type HeavyItem = { id: string; kind: string; label: string; group: string; line: number | null; tokens: number; estimated: boolean; bytes: number; preview: string | null };
type RequestSpike = { request_index: number; group: string; id: string; line: number | null; model: string | null; input: number; delta: number; fresh_input: number | null; cached: number | null; output: number | null; drivers: string[] };
type ChildSpend = { id: string; title: string; turns: number; spend: Spend };
type Page = { cards: Card[]; stats: Stats; scopes: { id: string; title: string }[]; rail: { label: string; kind: string; state: string; count: number }[]; total: number; known_text_tokens: number | null; estimated_text_tokens: number | null; unknown_text_items: number; spend: Spend; requests: RequestSummary[]; turn_summaries: TurnSummary[]; capabilities: Capabilities; composition: Composition[]; top_items: HeavyItem[]; top_spikes: RequestSpike[]; child_spend: ChildSpend[]; next: number | null };
type Capture = { session: Session; page: Page; diagnostics?: string[]; branch?: string; encoding?: string | null };

interface FlameNode {
  id: string;
  label: string;
  shortLabel?: string;
  value: number;
  tone: 'root' | 'turn' | 'cached' | 'fresh' | 'output' | 'skills' | 'tools' | 'results' | 'messages' | 'system' | 'subagent';
  subtitle: string;
  detail?: string;
  turnGroup?: string;
  requestId?: string;
  cardId?: string;
  filterKey?: string;
  children?: FlameNode[];
}

const pending = new Map<number, { resolve: (data: any) => void; reject: (error: Error) => void; timer: number }>();
let requestId = 0;
window.addEventListener('message', event => {
  const message = event.data;
  if (message?.type !== 'response') return;
  const req = pending.get(message.id);
  if (!req) return;
  pending.delete(message.id);
  clearTimeout(req.timer);
  if (message.error) req.reject(new Error(message.error));
  else req.resolve(message.data);
});

function request<T>(data: Record<string, unknown>): Promise<T> {
  return new Promise((resolve, reject) => {
    const id = ++requestId;
    const timer = window.setTimeout(() => { pending.delete(id); reject(new Error('Evidence request timed out')); }, 125000);
    pending.set(id, { resolve, reject, timer });
    vscode.postMessage({ type: 'request', id, ...data });
  });
}

const number = (value: number | null | undefined) => value == null ? '—' : value.toLocaleString();
const compactNum = (value: number | null | undefined) => {
  if (value == null) return '—';
  if (value >= 1_000_000) return (value / 1_000_000).toFixed(2) + 'M';
  if (value >= 10_000) return (value / 1_000).toFixed(1) + 'k';
  return value.toLocaleString();
};
const formatBytes = (bytes: number) => bytes >= 1024 * 1024 ? (bytes / (1024 * 1024)).toFixed(1) + ' MB' : bytes >= 1024 ? (bytes / 1024).toFixed(1) + ' KB' : bytes + ' B';
const originLabel = (origin: string) => ({ user: 'User session', guardian_review: 'Guardian review', subagent: 'Subagent session', top_level: 'Top-level session', chat: 'Saved chat', imported: 'Imported', unknown: 'Origin unknown', configuration: 'Workspace config' } as Record<string, string>)[origin] || 'Origin unknown';
const kindName = (kind: string) => ({ instruction: 'Instruction', skill: 'Skill', tool_definition: 'Tool schema', tool_call: 'Tool call', tool_result: 'Tool result', message: 'Message', user_prompt: 'User prompt', assistant_message: 'Assistant', assistant_answer: 'Answer', command: 'Command', mcp_call: 'MCP call', agent: 'Subagent', request: 'Request', usage: 'Usage', compaction: 'Compaction', configuration: 'Config', memory: 'Memory', file: 'File', turn: 'Turn' } as Record<string, string>)[kind] || kind;

function formatTime(value: string | null) {
  if (!value) return 'Time unavailable';
  const date = /^\d{16,}$/.test(value) ? new Date(Number(BigInt(value) / 1000000n)) : new Date(value);
  return Number.isNaN(date.valueOf()) ? value : date.toLocaleString();
}

function formatTokenLabel(exact: number | null | undefined, estimated?: number | null | undefined) {
  if (exact != null) return `${exact.toLocaleString()} tok`;
  if (estimated != null) return `~${estimated.toLocaleString()} est. tok`;
  return '—';
}

function InlineSourcePreview({ sessionPath, branch, cardId }: { sessionPath: string; branch?: string; cardId: string }) {
  const [text, setText] = useState<string | null | undefined>(undefined);
  const [err, setErr] = useState('');
  useEffect(() => {
    let active = true;
    setText(undefined);
    setErr('');
    request<{ text: string | null }>({ operation: 'preview', path: sessionPath, branch, card: cardId })
      .then(res => { if (active) setText(res.text); })
      .catch(e => { if (active) { setErr(String(e)); setText(null); } });
    return () => { active = false; };
  }, [sessionPath, branch, cardId]);
  if (err) return <div class="muted">{err}</div>;
  if (text === undefined) return <div class="muted">Loading source preview…</div>;
  if (text === null) return <div class="muted">Authorized text unavailable or withheld by trace.</div>;
  return <pre class="inline-pre">{text}</pre>;
}

function buildSpendFlameTree(page: Page, includeSubagents: boolean): FlameNode | null {
  const parentTotal = (page.spend.input || 0) + (page.spend.output || 0);
  const buildTurnNodes = (): FlameNode[] => {
    if (page.turn_summaries.length > 0) {
      return page.turn_summaries.map(turn => {
        const turnIn = turn.spend.input || 0;
        const turnOut = turn.spend.output || 0;
        const turnVal = turnIn + turnOut;
        const reqChildren: FlameNode[] = turn.steps.map(step => {
          const r = step.request;
          const rIn = r.input || 0;
          const rOut = r.output || 0;
          const rCached = Math.min(rIn, r.cached || 0);
          const rFresh = Math.max(0, rIn - rCached);
          const rVal = rIn + rOut;
          const parts: FlameNode[] = [];
          if (rCached > 0) {
            parts.push({
              id: `${r.id}:cached`,
              label: `Carried / cached prefix (${compactNum(rCached)})`,
              shortLabel: `Cached ${compactNum(rCached)}`,
              value: rCached,
              tone: 'cached',
              subtitle: `${number(rCached)} cached input tokens reused from earlier steps`,
              turnGroup: turn.group,
              requestId: r.id,
            });
          }
          if (rFresh > 0) {
            const topAdded = step.added_items.filter(i => i.kind !== 'command').slice(0, 3).map(i => i.label).join(', ');
            parts.push({
              id: `${r.id}:fresh`,
              label: `Fresh input (${compactNum(rFresh)})`,
              shortLabel: `Fresh ${compactNum(rFresh)}`,
              value: rFresh,
              tone: 'fresh',
              subtitle: `${number(rFresh)} uncached input tokens${topAdded ? ' · ' + topAdded : ''}`,
              turnGroup: turn.group,
              requestId: r.id,
            });
          }
          if (rOut > 0) {
            parts.push({
              id: `${r.id}:out`,
              label: `Model output (${compactNum(rOut)})`,
              shortLabel: `Out ${compactNum(rOut)}`,
              value: rOut,
              tone: 'output',
              subtitle: `${number(rOut)} generated output tokens`,
              turnGroup: turn.group,
              requestId: r.id,
            });
          }
          const deltaStr = r.window_delta != null ? (r.window_delta >= 0 ? `+${number(r.window_delta)}` : number(r.window_delta)) : '';
          return {
            id: `req:${r.id}`,
            label: `Req #${step.index} (${compactNum(rVal)})`,
            shortLabel: `#${step.index}`,
            value: Math.max(1, rVal),
            tone: rFresh > rCached ? 'fresh' : 'tools',
            subtitle: `${turn.group} · Response #${step.index} · Input ${number(r.input)} (${number(r.cached)} cached, ${number(r.fresh_input)} fresh) · Output ${number(r.output)}${deltaStr ? ' · Window Δ ' + deltaStr : ''}`,
            detail: step.added_items.length ? `Preceded by: ${step.added_items.map(i => i.label).slice(0, 4).join(', ')}` : undefined,
            turnGroup: turn.group,
            requestId: r.id,
            children: parts.length ? parts : undefined,
          };
        });
        const promptPreview = turn.prompt ? (turn.prompt.length > 42 ? turn.prompt.slice(0, 42) + '…' : turn.prompt) : 'No prompt text';
        return {
          id: `turn:${turn.group}`,
          label: `${turn.group} · ${promptPreview} (${compactNum(turnVal)})`,
          shortLabel: turn.group,
          value: Math.max(1, turnVal),
          tone: 'turn' as const,
          subtitle: `${turn.group}: ${number(turnIn)} input (${number(turn.spend.cached)} cached, ${number(turn.spend.fresh_input)} fresh) + ${number(turnOut)} output across ${turn.spend.requests} requests`,
          detail: turn.prompt ? `Prompt: "${promptPreview}"` : undefined,
          turnGroup: turn.group,
          children: reqChildren.length ? reqChildren : undefined,
        };
      }).filter(n => n.value > 0);
    }
    if (page.requests.length > 0) {
      return page.requests.map((r, idx) => {
        const val = (r.input || 0) + (r.output || 0);
        return {
          id: `req:${r.id}`,
          label: `Req #${idx + 1} (${compactNum(val)})`,
          shortLabel: `#${idx + 1}`,
          value: Math.max(1, val),
          tone: 'tools' as const,
          subtitle: `Response #${idx + 1} · Input ${number(r.input)} (${number(r.cached)} cached) · Output ${number(r.output)}`,
          requestId: r.id,
        };
      });
    }
    return [];
  };

  const turnNodes = buildTurnNodes();
  if (parentTotal === 0 && turnNodes.length === 0) return null;
  const computedParent = parentTotal || turnNodes.reduce((s, n) => s + n.value, 0);

  if (includeSubagents && page.child_spend.length > 0) {
    const childNodes: FlameNode[] = page.child_spend.map(child => {
      const cVal = (child.spend.input || 0) + (child.spend.output || 0);
      return {
        id: `subagent:${child.id}`,
        label: `Subagent · ${child.title} (${compactNum(cVal)})`,
        shortLabel: child.title,
        value: Math.max(1, cVal),
        tone: 'subagent' as const,
        subtitle: `Child subagent "${child.title}" · ${number(child.spend.input)} input (${number(child.spend.cached)} cached) + ${number(child.spend.output)} output across ${child.spend.requests} requests`,
      };
    }).filter(c => c.value > 1);
    const parentNode: FlameNode = {
      id: 'parent-session',
      label: `Main Session (${compactNum(computedParent)})`,
      shortLabel: 'Main Session',
      value: computedParent,
      tone: 'turn',
      subtitle: `Parent session · ${number(page.spend.input)} input + ${number(page.spend.output)} output across ${page.spend.requests} requests`,
      children: turnNodes,
    };
    const combined = computedParent + childNodes.reduce((s, c) => s + c.value, 0);
    return {
      id: 'root-all',
      label: `Main Session + ${childNodes.length} Subagents (${compactNum(combined)} total tokens)`,
      value: combined,
      tone: 'root',
      subtitle: `Combined parent + child agent token processing (${number(combined)} tokens — child windows run independently)`,
      children: [parentNode, ...childNodes],
    };
  }

  return {
    id: 'root-session',
    label: `Total Session Spend · ${number(computedParent)} tokens (${page.spend.requests} model calls)`,
    value: computedParent,
    tone: 'root',
    subtitle: `${number(page.spend.input)} input (${number(page.spend.cached)} cached carry-over, ${number(page.spend.fresh_input)} fresh) + ${number(page.spend.output)} output`,
    children: turnNodes,
  };
}

function buildContextFlameTree(page: Page): FlameNode | null {
  const toneFor = (filter: string): FlameNode['tone'] => {
    if (filter.includes('skill')) return 'skills';
    if (filter === 'tool_results') return 'results';
    if (filter === 'tool_calls' || filter === 'commands' || filter === 'mcp_calls') return 'tools';
    if (filter === 'instructions' || filter === 'tool_definition') return 'system';
    return 'messages';
  };

  const compNodes: FlameNode[] = [];
  for (const comp of page.composition) {
    if (comp.filter === 'commands') continue; // avoid duplicating exec wrapper volume
    const tok = comp.tokens ?? comp.estimated_tokens ?? 0;
    if (tok <= 0) continue;
    const matchingHeavy: FlameNode[] = page.top_items
      .filter(item => {
        if (comp.filter === 'tool_results') return item.kind === 'tool_result';
        if (comp.filter === 'tool_calls') return item.kind === 'tool_call';
        if (comp.filter === 'user_prompts') return item.kind === 'user_prompt';
        if (comp.filter === 'messages') return ['message', 'assistant_message', 'assistant_answer'].includes(item.kind);
        if (comp.filter === 'observed_skills') return item.kind === 'skill';
        return false;
      })
      .map(item => ({
        id: `heavy:${item.id}`,
        label: `${item.label} (${compactNum(item.tokens)})`,
        shortLabel: item.label,
        value: item.tokens,
        tone: toneFor(comp.filter),
        subtitle: `${item.group}${item.line ? ' · line ' + item.line : ''} · ${item.estimated ? '~' : ''}${number(item.tokens)} tokens (${formatBytes(item.bytes)})`,
        detail: item.preview || undefined,
        cardId: item.id,
        turnGroup: item.group.startsWith('Turn ') ? item.group : undefined,
      }));
    const heavySum = matchingHeavy.reduce((s, i) => s + i.value, 0);
    if (matchingHeavy.length > 0 && tok > heavySum) {
      matchingHeavy.push({
        id: `rest:${comp.filter}`,
        label: `Other ${comp.category.toLowerCase()} (${compactNum(tok - heavySum)})`,
        shortLabel: 'Other',
        value: tok - heavySum,
        tone: toneFor(comp.filter),
        subtitle: `Remaining ${comp.category.toLowerCase()} records (~${number(tok - heavySum)} tokens)`,
        filterKey: comp.filter,
      });
    }
    compNodes.push({
      id: `comp:${comp.filter}`,
      label: `${comp.category} (${compactNum(tok)})`,
      shortLabel: comp.category.split(' ')[0],
      value: tok,
      tone: toneFor(comp.filter),
      subtitle: `${comp.items} records · ${comp.tokens != null ? number(comp.tokens) + ' tok' : '~' + number(comp.estimated_tokens) + ' est. tok'} · ${formatBytes(comp.bytes)}`,
      filterKey: comp.filter,
      children: matchingHeavy.length ? matchingHeavy : undefined,
    });
  }

  const skillCatalogNode = compNodes.find(n => n.id === 'comp:discovered_skills');
  const turnCompNodes = compNodes.filter(n => n.id !== 'comp:discovered_skills');
  const skillCatalogTok = skillCatalogNode?.value || 0;
  const firstInput = page.spend.first_input || 0;
  const peakInput = page.spend.peak_input || 0;

  if (firstInput > 0 && peakInput >= firstInput) {
    const unloggedBase = Math.max(0, firstInput - skillCatalogTok);
    const startupChildren: FlameNode[] = [];
    if (unloggedBase > 0) {
      startupChildren.push({
        id: 'startup-system-schemas',
        label: `Base System Prompt, Rules & Tool Schemas (~${compactNum(unloggedBase)})`,
        shortLabel: 'System & Schemas',
        value: unloggedBase,
        tone: 'system',
        subtitle: `~${number(unloggedBase)} tokens in Request #1 baseline from withheld provider system instructions & ${page.capabilities.discovered_tools} tool/MCP JSON schemas`,
      });
    }
    if (skillCatalogNode) startupChildren.push(skillCatalogNode);

    const startupGroup: FlameNode = {
      id: 'startup-prefix',
      label: `Request #1 Startup Baseline (${compactNum(firstInput)})`,
      shortLabel: 'Startup Baseline',
      value: firstInput,
      tone: 'system',
      subtitle: `Request #1 started at ${number(firstInput)} input tokens before tool execution (${number(skillCatalogTok)} in skill catalog + ~${number(unloggedBase)} system prompt & schemas)`,
      children: startupChildren,
    };

    const obsTurnSum = turnCompNodes.reduce((s, n) => s + n.value, 0);
    const rootChildren: FlameNode[] = [startupGroup];
    if (obsTurnSum > 0) {
      rootChildren.push({
        id: 'accumulated-turns',
        label: `Observable Turn & Tool Loop Text (~${compactNum(obsTurnSum)})`,
        shortLabel: 'Turn & Tool Text',
        value: obsTurnSum,
        tone: 'results',
        subtitle: `~${number(obsTurnSum)} local text tokens observed across prompts, messages, tool calls & tool outputs (peak single-request growth: +${number(peakInput - firstInput)})`,
        children: turnCompNodes,
      });
    }
    const total = rootChildren.reduce((s, n) => s + n.value, 0);
    return {
      id: 'context-root',
      label: `Context Window Composition · Peak Request ${number(peakInput)}${page.spend.context_window ? ' / ' + compactNum(page.spend.context_window) : ''} tokens`,
      value: total,
      tone: 'root',
      subtitle: `Startup baseline (${number(firstInput)} tok on Req #1) + observable conversation & tool items (~${number(obsTurnSum)} tok across session)`,
      children: rootChildren,
    };
  }

  if (!compNodes.length) return null;
  const total = compNodes.reduce((s, n) => s + n.value, 0);
  return {
    id: 'context-root-local',
    label: `Observable Context Items (~${number(total)} text tokens)`,
    value: total,
    tone: 'root',
    subtitle: `Local BPE token breakdown across ${compNodes.length} observable categories`,
    children: compNodes,
  };
}

function findNodeById(root: FlameNode, id: string): FlameNode | null {
  if (root.id === id) return root;
  for (const child of root.children || []) {
    const found = findNodeById(child, id);
    if (found) return found;
  }
  return null;
}

function findPathToNode(root: FlameNode, id: string): FlameNode[] | null {
  if (root.id === id) return [root];
  for (const child of root.children || []) {
    const sub = findPathToNode(child, id);
    if (sub) return [root, ...sub];
  }
  return null;
}

function TokenFlameChart({
  page,
  lens,
  onLens,
  zoomTurn,
  onZoomTurn,
  onSelectRequest,
  onSelectCard,
  onOpenFilter,
}: {
  page: Page;
  lens: 'spend' | 'window';
  onLens: (lens: 'spend' | 'window') => void;
  zoomTurn: string | null;
  onZoomTurn: (turn: string | null) => void;
  onSelectRequest: (reqId: string, turnGroup?: string) => void;
  onSelectCard: (cardId: string) => void;
  onOpenFilter: (filter: string) => void;
}) {
  const [includeSubagents, setIncludeSubagents] = useState(true);
  const [zoomNodeId, setZoomNodeId] = useState<string | null>(null);
  const [hovered, setHovered] = useState<FlameNode | null>(null);

  const fullTree = useMemo(
    () => (lens === 'spend' ? buildSpendFlameTree(page, includeSubagents) : buildContextFlameTree(page)),
    [page, lens, includeSubagents],
  );

  useEffect(() => {
    if (lens === 'spend' && zoomTurn) {
      setZoomNodeId(`turn:${zoomTurn}`);
    } else if (!zoomTurn && zoomNodeId?.startsWith('turn:')) {
      setZoomNodeId(null);
    }
  }, [zoomTurn, lens]);

  if (!fullTree) {
    return <div class="flame-card"><p class="muted">No token usage or measurable text items available in this record.</p></div>;
  }
  const tree: FlameNode = fullTree;

  const activeRoot = (zoomNodeId && findNodeById(tree, zoomNodeId)) || tree;
  const breadcrumbs = (zoomNodeId && findPathToNode(tree, activeRoot.id)) || [tree];

  // Flatten activeRoot into flame rows (x in [0, 100], w in [0, 100])
  type Bar = { node: FlameNode; x: number; w: number };
  const rows: Bar[][] = [];
  function layout(node: FlameNode, depth: number, x: number, w: number) {
    if (!rows[depth]) rows[depth] = [];
    rows[depth].push({ node, x, w });
    if (!node.children?.length) return;
    const sum = node.children.reduce((s, c) => s + c.value, 0);
    if (sum <= 0) return;
    let cursor = x;
    for (const child of node.children) {
      const cw = (child.value / sum) * w;
      if (cw >= 0.15) layout(child, depth + 1, cursor, cw);
      cursor += cw;
    }
  }
  layout(activeRoot, 0, 0, 100);

  function handleBarClick(node: FlameNode) {
    if (node.children?.length && node.id !== activeRoot.id) {
      setZoomNodeId(node.id);
      if (node.turnGroup) onZoomTurn(node.turnGroup);
    } else if (node.id === activeRoot.id && breadcrumbs.length > 1) {
      const parent = breadcrumbs[breadcrumbs.length - 2];
      setZoomNodeId(parent.id === tree.id ? null : parent.id);
      if (!parent.turnGroup) onZoomTurn(null);
    }
    if (node.requestId) onSelectRequest(node.requestId, node.turnGroup);
    else if (node.cardId) onSelectCard(node.cardId);
    else if (node.filterKey && !node.children?.length) onOpenFilter(node.filterKey);
  }

  const inspected = hovered || activeRoot;
  const pctOfFull = tree.value > 0 ? ((inspected.value / tree.value) * 100).toFixed(1) : '100.0';

  return (
    <section class="flame-card">
      <div class="flame-header">
        <div>
          <h2>Token Flame Chart</h2>
          <span class="muted">Width = token volume · Click any bar to zoom &amp; inspect</span>
        </div>
        <div class="flame-controls">
          {lens === 'spend' && page.child_spend.length > 0 && (
            <label class="subagent-check">
              <input type="checkbox" checked={includeSubagents} onChange={e => setIncludeSubagents(e.currentTarget.checked)} />
              Include {page.child_spend.length} subagents
            </label>
          )}
          <div class="lens-switch">
            <button class={lens === 'spend' ? 'selected' : ''} disabled={!page.spend.requests && !page.turn_summaries.length} onClick={() => { onLens('spend'); setZoomNodeId(null); }}>
              Session Token Spend
            </button>
            <button class={lens === 'window' ? 'selected' : ''} onClick={() => { onLens('window'); setZoomNodeId(null); }}>
              Context Window Stack
            </button>
          </div>
        </div>
      </div>

      {breadcrumbs.length > 1 && (
        <div class="flame-breadcrumbs">
          <span class="muted">Zoom:</span>
          {breadcrumbs.map((crumb, idx) => (
            <span key={crumb.id}>
              {idx > 0 && <span class="muted"> › </span>}
              <button
                class={idx === breadcrumbs.length - 1 ? 'crumb active' : 'crumb'}
                onClick={() => {
                  setZoomNodeId(crumb.id === tree.id ? null : crumb.id);
                  onZoomTurn(crumb.turnGroup || null);
                }}
              >
                {crumb.shortLabel || crumb.label.split('·')[0].trim()}
              </button>
            </span>
          ))}
          <button class="reset-zoom" onClick={() => { setZoomNodeId(null); onZoomTurn(null); }}>Reset zoom ×</button>
        </div>
      )}

      <div class="flame-readout">
        <div class="readout-main">
          <strong>{inspected.label}</strong>
          <span class="badge">{pctOfFull}% of chart</span>
        </div>
        <div class="readout-sub">{inspected.subtitle}{inspected.detail ? ` · ${inspected.detail}` : ''}</div>
      </div>

      <div class="flame-rows" onMouseLeave={() => setHovered(null)}>
        {rows.map((row, rIdx) => (
          <div class="flame-row" key={rIdx}>
            {row.map(({ node, x, w }) => {
              const showFull = w > 18;
              const showShort = !showFull && w > 5.5;
              return (
                <button
                  key={node.id}
                  class={`flame-bar tone-${node.tone} ${hovered?.id === node.id ? 'hovered' : ''}`}
                  style={{ left: `${x}%`, width: `${w}%` }}
                  title={`${node.label}\n${node.subtitle}`}
                  onMouseEnter={() => setHovered(node)}
                  onFocus={() => setHovered(node)}
                  onClick={() => handleBarClick(node)}
                >
                  {showFull ? <span>{node.label}</span> : showShort ? <span>{node.shortLabel || node.label}</span> : null}
                </button>
              );
            })}
          </div>
        ))}
      </div>

      <div class="flame-legend">
        {lens === 'spend' ? (
          <>
            <span><i class="swatch tone-turn" />Turn</span>
            <span><i class="swatch tone-cached" />Carried / Cached prefix</span>
            <span><i class="swatch tone-fresh" />Fresh input added</span>
            <span><i class="swatch tone-output" />Model output</span>
            {page.child_spend.length > 0 && <span><i class="swatch tone-subagent" />Child subagent</span>}
          </>
        ) : (
          <>
            <span><i class="swatch tone-system" />System prompt &amp; schemas</span>
            <span><i class="swatch tone-skills" />Skill catalog &amp; reads</span>
            <span><i class="swatch tone-results" />Tool &amp; command results</span>
            <span><i class="swatch tone-tools" />Tool calls / arguments</span>
            <span><i class="swatch tone-messages" />Prompts &amp; messages</span>
          </>
        )}
      </div>
    </section>
  );
}

function HeroKpiStrip({ page }: { page: Page }) {
  const s = page.spend;
  const totalIn = s.input || 0;
  const totalOut = s.output || 0;
  const grandTotal = s.input != null || s.output != null ? totalIn + totalOut : null;
  const cached = s.cached || 0;
  const fresh = s.fresh_input != null ? s.fresh_input : Math.max(0, totalIn - cached);
  const cachePct = totalIn > 0 && s.cached != null ? ((cached / totalIn) * 100).toFixed(1) : null;
  const freshPct = totalIn > 0 && s.fresh_input != null ? ((fresh / totalIn) * 100).toFixed(1) : null;
  const winPct = s.peak_input != null && s.context_window ? Math.min(100, (s.peak_input / s.context_window) * 100) : null;
  const subagentTotal = page.child_spend.reduce((acc, c) => acc + (c.spend.input || 0) + (c.spend.output || 0), 0);

  const barDenom = cached + fresh + totalOut;

  return (
    <section class="hero-strip">
      <div class="kpi-grid">
        <div class="kpi-card">
          <small>Total Tokens Processed</small>
          <strong>{grandTotal != null ? number(grandTotal) : formatTokenLabel(page.known_text_tokens, page.estimated_text_tokens)}</strong>
          <span>
            {s.requests ? `${s.requests} model responses` : `${page.total} observable records`}
            {subagentTotal > 0 ? ` · +${compactNum(subagentTotal)} in ${page.child_spend.length} subagents` : ''}
          </span>
        </div>
        <div class="kpi-card tone-text-cached">
          <small>Carried Back &amp; Forth (Cached)</small>
          <strong>{number(s.cached)}</strong>
          <span>{cachePct != null ? `${cachePct}% of input reused from prior steps` : 'Provider cache breakdown unavailable'}</span>
        </div>
        <div class="kpi-card tone-text-fresh">
          <small>Fresh Input Added</small>
          <strong>{number(s.fresh_input)}</strong>
          <span>{freshPct != null ? `${freshPct}% newly sent prompts & tool data` : s.first_input != null ? `Req #1 started at ${number(s.first_input)}` : 'Uncached input delta'}</span>
        </div>
        <div class="kpi-card tone-text-output">
          <small>Output &amp; Peak Context Window</small>
          <strong>{number(s.output)} <span class="kpi-sub-strong">out</span></strong>
          <span>
            Peak window: {number(s.peak_input)}
            {s.context_window ? ` / ${compactNum(s.context_window)} (${winPct?.toFixed(1)}%)` : ''}
          </span>
        </div>
      </div>

      {barDenom > 0 && (
        <div class="carry-bar-wrap">
          <div class="carry-bar" title="Proportion of total processed tokens: Cached carry-over vs Fresh input vs Output">
            {cached > 0 && <div class="seg tone-cached" style={{ width: `${(cached / barDenom) * 100}%` }} />}
            {fresh > 0 && <div class="seg tone-fresh" style={{ width: `${(fresh / barDenom) * 100}%` }} />}
            {totalOut > 0 && <div class="seg tone-output" style={{ width: `${(totalOut / barDenom) * 100}%` }} />}
          </div>
          <div class="carry-caption">
            <span><strong>Why total input is large:</strong> Every request re-sends the growing conversation stack ({cachePct || '0'}% served from prompt cache).</span>
            {s.first_input != null && <span>Request #1 baseline overhead: <strong>{number(s.first_input)} tokens</strong></span>}
          </div>
        </div>
      )}
    </section>
  );
}

function SpendDiagnosticsGrid({
  page,
  sessionPath,
  branch,
  selectedCardId,
  onSelectCard,
  onJumpRequest,
  onOpenFilter,
}: {
  page: Page;
  sessionPath: string;
  branch?: string;
  selectedCardId: string | null;
  onSelectCard: (id: string | null) => void;
  onJumpRequest: (reqId: string, group: string) => void;
  onOpenFilter: (filter: string, targetScope?: string) => void;
}) {
  const maxCompTok = Math.max(1, ...page.composition.map(c => c.tokens ?? c.estimated_tokens ?? 0));
  return (
    <section class="diag-grid">
      <div class="diag-panel">
        <div class="panel-head">
          <h3>Biggest Context Window Jumps (+Δ)</h3>
          <span class="muted">Which requests expanded the context</span>
        </div>
        {!page.top_spikes.length && <p class="muted">Per-request input deltas are unavailable for this record.</p>}
        <div class="spike-list">
          {page.top_spikes.map(spike => (
            <button key={spike.id} class="spike-row" onClick={() => onJumpRequest(spike.id, spike.group)}>
              <div class="spike-top">
                <strong>{spike.group} · Req #{spike.request_index}</strong>
                <span class="delta-pill">+{number(spike.delta)} tok → {compactNum(spike.input)} window</span>
              </div>
              <div class="spike-drivers">{spike.drivers.join(' · ')}</div>
            </button>
          ))}
        </div>

        {page.child_spend.length > 0 && (
          <div class="subagent-ledger">
            <div class="panel-head">
              <h3>Spawned Subagent Token Spend</h3>
              <span class="muted">Separate child windows</span>
            </div>
            {page.child_spend.map(child => (
              <div key={child.id} class="subagent-row">
                <div>
                  <strong>⑂ {child.title}</strong>
                  <small>{child.turns} turns · {child.spend.requests} requests · Peak {compactNum(child.spend.peak_input)}</small>
                </div>
                <div class="subagent-nums">
                  <strong>{compactNum((child.spend.input || 0) + (child.spend.output || 0))} tok</strong>
                  <small>{compactNum(child.spend.cached)} cached · {compactNum(child.spend.output)} out</small>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      <div class="diag-panel">
        <div class="panel-head">
          <h3>Where Observable Context Lives</h3>
          <span class="muted">Ranked by local BPE token volume</span>
        </div>
        {!page.composition.length && <p class="muted">No observable text records in this session.</p>}
        <div class="comp-bars">
          {page.composition.filter(c => c.filter !== 'commands').map(comp => {
            const tok = comp.tokens ?? comp.estimated_tokens;
            const pct = tok != null ? Math.max(2, (tok / maxCompTok) * 100) : 0;
            return (
              <button key={comp.category} class="comp-bar-row" onClick={() => onOpenFilter(comp.filter)}>
                <div class="comp-bar-labels">
                  <span><strong>{comp.category}</strong> <small>({comp.items})</small></span>
                  <span>{comp.tokens != null ? `${number(comp.tokens)} tok` : comp.estimated_tokens != null ? `~${number(comp.estimated_tokens)} est. tok` : formatBytes(comp.bytes || 0)}</span>
                </div>
                <div class="comp-track"><div class="comp-fill" style={{ width: `${pct}%` }} /></div>
              </button>
            );
          })}
        </div>

        {page.top_items.length > 0 && (
          <div class="heavy-items">
            <div class="panel-head compact-head">
              <h4>Single Heaviest Items</h4>
              <span class="muted">Click to preview text</span>
            </div>
            {page.top_items.slice(0, 5).map(item => {
              const open = selectedCardId === item.id;
              return (
                <div key={item.id} class="heavy-item-wrap">
                  <button class={`heavy-item ${open ? 'active' : ''}`} onClick={() => onSelectCard(open ? null : item.id)}>
                    <span class={`badge type-${item.kind}`}>{kindName(item.kind)}</span>
                    <span class="heavy-title">{item.label}{item.preview ? ` — ${item.preview}` : ''}</span>
                    <strong class="heavy-tok">{item.estimated ? '~' : ''}{number(item.tokens)} tok</strong>
                  </button>
                  {open && <InlineSourcePreview sessionPath={sessionPath} branch={branch} cardId={item.id} />}
                </div>
              );
            })}
          </div>
        )}

        <div class="capability-pills">
          <button onClick={() => onOpenFilter('discovered_skills')}>Skills in catalog: <strong>{page.capabilities.discovered_skills}</strong></button>
          <button onClick={() => onOpenFilter('observed_skills')}>Skills activated: <strong>{page.capabilities.observed_skills}</strong></button>
          <button onClick={() => onOpenFilter('available_skills', 'Current harness inventory')}>Global/disk skills: <strong>{page.capabilities.available_skills}</strong></button>
          <button onClick={() => onOpenFilter('mcp_calls')}>MCP calls: <strong>{page.capabilities.observed_mcp}</strong></button>
        </div>
      </div>
    </section>
  );
}

function TurnBackAndForthList({
  page,
  sessionPath,
  branch,
  zoomTurn,
  highlightedReqId,
  onZoomTurn,
  onInspectRawTurn,
}: {
  page: Page;
  sessionPath: string;
  branch?: string;
  zoomTurn: string | null;
  highlightedReqId: string | null;
  onZoomTurn: (turn: string | null) => void;
  onInspectRawTurn: (turn: string) => void;
}) {
  const [openItemId, setOpenItemId] = useState<string | null>(null);
  const totalInput = page.spend.input || 0;
  const turns = zoomTurn ? page.turn_summaries.filter(t => t.group === zoomTurn) : page.turn_summaries;

  if (!turns.length) return null;

  return (
    <section class="turns-flow">
      <div class="flow-header">
        <div>
          <h2>Back-and-Forth Turn &amp; Request Flow {zoomTurn ? `(${zoomTurn})` : `(${turns.length} turns)`}</h2>
          <span class="muted">See what entered the context at each step and how much was carried over into the next model call</span>
        </div>
        {zoomTurn && <button onClick={() => onZoomTurn(null)}>Show all {page.turn_summaries.length} turns</button>}
      </div>

      {turns.map((turn, tIdx) => {
        const share = totalInput > 0 && turn.spend.input != null ? ((turn.spend.input / totalInput) * 100).toFixed(1) : null;
        const defaultExpandSteps = turns.length === 1 || tIdx === 0 || turn.steps.some(s => s.request.id === highlightedReqId);
        return (
          <article class="turn-flow-card" key={turn.group}>
            <div class="turn-top">
              <div>
                <div class="turn-heading-row">
                  <strong>{turn.group}</strong>
                  {share != null && <span class="badge spend-share">{share}% of session input</span>}
                  {turn.spend.input != null && <span class="badge">{compactNum(turn.spend.input)} in · {compactNum(turn.spend.cached)} cached · {compactNum(turn.spend.output)} out</span>}
                  {turn.spend.peak_input != null && <span class="badge">Peak {number(turn.spend.peak_input)}</span>}
                </div>
                <span class="muted">{turn.status || 'Observed'} · {formatTime(turn.started)} · {turn.spend.requests} responses · {turn.tools} tool calls{turn.mcp ? ` · ${turn.mcp} MCP` : ''}{turn.agents ? ` · ${turn.agents} subagents` : ''}</span>
              </div>
              <div class="turn-actions">
                {!zoomTurn && page.turn_summaries.length > 1 && <button onClick={() => onZoomTurn(turn.group)}>Zoom flame</button>}
                <button onClick={() => onInspectRawTurn(turn.group)}>Raw cards →</button>
              </div>
            </div>

            <div class="prompt-block">
              <span>USER PROMPT {turn.prompt_line ? `· line ${turn.prompt_line}` : ''}</span>
              <p>{turn.prompt || 'Explicit user prompt unavailable'}</p>
            </div>

            {turn.steps.length > 0 && (
              <details class="steps-details" open={defaultExpandSteps}>
                <summary>
                  Back-and-forth context loop ({turn.steps.length} model request{turn.steps.length === 1 ? '' : 's'}) — inspect carried vs newly added items
                </summary>
                <div class="steps-list">
                  {turn.steps.map(step => {
                    const r = step.request;
                    const delta = r.window_delta;
                    const isHighlighted = highlightedReqId === r.id;
                    const rawVisible = step.added_items.filter(i => i.kind !== 'command' || !step.added_items.some(o => o.kind === 'tool_call'));
                    const toolDefs = rawVisible.filter(i => i.kind === 'tool_definition');
                    const visibleItems = toolDefs.length > 2 ? rawVisible.filter(i => i.kind !== 'tool_definition') : rawVisible;
                    return (
                      <div key={r.id} id={`req-step-${r.id}`} class={`step-row ${isHighlighted ? 'highlighted' : ''}`}>
                        <div class="step-added">
                          <div class="step-label">
                            {r.carried_input != null && <span class="carried-tag">↪ {compactNum(r.carried_input)} carried over</span>}
                            <span>+ {rawVisible.length ? `${rawVisible.length} observed item${rawVisible.length === 1 ? '' : 's'} before call` : 'Request dispatch'}</span>
                          </div>
                          <div class="step-chips">
                            {toolDefs.length > 2 && <span class="badge">{toolDefs.length} tool schemas discovered</span>}
                            {visibleItems.map(item => {
                              const active = openItemId === item.id;
                              return (
                                <button
                                  key={item.id}
                                  class={`step-chip kind-chip-${item.kind} ${active ? 'active' : ''}`}
                                  onClick={() => setOpenItemId(active ? null : item.id)}
                                  title="Click to preview authorized source text"
                                >
                                  <strong>{kindName(item.kind)}:</strong> {item.label}
                                  {item.tokens != null && <span class="chip-tok">{item.estimated ? '~' : ''}{compactNum(item.tokens)}</span>}
                                </button>
                              );
                            })}
                          </div>
                          {visibleItems.some(i => i.id === openItemId) && openItemId && (
                            <InlineSourcePreview sessionPath={sessionPath} branch={branch} cardId={openItemId} />
                          )}
                        </div>
                        <div class="step-response">
                          <div class="resp-head">
                            <strong>Response #{step.index}</strong>
                            {delta != null && (
                              <span class={`resp-delta ${delta > 0 ? 'grow' : ''}`}>
                                {delta >= 0 ? `+${compactNum(delta)}` : compactNum(delta)} Δ
                              </span>
                            )}
                          </div>
                          <div class="resp-metrics">
                            <span>Window: <strong>{number(r.input)}</strong></span>
                            <span>Cached: <strong>{compactNum(r.cached)}</strong></span>
                            <span>Fresh: <strong>{compactNum(r.fresh_input)}</strong></span>
                            <span>Out: <strong>{number(r.output)}</strong></span>
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </details>
            )}

            {turn.answer && (
              <div class="answer-block">
                <span>ASSISTANT RESPONSE</span>
                <p>{turn.answer}</p>
              </div>
            )}
          </article>
        );
      })}
    </section>
  );
}

function StatRow({ stats, capabilities, filter, onFilter }: { stats: Stats; capabilities: Capabilities; filter: string; onFilter: (filter: string) => void }) {
  const categories: [keyof Stats, string][] = [['instructions', 'Instructions'], ['skills', 'Skills'], ['tool_calls', 'Tool calls'], ['agents', 'Agents'], ['turns', 'Turns']];
  const availableSkills = capabilities.available_skills;
  return <div class="stats">{categories.map(([key, label]) => {
    const metric = stats[key];
    const targetFilter = key === 'skills' && metric.count === 0 && availableSkills > 0 ? 'available_skills' : key;
    const active = filter === key || (key === 'skills' && ['available_skills', 'discovered_skills', 'observed_skills'].includes(filter));
    const note = key === 'skills'
      ? (capabilities.discovered_skills > 0 || capabilities.observed_skills > 0
          ? `${capabilities.discovered_skills} in catalog · ${capabilities.observed_skills} activated`
          : availableSkills > 0
            ? `${availableSkills} global/disk · catalog not logged`
            : 'No evidenced items')
      : (metric.unknown ? metric.unknown + ' unmapped/withheld' : metric.count ? 'Known records' : 'No evidenced items');
    return <button class={'stat ' + (active ? 'active' : '')} aria-pressed={active} onClick={() => onFilter(active ? '' : targetFilter)}>
      <span class="stat-label">{label}</span><strong>{number(metric.count)}</strong>
      <span class="stat-tokens">{formatTokenLabel(metric.known_tokens, metric.estimated_tokens)}</span>
      <small>{note}</small>
    </button>;
  })}</div>;
}

function UsageStrip({ usage }: { usage: NonNullable<Card['usage']> }) {
  return <div class="usage"><span>Input <strong>{number(usage.input)}</strong></span><span>Output <strong>{number(usage.output)}</strong></span><span>Cached <strong>{number(usage.cached)}</strong></span><small>{usage.scope}</small></div>;
}

function ContextCard({ card, session, branch, onJump, ancestry }: { card: Card; session: Session; branch?: string; onJump: (id: string) => void; ancestry: string[] }) {
  const [expanded, setExpanded] = useState(false);
  const [text, setText] = useState<string | null | undefined>();
  const [error, setError] = useState('');
  async function toggle() {
    const next = !expanded;
    setExpanded(next);
    if (next && text === undefined) {
      try { const result = await request<{ text: string | null }>({ operation: 'preview', path: session.path, branch, card: card.id }); setText(result.text); }
      catch (err) { setError(String(err)); setText(null); }
    }
  }
  const tokBadge = card.measurement?.tokens != null
    ? `${number(card.measurement.tokens)} text tokens`
    : card.measurement?.estimated_tokens != null
      ? `~${number(card.measurement.estimated_tokens)} est. tokens`
      : card.measurement?.characters != null
        ? `${number(card.measurement.characters)} chars`
        : 'Withheld / non-text';

  return <article class={'card kind-' + card.kind} id={'card-' + card.id}>
    <button class="card-header" aria-expanded={expanded} onClick={toggle}>
      <span class="chevron">{expanded ? '▾' : '▸'}</span>
      <span class={'badge type-' + card.kind}>{kindName(card.kind)}</span>
      <strong class="card-title">{card.label}</strong>
      <span class={'badge state-' + card.state}>{card.state.replaceAll('_', ' ')}</span>
      <span class="token-badge">{tokBadge}</span>
    </button>
    {!expanded && card.preview && <p class="preview">{card.preview}</p>}
    {card.status && <div class="card-source"><strong>{card.status}</strong></div>}
    {!!card.tool_references?.length && <div class="references"><small>Referenced by wrapper code</small>{card.tool_references.map(name => <span class="badge">{name.replaceAll('__', ' · ')}</span>)}</div>}
    <div class="card-source"><span title={card.source.path}>{card.source.path.split(/[\\/]/).pop()}{card.source.line ? ':' + card.source.line : ''}</span><span>{formatTime(card.timestamp)}</span></div>
    {card.usage && <UsageStrip usage={card.usage} />}
    {!!card.related.length && <div class="links">{card.related.map(id => <button onClick={() => onJump(id)}>↔ Related event</button>)}</div>}
    {expanded && <div class="details">
      <dl><div><dt>Source</dt><dd>{card.source.path}{card.source.line ? ':' + card.source.line : ''}{card.reference && <><br />{card.reference}</>}</dd></div>
        <div><dt>Scope</dt><dd>{card.scope}</dd></div>
        <div><dt>Reason</dt><dd>{['configured', 'available'].includes(card.state) ? 'Installed local capability; historical request inclusion unknown unless listed in session catalog' : card.kind === 'skill' && card.state === 'discovered' ? 'Skill descriptor injected into session <skills_instructions> catalog (considered by model; full SKILL.md body loaded only when activated)' : card.kind === 'skill' && card.state === 'observed' ? 'Observed SKILL.md read / activation during session turn' : 'Observed record in session trace'}</dd></div>
        <div><dt>Model / tokenizer</dt><dd>{card.model || 'Unknown'} · {card.measurement?.tokenizer || (card.measurement?.estimated_tokens != null ? 'o200k_base offline estimate' : 'Unknown')}</dd></div>
        <div><dt>Characters / bytes</dt><dd>{number(card.measurement?.characters)} / {number(card.measurement?.bytes)}</dd></div></dl>
      {error ? <div class="muted">{error}</div> : text === undefined ? <div class="muted">Loading source…</div> : text === null ? <div class="muted">Authorized text unavailable</div> : <pre>{text}</pre>}
    </div>}
    {card.spawn && <ChildBranch card={card} session={session} ancestry={ancestry} />}
  </article>;
}

function ChildBranch({ card, session, ancestry }: { card: Card; session: Session; ancestry: string[] }) {
  const [open, setOpen] = useState(false);
  const [capture, setCapture] = useState<Capture>();
  const [status, setStatus] = useState('');
  async function toggle() {
    const next = !open;
    setOpen(next);
    if (!next || capture || status) return;
    if (!card.child_id || ancestry.includes(card.child_id)) { setStatus('Child trace unavailable or unlinked'); return; }
    setStatus('Loading child evidence…');
    try {
      const data = await request<Capture & { unavailable?: boolean }>({ operation: 'child', path: session.path, child: card.child_id });
      if (data.unavailable) setStatus('Child trace unavailable in approved records');
      else { setCapture(data); setStatus(''); }
    } catch (err) { setStatus(String(err)); }
  }
  return <div class="child-branch">
    <button class="child-toggle" aria-expanded={open} onClick={toggle}>
      <span>{open ? '▾' : '▸'}</span><span class="branch-icon">⑂</span><strong>Subagent</strong>
      <span>{capture?.session.title || card.child_id || 'Unknown ID'}</span>
      {capture && <small>{capture.page.stats.turns.count} turns · {compactNum(capture.page.spend.input)} input tok</small>}
    </button>
    {open && (capture ? <InspectorView key={capture.branch || capture.session.id} capture={capture} nested ancestry={[...ancestry, card.child_id || 'unknown']} /> : <div class="muted child-status">{status}</div>)}
  </div>;
}

function InspectorView({ capture, nested = false, ancestry }: { capture: Capture; nested?: boolean; ancestry: string[] }) {
  const hasSpend = (capture.page.spend.requests > 0 || capture.page.turn_summaries.length > 0);
  const [page, setPage] = useState(capture.page);
  const [view, setView] = useState<'spend' | 'records'>(nested ? 'records' : 'spend');
  const [lens, setLens] = useState<'spend' | 'window'>(hasSpend ? 'spend' : 'window');
  const [zoomTurn, setZoomTurn] = useState<string | null>(null);
  const [highlightedReqId, setHighlightedReqId] = useState<string | null>(null);
  const [selectedCardId, setSelectedCardId] = useState<string | null>(null);
  const [metadata, setMetadata] = useState(false);
  const [scope, setScope] = useState('all');
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [rail, setRail] = useState(true);
  const sequence = useRef(0);

  useEffect(() => () => { sequence.current++; }, []);

  async function loadRecords(nextScope: string, nextFilter: string, offset = 0) {
    const id = ++sequence.current;
    setView('records'); setScope(nextScope); setFilter(nextFilter); setBusy(true); setError('');
    if (!offset && !nested) window.scrollTo({ top: 0 });
    try {
      const result = await request<Page>({ operation: 'page', path: capture.session.path, branch: capture.branch, scope: nextScope, filter: nextFilter, offset });
      if (id !== sequence.current) return;
      setPage(prev => offset ? { ...result, cards: [...prev.cards, ...result.cards] } : result);
    } catch (err) {
      if (id === sequence.current) setError(String(err));
    } finally {
      if (id === sequence.current) setBusy(false);
    }
  }

  function jumpToRequest(reqId: string, turnGroup?: string) {
    if (turnGroup) setZoomTurn(turnGroup);
    setHighlightedReqId(reqId);
    setTimeout(() => {
      const el = document.getElementById(`req-step-${reqId}`);
      if (el) el.scrollIntoView({ block: 'center', behavior: 'smooth' });
    }, 60);
  }

  function jumpToCard(cardId: string) {
    const element = document.getElementById('card-' + cardId);
    if (element && view === 'records') {
      element.scrollIntoView({ block: 'center', behavior: 'smooth' });
      element.classList.add('highlight');
      setTimeout(() => element.classList.remove('highlight'), 1600);
    } else {
      void loadRecords('all', 'id:' + cardId);
    }
  }

  return (
    <div class={'timeline ' + (nested ? 'nested' : '')}>
      <header class="top-header">
        {!nested && (
          <div class="session-heading">
            <div>
              <p class="eyebrow">CONTEXT UNFOLD · {capture.session.provider.replaceAll('_', ' ').toUpperCase()}</p>
              <h1>{capture.session.title}</h1>
            </div>
            <div class="header-badges">
              <span class="origin-badge">{originLabel(capture.session.origin)}</span>
              <span class="coverage">{capture.session.coverage}</span>
              <button class="meta-btn" onClick={() => setMetadata(!metadata)}>{metadata ? '▾ Hide paths' : '▸ Paths & info'}</button>
            </div>
          </div>
        )}
        {!nested && metadata && (
          <div class="location">
            <span>Record</span><span title={capture.session.path}>{capture.session.coverage === 'configured' ? 'Current configuration · no session record' : capture.session.path}</span>
            <span>Workspace</span><span title={capture.session.workspace || ''}>{capture.session.workspace || 'Unavailable in record'}</span>
            <span>Created</span><span>{capture.session.created_ms == null ? 'Unknown' : new Date(capture.session.created_ms).toLocaleString() + ' · ' + capture.session.created_source}</span>
          </div>
        )}
        {!nested && (
          <div class="nav-row">
            <div class="view-tabs">
              <button class={view === 'spend' ? 'selected' : ''} onClick={() => { setView('spend'); window.scrollTo({ top: 0 }); }}>
                Where Tokens Are Spent
              </button>
              <button class={view === 'records' ? 'selected' : ''} onClick={() => void loadRecords('all', '')}>
                Raw Evidence &amp; Skills ({capture.page.total})
              </button>
            </div>
            <label class="estimate-choice">
              Tokenizer
              <select value={capture.encoding || 'auto'} onChange={e => vscode.postMessage({ type: 'encoding', value: e.currentTarget.value })}>
                <option value="auto">Auto (+o200k est.)</option>
                <option value="o200k_base">o200k_base</option>
                <option value="cl100k_base">cl100k_base</option>
              </select>
            </label>
          </div>
        )}
      </header>

      {view === 'spend' && !nested && (
        <main class="spend-workspace">
          <HeroKpiStrip page={capture.page} />
          <TokenFlameChart
            page={capture.page}
            lens={lens}
            onLens={setLens}
            zoomTurn={zoomTurn}
            onZoomTurn={setZoomTurn}
            onSelectRequest={jumpToRequest}
            onSelectCard={id => setSelectedCardId(prev => prev === id ? null : id)}
            onOpenFilter={f => void loadRecords('all', f)}
          />
          <SpendDiagnosticsGrid
            page={capture.page}
            sessionPath={capture.session.path}
            branch={capture.branch}
            selectedCardId={selectedCardId}
            onSelectCard={setSelectedCardId}
            onJumpRequest={(reqId, grp) => jumpToRequest(reqId, grp)}
            onOpenFilter={(f, targetScope) => void loadRecords(targetScope || 'all', f)}
          />
          <TurnBackAndForthList
            page={capture.page}
            sessionPath={capture.session.path}
            branch={capture.branch}
            zoomTurn={zoomTurn}
            highlightedReqId={highlightedReqId}
            onZoomTurn={setZoomTurn}
            onInspectRawTurn={grp => void loadRecords(grp, '')}
          />
          {!!capture.diagnostics?.length && (
            <details class="diagnostics"><summary>Adapter notes ({capture.diagnostics.length})</summary><ul>{capture.diagnostics.map(item => <li>{item}</li>)}</ul></details>
          )}
        </main>
      )}

      {(view === 'records' || nested) && (
        <div class="records-workspace">
          <div class="records-toolbar-wrap">
            <StatRow stats={page.stats} capabilities={page.capabilities} filter={filter} onFilter={val => void loadRecords(scope, val)} />
            <div class="toolbar">
              <label>Scope <select value={scope} onChange={e => void loadRecords(e.currentTarget.value, filter)}>{page.scopes.map(item => <option value={item.id}>{item.title}</option>)}</select></label>
              {filter && <button onClick={() => void loadRecords(scope === 'Current harness inventory' && filter === 'available_skills' ? 'all' : scope, '')}>Clear {filter.startsWith('id:') ? 'selected item' : filter.replaceAll('_', ' ')} ×</button>}
              <span class="muted">{page.cards.length} / {page.total} records</span>
              {!nested && <button class="rail-toggle" onClick={() => setRail(!rail)}>{rail ? 'Hide skills / tools' : 'Show skills / tools'}</button>}
            </div>
          </div>

          <div class={'timeline-body ' + (rail && !nested ? 'with-rail' : '')}>
            <section class="sequence">
              {error && <p class="error">{error}</p>}
              {busy && !page.cards.length && <p class="muted">Loading evidence…</p>}
              {!page.cards.length && !busy && <p class="muted">No matching evidence in this scope.</p>}
              {page.cards.map((card, index) => (
                <div key={card.id}>
                  {(index === 0 || page.cards[index - 1].group !== card.group) && (
                    <h2 class="group-heading">
                      <span>{card.group}</span>
                      {page.turn_summaries.find(t => t.group === card.group)?.prompt && (
                        <span class="turn-heading-prompt">{page.turn_summaries.find(t => t.group === card.group)?.prompt}</span>
                      )}
                    </h2>
                  )}
                  {card.kind !== 'turn' && <ContextCard card={card} session={capture.session} branch={capture.branch} onJump={jumpToCard} ancestry={ancestry} />}
                </div>
              ))}
              {page.next != null && <button class="load-more" disabled={busy} onClick={() => void loadRecords(scope, filter, page.next!)}>{busy ? 'Loading…' : 'Load next records'}</button>}
            </section>
            {rail && !nested && (
              <aside class="rail">
                <h3>Skills &amp; tools</h3>
                {!page.rail.length && <p class="muted">No evidence in scope.</p>}
                {page.rail.map(item => (
                  <button class={filter === item.label ? 'rail-item active' : 'rail-item'} onClick={() => void loadRecords(scope, filter === item.label ? '' : item.label)}>
                    <span class="rail-name">{item.label}</span>
                    <small>{item.state} · {kindName(item.kind)} · {item.count}</small>
                  </button>
                ))}
              </aside>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function App() {
  const [capture, setCapture] = useState<Capture>();
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    const listener = (event: MessageEvent) => {
      const message = event.data;
      if (message.type === 'loading') { setCapture(undefined); setLoading(true); setError(''); }
      if (message.type === 'session') { setCapture(message.data); setLoading(false); setError(''); setRevision(v => v + 1); }
      if (message.type === 'error') { setCapture(undefined); setLoading(false); setError(message.error); }
    };
    window.addEventListener('message', listener);
    vscode.postMessage({ type: 'ready' });
    return () => window.removeEventListener('message', listener);
  }, []);
  if (error) return <div class="empty"><h1>Session unavailable</h1><p>{error}</p></div>;
  if (loading || !capture) return <div class="empty"><h1>Context Unfold</h1><p>Loading selected session evidence…</p></div>;
  return <InspectorView key={revision} capture={capture} ancestry={[capture.session.id]} />;
}

render(<App />, document.getElementById('app')!);
