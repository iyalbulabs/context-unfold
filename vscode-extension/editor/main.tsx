import { render } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import './style.css';

declare function acquireVsCodeApi(): { postMessage(message: unknown): void };
const vscode = acquireVsCodeApi();
type Measurement = { tokens: number | null; characters: number; bytes: number; tokenizer: string | null };
type Metric = { count: number; known_tokens: number | null; unknown: number };
type Stats = Record<'instructions' | 'skills' | 'tool_calls' | 'agents' | 'turns', Metric>;
type Session = { id: string; title: string; provider: string; path: string; workspace: string | null; coverage: string; created_ms: number | null; created_source: string };
type Card = { id: string; kind: string; label: string; state: string; source: { path: string; line: number | null }; reference: string | null; scope: string; timestamp: string | null; model: string | null; group: string; request: string | null; preview: string | null; measurement: Measurement | null; related: string[]; child_id: string | null; spawn: boolean; usage: { input: number | null; output: number | null; cached: number | null; scope: string } | null };
type Page = { cards: Card[]; stats: Stats; scopes: { id: string; title: string }[]; rail: { label: string; kind: string; state: string; count: number }[]; total: number; known_text_tokens: number | null; unknown_text_items: number; next: number | null };
type Capture = { session: Session; page: Page; diagnostics?: string[]; branch?: string };
const pending = new Map<number, { resolve: (data: any) => void; reject: (error: Error) => void; timer: number }>();
let requestId = 0;
window.addEventListener('message', event => {
  const message = event.data;
  if (message?.type !== 'response') return;
  const request = pending.get(message.id);
  if (!request) return;
  pending.delete(message.id);
  clearTimeout(request.timer);
  if (message.error) request.reject(new Error(message.error));
  else request.resolve(message.data);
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
const kindName = (kind: string) => ({ instruction: 'Instruction', skill: 'Skill', tool_definition: 'Tool configuration', tool_call: 'Tool call', tool_result: 'Tool result', message: 'Message', agent: 'Agent', request: 'Request', usage: 'Usage', compaction: 'Compaction', configuration: 'Configuration', memory: 'Memory', file: 'File', turn: 'Turn' } as Record<string, string>)[kind] || kind;
function formatTime(value: string | null) {
  if (!value) return 'Time unavailable';
  const date = /^\d{16,}$/.test(value) ? new Date(Number(BigInt(value) / 1000000n)) : new Date(value);
  return Number.isNaN(date.valueOf()) ? value : date.toLocaleString();
}

function StatRow({ stats, filter, onFilter }: { stats: Stats; filter: string; onFilter: (filter: string) => void }) {
  const categories: [keyof Stats, string][] = [['instructions', 'Instructions'], ['skills', 'Skills'], ['tool_calls', 'Tool calls'], ['agents', 'Agents'], ['turns', 'Turns']];
  return <div class="stats">{categories.map(([key, label]) => {
    const metric = stats[key];
    return <button class={'stat ' + (filter === key ? 'active' : '')} aria-pressed={filter === key} onClick={() => onFilter(filter === key ? '' : key)}>
      <span class="stat-label">{label}</span><strong>{number(metric.count)}</strong>
      <span class="stat-tokens">{number(metric.known_tokens)} known text tokens</span>
      <small>{metric.unknown ? metric.unknown + ' unknown' : metric.count ? 'Known records' : 'No evidenced items'}</small>
    </button>;
  })}</div>;
}

function Usage({ usage }: { usage: NonNullable<Card['usage']> }) {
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
      catch (error) { setError(String(error)); setText(null); }
    }
  }
  return <article class={'card kind-' + card.kind} id={'card-' + card.id}>
    <button class="card-header" aria-expanded={expanded} onClick={toggle}>
      <span class="chevron">{expanded ? '▾' : '▸'}</span>
      <span class={'badge type-' + card.kind}>{kindName(card.kind)}</span>
      <strong class="card-title">{card.label}</strong>
      <span class={'badge state-' + card.state}>{card.state.replaceAll('_', ' ')}</span>
      <span class="token-badge">{number(card.measurement?.tokens)} tokens</span>
    </button>
    {!expanded && card.preview && <p class="preview">{card.preview}</p>}
    <div class="card-source"><span title={card.source.path}>{card.source.path.split(/[\\/]/).pop()}{card.source.line ? ':' + card.source.line : ''}</span><span>{formatTime(card.timestamp)}</span></div>
    {card.usage && <Usage usage={card.usage}/>}
    {!!card.related.length && <div class="links">{card.related.map(id => <button onClick={() => onJump(id)}>↔ Related event</button>)}</div>}
    {expanded && <div class="details">
      <dl><div><dt>Source</dt><dd>{card.source.path}{card.source.line ? ':' + card.source.line : ''}{card.reference && <><br/>{card.reference}</>}</dd></div>
      <div><dt>Scope</dt><dd>{card.scope}</dd></div><div><dt>Reason</dt><dd>{card.state === 'configured' ? 'Current configuration source; request inclusion unknown' : 'Observed record; loading trigger and request inclusion unknown unless explicitly evidenced'}</dd></div>
      <div><dt>Model / tokenizer</dt><dd>{card.model || 'Unknown'} · {card.measurement?.tokenizer || 'Unknown'}</dd></div>
      <div><dt>Characters / bytes</dt><dd>{number(card.measurement?.characters)} / {number(card.measurement?.bytes)}</dd></div></dl>
      {error ? <div class="muted">{error}</div> : text === undefined ? <div class="muted">Loading source…</div> : text === null ? <div class="muted">Authorized text unavailable</div> : <pre>{text}</pre>}
    </div>}
    {card.spawn && <ChildBranch card={card} session={session} ancestry={ancestry}/>}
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
    } catch (error) { setStatus(String(error)); }
  }
  return <div class="child-branch">
    <button class="child-toggle" aria-expanded={open} onClick={toggle}><span>{open ? '▾' : '▸'}</span><span class="branch-icon">⑂</span><strong>Subagent</strong><span>{capture?.session.title || card.child_id || 'Unknown ID'}</span>{capture && <small>{capture.page.stats.turns.count} turns · {number(capture.page.known_text_tokens)} known text tokens</small>}</button>
    {open && (capture ? <Timeline key={capture.branch || capture.session.id} capture={capture} nested ancestry={[...ancestry, card.child_id || 'unknown']}/> : <div class="muted child-status">{status}</div>)}
  </div>;
}

function Timeline({ capture, nested = false, ancestry }: { capture: Capture; nested?: boolean; ancestry: string[] }) {
  const [page, setPage] = useState(capture.page);
  const [scope, setScope] = useState('all');
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [rail, setRail] = useState(true);
  const sequence = useRef(0);
  useEffect(() => () => { sequence.current++; }, []);
  async function load(nextScope: string, nextFilter: string, offset = 0) {
    const id = ++sequence.current;
    setScope(nextScope); setFilter(nextFilter); setBusy(true); setError('');
    try {
      const result = await request<Page>({ operation: 'page', path: capture.session.path, branch: capture.branch, scope: nextScope, filter: nextFilter, offset });
      if (id !== sequence.current) return;
      setPage(previous => offset ? { ...result, cards: [...previous.cards, ...result.cards] } : result);
    } catch (error) { if (id === sequence.current) setError(String(error)); }
    finally { if (id === sequence.current) setBusy(false); }
  }
  function jump(id: string) {
    const element = document.getElementById('card-' + id);
    if (element) { element.scrollIntoView({ block: 'center', behavior: 'smooth' }); element.classList.add('highlight'); setTimeout(() => element.classList.remove('highlight'), 1600); }
    else void load('all', 'id:' + id);
  }
  return <div class={'timeline ' + (nested ? 'nested' : '')}>
    <div class="sticky">
      {!nested && <div class="session-heading"><div><p class="eyebrow">CONTEXT UNFOLD / {capture.session.provider.toUpperCase()}</p><h1>{capture.session.title}</h1></div><span class="coverage">{capture.session.coverage} coverage</span></div>}
      {!nested && <div class="location"><span>Record</span><span title={capture.session.path}>{capture.session.coverage === "configured" ? "Current configuration · no session record" : capture.session.path}</span><span>Workspace</span><span title={capture.session.workspace || ''}>{capture.session.workspace || 'Unavailable in record'}</span><span>Created</span><span>{capture.session.created_ms == null ? "Unknown" : new Date(capture.session.created_ms).toLocaleString() + " · " + capture.session.created_source}</span></div>}
      <StatRow stats={page.stats} filter={filter} onFilter={value => void load(scope, value)}/>
      <div class="toolbar"><label>Scope <select value={scope} onChange={event => void load(event.currentTarget.value, filter)}>{page.scopes.map(item => <option value={item.id}>{item.title}</option>)}</select></label>
        {filter && <button onClick={() => void load(scope, '')}>Clear {filter.startsWith('id:') ? 'related event' : filter.replaceAll('_', ' ')} ×</button>}
        <span class="muted">{page.cards.length} / {page.total} records</span>
        {!nested && <button class="rail-toggle" onClick={() => setRail(!rail)}>{rail ? 'Hide skills / tools' : 'Show skills / tools'}</button>}
      </div>
    </div>
    <div class={'timeline-body ' + (rail && !nested ? 'with-rail' : '')}>
      <section class="sequence">
        {error && <p class="error">{error}</p>}
        {busy && !page.cards.length && <p class="muted">Loading evidence…</p>}
        {!page.cards.length && !busy && <p class="muted">No matching evidence in this scope.</p>}
        {page.cards.map((card, index) => <div key={card.id}>
          {(index === 0 || page.cards[index-1].group !== card.group) && <h2 class="group-heading"><span>{card.group}</span></h2>}
          {card.kind !== 'turn' && <ContextCard card={card} session={capture.session} branch={capture.branch} onJump={jump} ancestry={ancestry}/>}
        </div>)}
        {page.next != null && <button class="load-more" disabled={busy} onClick={() => void load(scope, filter, page.next!)}>{busy ? 'Loading…' : 'Load next records'}</button>}
        {!!capture.diagnostics?.length && <details class="diagnostics"><summary>Capture diagnostics ({capture.diagnostics.length})</summary><ul>{capture.diagnostics.map(item => <li>{item}</li>)}</ul></details>}
      </section>
      {rail && !nested && <aside class="rail"><h3>Skills & tools</h3>
        {!page.rail.length && <p class="muted">No evidence in scope.</p>}
        {page.rail.map(item => <button class={filter === item.label ? 'rail-item active' : 'rail-item'} onClick={() => void load(scope, filter === item.label ? '' : item.label)}><span class="rail-name">{item.label}</span><small>{item.state} · {kindName(item.kind)} · {item.count}</small></button>)}
      </aside>}
    </div>
  </div>;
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
      if (message.type === 'session') { setCapture(message.data); setLoading(false); setError(''); setRevision(value => value + 1); }
      if (message.type === 'error') { setCapture(undefined); setLoading(false); setError(message.error); }
    };
    window.addEventListener('message', listener);
    vscode.postMessage({ type: 'ready' });
    return () => window.removeEventListener('message', listener);
  }, []);
  if (error) return <div class="empty"><h1>Session unavailable</h1><p>{error}</p></div>;
  if (loading || !capture) return <div class="empty"><h1>Context Unfold</h1><p>Loading selected session evidence…</p></div>;
  return <Timeline key={revision} capture={capture} ancestry={[capture.session.id]}/>;
}
render(<App/>, document.getElementById('app')!);
