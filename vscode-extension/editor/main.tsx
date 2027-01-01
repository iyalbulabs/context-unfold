import { render } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import './style.css';

declare function acquireVsCodeApi(): { postMessage(message: unknown): void };
const vscode = acquireVsCodeApi();
type Measurement = { tokens: number | null; characters: number; bytes: number; tokenizer: string | null };
type Metric = { count: number; known_tokens: number | null; unknown: number };
type Stats = Record<'instructions' | 'skills' | 'tool_calls' | 'agents' | 'turns', Metric>;
type Session = { id: string; title: string; provider: string; path: string; workspace: string | null; coverage: string; created_ms: number | null; created_source: string; origin: string };
type Card = { id: string; kind: string; label: string; state: string; source: { path: string; line: number | null }; reference: string | null; scope: string; timestamp: string | null; model: string | null; group: string; request: string | null; preview: string | null; measurement: Measurement | null; related: string[]; child_id: string | null; spawn: boolean; usage: { input: number | null; output: number | null; cached: number | null; scope: string } | null; status: string | null; ended: string | null; context_window: number | null; tool_references: string[] };
type Spend = {requests:number;input:number|null;cached:number|null;fresh_input:number|null;output:number|null;peak_input:number|null;context_window:number|null;legacy_observations:number};
type RequestSummary = {id:string;line:number|null;timestamp:string|null;model:string|null;input:number|null;cached:number|null;fresh_input:number|null;output:number|null};
type TurnSummary = {group:string;prompt:string|null;prompt_line:number|null;answer:string|null;started:string|null;ended:string|null;status:string|null;context_window:number|null;records:number;tools:number;commands:number;mcp:number;mcp_references:number;agents:number;spend:Spend;requests:RequestSummary[]};
type Capabilities = {configured_instructions:number;available_skills:number;discovered_skills:number;observed_skills:number;discovered_tools:number;configured_mcp:number;observed_mcp:number;mcp_references:number;executed_commands:number;agent_branches:number};
type Composition = {category:string;items:number;characters:number;bytes:number;tokens:number|null;unknown:number};
type Page = { cards: Card[]; stats: Stats; scopes: { id: string; title: string }[]; rail: { label: string; kind: string; state: string; count: number }[]; total: number; known_text_tokens: number | null; unknown_text_items: number; spend:Spend;turn_summaries:TurnSummary[];capabilities:Capabilities;composition:Composition[]; next: number | null };
type Capture = { session: Session; page: Page; diagnostics?: string[]; branch?: string; encoding?:string|null };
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
const formatBytes = (bytes: number) => bytes >= 1024 * 1024 ? (bytes / (1024 * 1024)).toFixed(1) + ' MB' : bytes >= 1024 ? (bytes / 1024).toFixed(1) + ' KB' : bytes + ' B';
const originLabel=(origin:string)=>({user:'User session',guardian_review:'Guardian review',subagent:'Subagent session',top_level:'Top-level session',chat:'Saved chat',imported:'Imported',unknown:'Origin unknown'} as Record<string,string>)[origin]||'Origin unknown';
const kindName = (kind: string) => ({ instruction: 'Instruction', skill: 'Skill', tool_definition: 'Tool configuration', tool_call: 'Tool call', tool_result: 'Tool result', message: 'Message', user_prompt:'User prompt', assistant_message:'Assistant', assistant_answer:'Answer', command:'Command execution', mcp_call:'MCP invocation', agent: 'Agent', request: 'Request', usage: 'Usage', compaction: 'Compaction', configuration: 'Configuration', memory: 'Memory', file: 'File', turn: 'Turn' } as Record<string, string>)[kind] || kind;
function formatTime(value: string | null) {
  if (!value) return 'Time unavailable';
  const date = /^\d{16,}$/.test(value) ? new Date(Number(BigInt(value) / 1000000n)) : new Date(value);
  return Number.isNaN(date.valueOf()) ? value : date.toLocaleString();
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
          ? `${capabilities.discovered_skills} in session catalog · ${capabilities.observed_skills} activated`
          : availableSkills > 0
            ? `${availableSkills} installed globally · catalog not logged`
            : 'No evidenced items')
      : (metric.unknown ? metric.unknown + ' unknown' : metric.count ? 'Known records' : 'No evidenced items');
    return <button class={'stat ' + (active ? 'active' : '')} aria-pressed={active} onClick={() => onFilter(active ? '' : targetFilter)}>
      <span class="stat-label">{label}</span><strong>{number(metric.count)}</strong>
      <span class="stat-tokens">{number(metric.known_tokens)} known text tokens</span>
      <small>{note}</small>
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
      <span class="token-badge">{card.measurement?.tokens != null ? number(card.measurement.tokens)+' text tokens' : card.measurement?.characters != null ? number(card.measurement.characters)+' chars' : 'Text tokens unknown'}</span>
    </button>
    {!expanded && card.preview && <p class="preview">{card.preview}</p>}
    {card.status && <div class="card-source"><strong>{card.status}</strong></div>}
    {!!card.tool_references?.length && <div class="references"><small>Referenced by wrapper code (execution not established)</small>{card.tool_references.map(name=><span class="badge">{name.replaceAll("__"," · ")}</span>)}</div>}
    <div class="card-source"><span title={card.source.path}>{card.source.path.split(/[\\/]/).pop()}{card.source.line ? ':' + card.source.line : ''}</span><span>{formatTime(card.timestamp)}</span></div>
    {card.usage && <Usage usage={card.usage}/>}
    {!!card.related.length && <div class="links">{card.related.map(id => <button onClick={() => onJump(id)}>↔ Related event</button>)}</div>}
    {expanded && <div class="details">
      <dl><div><dt>Source</dt><dd>{card.source.path}{card.source.line ? ':' + card.source.line : ''}{card.reference && <><br/>{card.reference}</>}</dd></div>
      <div><dt>Scope</dt><dd>{card.scope}</dd></div><div><dt>Reason</dt><dd>{['configured','available'].includes(card.state) ? 'Installed local capability; historical request inclusion unknown unless listed in session catalog' : card.kind === 'skill' && card.state === 'discovered' ? 'Skill descriptor injected into session <skills_instructions> catalog (considered by model; full SKILL.md body loaded only when activated)' : card.kind === 'skill' && card.state === 'observed' ? 'Observed SKILL.md read / activation during session turn' : 'Observed record; loading trigger and request inclusion unknown unless explicitly evidenced'}</dd></div>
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

function SpendStrip({spend,compact=false}:{spend:Spend;compact?:boolean}) {
  return <div class={'spend-strip '+(compact?'compact':'')}>
    <div class="spend-cell"><small>Model responses</small><strong>{spend.requests || '—'}</strong></div>
    <div class="spend-cell"><small>Input processed</small><strong>{number(spend.input)}</strong></div>
    <div class="spend-cell fresh"><small>Fresh input</small><strong>{number(spend.fresh_input)}</strong></div>
    <div class="spend-cell cached"><small>Cached input</small><strong>{number(spend.cached)}</strong></div>
    <div class="spend-cell output"><small>Output generated</small><strong>{number(spend.output)}</strong></div>
  </div>;
}
function WindowCapacity({spend}:{spend:Spend}) {
  const peak=spend.peak_input;
  const capacity=spend.context_window;
  const percent=peak!=null&&capacity?Math.min(100,peak/capacity*100):null;
  const cacheRate=spend.input&&spend.cached!=null?Math.min(100,spend.cached/spend.input*100):null;
  return <div class="window-capacity">
    <div><strong>Peak single-request input</strong><span>{number(peak)}{capacity? ' / '+number(capacity)+' capacity':''}{percent!=null?' · '+percent.toFixed(1)+'%':''}{cacheRate!=null?' · '+cacheRate.toFixed(1)+'% cached prefix':''}</span></div>
    {percent!=null&&<progress class="capacity-track" value={peak!} max={capacity!}/>}
    <small>Context capacity applies to one model request. Cached input is a reused subset of input, while input processed sums all {spend.requests||'recorded'} responses.</small>
  </div>;
}
function RequestTable({requests,onJump}:{requests:RequestSummary[];onJump:(id:string)=>void}){
  if(!requests.length)return <p class="muted">Individual model-response usage records are unavailable.</p>;
  return <div class="request-table-wrap"><table class="request-table"><thead><tr><th>Response</th><th>Input window</th><th>Window Δ</th><th>Fresh</th><th>Cached</th><th>Output</th><th>Evidence</th></tr></thead><tbody>
    {requests.map((request,index)=>{
      const prev = index > 0 ? requests[index - 1].input : null;
      const delta = prev != null && request.input != null ? request.input - prev : null;
      const deltaText = delta == null ? '—' : (delta >= 0 ? '+' : '') + delta.toLocaleString();
      return <tr><td>#{index+1}<small>{request.model||'Unknown model'}</small></td><td>{number(request.input)}</td><td class={delta!=null&&delta>0?'delta-grow':''}>{deltaText}</td><td>{number(request.fresh_input)}</td><td>{number(request.cached)}</td><td>{number(request.output)}</td><td><button onClick={()=>onJump(request.id)}>{request.line?'Line '+request.line:'Span'} ↗</button></td></tr>;
    })}
  </tbody></table></div>;
}
function TurnOverview({page,onTurn,onJump}:{page:Page;onTurn:(group:string)=>void;onJump:(id:string)=>void}){
  const totalInput = page.spend.input;
  return <section class="overview">
    <div class="overview-title"><h2>Where tokens were processed</h2><span class="muted">Provider-reported response usage</span></div>
    <SpendStrip spend={page.spend}/>
    <WindowCapacity spend={page.spend}/>
    {!!page.spend.legacy_observations&&<p class="muted">{page.spend.legacy_observations} legacy usage observations are available in the timeline; cumulative snapshots are not added again.</p>}
    <div class="overview-title turn-list-title"><h2>Conversation turns ({page.turn_summaries.length})</h2><span class="muted">1. User prompt → 2. Agent loop & token spend → 3. Assistant response</span></div>
    <p class="muted turn-explainer">Each turn begins when a user submits a prompt, runs one or more model requests interleaved with tool/MCP/subagent executions, and ends when the assistant finishes responding.</p>
    {!page.turn_summaries.length&&<p class="muted">No explicit turn boundaries found in this record. Open Event timeline to inspect the available evidence.</p>}
    {page.turn_summaries.map(turn=>{
      const share = totalInput && turn.spend.input != null ? (turn.spend.input / totalInput * 100) : null;
      return <article class="turn-overview" key={turn.group}>
        <div class="turn-top">
          <div>
            <div class="turn-heading-row">
              <strong>{turn.group}</strong>
              {share != null && <span class="badge spend-share">{share.toFixed(1)}% of session input</span>}
              {turn.spend.peak_input != null && <span class="badge">Peak window {number(turn.spend.peak_input)}{turn.context_window ? ' / ' + number(turn.context_window) : ''}</span>}
            </div>
            <span class="muted">{turn.status||'Status unknown'} · {formatTime(turn.started)}</span>
          </div>
          <button class="primary-button" onClick={()=>onTurn(turn.group)}>Inspect turn →</button>
        </div>
        <div class="prompt-block"><span>1. USER PROMPT {turn.prompt_line?'· line '+turn.prompt_line:''}</span><p>{turn.prompt||'Explicit user prompt unavailable'}</p></div>
        <div class="loop-label">2. AGENT LOOP &amp; TOKEN SPEND</div>
        <SpendStrip spend={turn.spend} compact/>
        <div class="turn-work">
          <span>{turn.spend.requests} model response{turn.spend.requests === 1 ? '' : 's'}</span>
          <span>{turn.tools} tool call{turn.tools === 1 ? '' : 's'}</span>
          {turn.commands > 0 && <span>{turn.commands} observed command{turn.commands === 1 ? '' : 's'}</span>}
          <span>{turn.mcp} observed MCP call{turn.mcp === 1 ? '' : 's'}</span>
          {turn.mcp_references > 0 && <span>{turn.mcp_references} wrapper MCP ref{turn.mcp_references === 1 ? '' : 's'}</span>}
          <span>{turn.agents} child agent{turn.agents === 1 ? '' : 's'}</span>
        </div>
        {turn.answer&&<div class="answer-block"><span>3. LAST OBSERVED ASSISTANT RESPONSE</span><p>{turn.answer}</p></div>}
        <details class="request-detail"><summary>{turn.requests.length} reported model response{turn.requests.length === 1 ? '' : 's'} · inspect per-request context growth</summary><RequestTable requests={turn.requests} onJump={onJump}/></details>
      </article>;
    })}
  </section>;
}
function ContextComposition({page,scope,encoding,onScope,onFilter,onEstimate}:{page:Page;scope:string;encoding?:string|null;onScope:(scope:string)=>void;onFilter:(filter:string,targetScope?:string)=>void;onEstimate:()=>void}){
  const c=page.capabilities;
  const hasChars = page.composition.some(item => item.characters > 0);
  const needsTokenizer = page.known_text_tokens == null && hasChars;
  const categories:[string,string,number,string?][]=[
    ['discovered_skills','Skills in session catalog (considered)',c.discovered_skills],
    ['observed_skills','Observed skill activations (SKILL.md read)',c.observed_skills],
    ['available_skills','Installed global & plugin skills on disk',c.available_skills,'Current harness inventory'],
    ['instructions','Current configured instructions',c.configured_instructions],
    ['mcp_calls','Observed MCP invocations',c.observed_mcp],
    ['commands','Observed command executions',c.executed_commands],
    ['agents','Observed child branches',c.agent_branches],
  ];
  return <section class="overview">
    <div class="overview-title"><h2>What makes up the context window</h2><label>Scope <select value={scope} onChange={event=>onScope(event.currentTarget.value)}>{page.scopes.map(item=><option value={item.id}>{item.title}</option>)}</select></label></div>
    <p class="muted">Every model request packs system &amp; developer instructions, tool/MCP schemas, skill descriptors, conversation history, and accumulated tool outputs into a single input context window. Provider traces report the exact request total while withholding protected system prompts and raw schemas.</p>
    <SpendStrip spend={page.spend}/>
    <WindowCapacity spend={page.spend}/>
    {needsTokenizer && <div class="tokenizer-callout">
      <div><strong>Model tokenizer mapping unknown</strong><span>Exact character &amp; UTF-8 byte volumes are shown below. Enable an offline BPE tokenizer to estimate local text tokens.</span></div>
      <button class="primary-button" onClick={onEstimate}>Estimate with o200k_base</button>
    </div>}
    <h2 class="section-heading">Observable historical context items {encoding ? `(tokenized with ${encoding})` : ''}</h2>
    {!page.composition.length&&<p class="muted">The selected scope has no item-level context capture. Inspect the reported usage or surrounding turn.</p>}
    {!!page.composition.length&&<div class="request-table-wrap"><table class="request-table"><thead><tr><th>Context component</th><th>Records</th><th>Characters / UTF-8</th><th>Local text tokens</th><th>Body withheld / unmeasured</th></tr></thead><tbody>{page.composition.map(item=><tr><td><strong>{item.category}</strong></td><td>{item.items}</td><td>{item.characters ? `${number(item.characters)} chars · ${formatBytes(item.bytes)}` : 'Body withheld'}</td><td>{number(item.tokens)}</td><td>{item.unknown}</td></tr>)}</tbody></table></div>}
    <p class="muted">Local text measurements cover observable records only and remain separate from provider-reported input (which also includes withheld base instructions, skill catalog headers, tool JSON schemas, and message framing).</p>
    <h2 class="section-heading">Harness capabilities &amp; observed invocations</h2>
    <div class="capability-grid">{categories.map(([filter,label,count,targetScope])=><button onClick={()=>onFilter(filter,targetScope)}><small>{label}</small><strong>{count}</strong></button>)}
      <button onClick={()=>onFilter('tool_definition', c.configured_mcp && scope === 'all' ? 'Current harness inventory' : undefined)}><small>Configured / cached MCP declarations</small><strong>{c.configured_mcp}</strong></button>
      <div><small>Discovered tool definitions</small><strong>{c.discovered_tools}</strong></div>
      <div><small>Distinct MCP references in wrapper code</small><strong>{c.mcp_references}</strong></div>
    </div>
    <p class="muted">Agents use two-stage progressive disclosure for skills: all {c.discovered_skills || 'enabled'} catalog skill descriptors (names, triggers, and SKILL.md paths) are sent in the developer prompt so the model considers them on every turn, while full SKILL.md bodies ({c.observed_skills} activated in this scope) are read only when a prompt matches a skill trigger. Installed on disk: {c.available_skills} skills, {c.configured_mcp} MCP declarations.</p>
  </section>;
}

function Timeline({ capture, nested = false, ancestry }: { capture: Capture; nested?: boolean; ancestry: string[] }) {
  const [page, setPage] = useState(capture.page);
  const [mode,setMode]=useState<'overview'|'events'|'context'>(nested?'events':'overview');
  const [metadata,setMetadata]=useState(false);
  const [scope, setScope] = useState('all');
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [rail, setRail] = useState(true);
  const sequence = useRef(0);
  useEffect(() => () => { sequence.current++; }, []);
  async function load(nextScope: string, nextFilter: string, offset = 0, nextMode:'events'|'context'='events') {
    const id = ++sequence.current;
    setMode(nextMode); setScope(nextScope); setFilter(nextFilter); setBusy(true); setError('');
    if(!offset&&!nested) window.scrollTo({top:0});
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
      {!nested && <div class="session-heading"><div><p class="eyebrow">CONTEXT UNFOLD / {capture.session.provider.toUpperCase()}</p><h1>{capture.session.title}</h1></div><div class="header-badges"><span class="origin-badge">{originLabel(capture.session.origin)}</span><span class="coverage">{capture.session.coverage} coverage</span></div></div>}
      {!nested && <button class="metadata-toggle" onClick={()=>setMetadata(!metadata)}>{metadata?"▾":"▸"} Session source & workspace</button>}
      {!nested && metadata && <div class="location"><span>Record</span><span title={capture.session.path}>{capture.session.coverage === "configured" ? "Current configuration · no session record" : capture.session.path}</span><span>Workspace</span><span title={capture.session.workspace || ''}>{capture.session.workspace || 'Unavailable in record'}</span><span>Created</span><span>{capture.session.created_ms == null ? "Unknown" : new Date(capture.session.created_ms).toLocaleString() + " · " + capture.session.created_source}</span></div>}
      {!nested && <div class="view-tabs">
        <button class={mode==='overview'?'selected':''} onClick={()=>{setMode('overview');window.scrollTo({top:0});}}>Turn overview</button>
        <button class={mode==='events'?'selected':''} onClick={()=>void load('all','')}>Event timeline</button>
        <button class={mode==='context'?'selected':''} onClick={()=>void load(scope,'',0,'context')}>Context window</button>
        <label class="estimate-choice">Text tokenizer <select value={capture.encoding||'auto'} onChange={event=>vscode.postMessage({type:'encoding',value:event.currentTarget.value})}>
          <option value="auto">Auto / known model</option><option value="o200k_base">o200k estimate</option><option value="cl100k_base">cl100k estimate</option>
        </select></label>
      </div>}
      {mode==='events'&&<><StatRow stats={page.stats} capabilities={page.capabilities} filter={filter} onFilter={value=>void load(scope,value)}/>
      <div class="toolbar"><label>Scope <select value={scope} onChange={event=>void load(event.currentTarget.value,filter)}>{page.scopes.map(item=><option value={item.id}>{item.title}</option>)}</select></label>
        {filter&&<button onClick={()=>void load(scope==='Current harness inventory'&&filter==='available_skills'?'all':scope,'')}>Clear {filter.startsWith('id:')?'related event':filter.replaceAll('_',' ')} ×</button>}
        <span class="muted">{page.cards.length} / {page.total} records</span>
        {!nested&&<button class="rail-toggle" onClick={()=>setRail(!rail)}>{rail?'Hide skills / tools':'Show skills / tools'}</button>}
        {capture.encoding&&<span class="muted">Local estimates using {capture.encoding}</span>}
      </div></>}
    </div>
    {mode==='overview'&&<TurnOverview page={capture.page} onTurn={group=>void load(group,'')} onJump={id=>void load('all','id:'+id)}/>}
    {mode==='context'&&<ContextComposition page={page} scope={scope} encoding={capture.encoding} onScope={value=>void load(value,'',0,'context')} onFilter={(nextFilter,targetScope)=>void load(targetScope||scope,nextFilter)} onEstimate={()=>vscode.postMessage({type:'encoding',value:'o200k_base'})}/>}
    {mode==='events'&&<div class={'timeline-body ' + (rail && !nested ? 'with-rail' : '')}>
      <section class="sequence">
        {error && <p class="error">{error}</p>}
        {busy && !page.cards.length && <p class="muted">Loading evidence…</p>}
        {!page.cards.length && !busy && <p class="muted">No matching evidence in this scope.</p>}
        {page.cards.map((card, index) => <div key={card.id}>
          {(index === 0 || page.cards[index-1].group !== card.group) && <h2 class="group-heading"><span>{card.group}</span>{page.turn_summaries.find(turn=>turn.group===card.group)?.prompt && <span class="turn-heading-prompt">{page.turn_summaries.find(turn=>turn.group===card.group)?.prompt}</span>}</h2>}
          {card.kind !== 'turn' && <ContextCard card={card} session={capture.session} branch={capture.branch} onJump={jump} ancestry={ancestry}/>}
        </div>)}
        {page.next != null && <button class="load-more" disabled={busy} onClick={() => void load(scope, filter, page.next!)}>{busy ? 'Loading…' : 'Load next records'}</button>}
        {!!capture.diagnostics?.length && <details class="diagnostics"><summary>Capture diagnostics ({capture.diagnostics.length})</summary><ul>{capture.diagnostics.map(item => <li>{item}</li>)}</ul></details>}
      </section>
      {rail && !nested && <aside class="rail"><h3>Skills & tools</h3>
        {!page.rail.length && <p class="muted">No evidence in scope.</p>}
        {page.rail.map(item => <button class={filter === item.label ? 'rail-item active' : 'rail-item'} onClick={() => void load(scope, filter === item.label ? '' : item.label)}><span class="rail-name">{item.label}</span><small>{item.state} · {kindName(item.kind)} · {item.count}</small></button>)}
      </aside>}
    </div>}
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
