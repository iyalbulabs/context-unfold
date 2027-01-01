const $ = id => document.getElementById(id);
const state = { catalog: null, session: null, view: { type: 'baseline' }, selected: null, zoom: 1, load: 0 };
const types = { instruction: 'Instruction', skill: 'Skill', tool_definition: 'Tool configuration', memory: 'Memory', file: 'File', tool_call: 'Tool call', tool_result: 'Tool result', message: 'Message' };
const number = value => value == null ? '—' : value.toLocaleString();
const locationText = source => source ? source.path + (source.line == null ? '' : ':' + source.line) : 'Unknown';
const node = (tag, text, className) => {
  const element = document.createElement(tag);
  if (text != null) element.textContent = text;
  if (className) element.className = className;
  return element;
};
function button(text, action, className) {
  const element = node('button', text, className);
  element.type = 'button';
  element.addEventListener('click', action);
  return element;
}
const vscode = typeof acquireVsCodeApi === 'function' ? acquireVsCodeApi() : null;
const pending = new Map();
let requestId = 0;
if (vscode) {
  window.addEventListener('message', event => {
    const message = event.data;
    if (message?.type !== 'contextUnfoldResponse') return;
    const request = pending.get(message.id);
    if (!request) return;
    pending.delete(message.id);
    clearTimeout(request.timer);
    if (message.error) request.reject(new Error(message.error));
    else request.resolve(message.data);
  });
}
async function api(path) {
  if (vscode) {
    return new Promise((resolve, reject) => {
      const id = ++requestId;
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error('Local evidence request timed out.'));
      }, 35000);
      pending.set(id, { resolve, reject, timer });
      vscode.postMessage({ type: 'contextUnfoldRequest', id, path });
    });
  }
  const response = await fetch(path, { headers: { 'x-context-unfold': 'local-ui' }, cache: 'no-store' });
  if (!response.ok) throw new Error('Could not load local evidence (' + response.status + ')');
  return response.json();
}
function error(message) {
  $('error').hidden = !message;
  $('error').textContent = message || '';
}
function select(view) {
  state.view = view;
  state.selected = null;
  $('connections').checked = false;
  showInspector();
  render();
}
function timelineRow(parent, label, detail, view, child = false) {
  const active = state.view.type === view.type && state.view.id === view.id;
  const row = button(null, () => select(view), 'timeline-row' + (active ? ' active' : '') + (child ? ' child' : ''));
  row.append(node('span', label), node('small', detail));
  if (active) row.setAttribute('aria-current', 'true');
  parent.append(row);
}
function renderTimeline() {
  const panel = $('timeline');
  panel.replaceChildren();
  timelineRow(panel, 'Startup baseline', 'Current expected configuration', { type: 'baseline' });
  if (state.session) {
    panel.append(node('div', 'Session evidence', 'timeline-group'));
    timelineRow(panel, 'All observed actions', 'Partial session capture', { type: 'session' });
    const assigned = new Set();
    state.session.turns.forEach((turn, index) => {
      timelineRow(panel, 'Turn ' + (index + 1), turn.item_ids.length + ' observed actions', { type: 'turn', id: turn.id });
      turn.usage_ids.forEach(id => {
        assigned.add(id);
        const usage = state.session.usage.find(item => item.id === id);
        if (usage) timelineRow(panel, 'Usage event · L' + usage.source.line, number(usage.input_tokens) + ' input tokens', { type: 'usage', id }, true);
      });
    });
    state.session.usage.filter(usage => !assigned.has(usage.id)).forEach(usage => {
      timelineRow(panel, 'Usage event · L' + usage.source.line, number(usage.input_tokens) + ' input tokens', { type: 'usage', id: usage.id }, true);
    });
  }
  $('timeline-count').textContent = state.session ? state.session.turns.length + ' turns' : '';
  const diagnostics = [...state.catalog.baseline.diagnostics, ...(state.session?.diagnostics || [])];
  $('diagnostic-count').textContent = '(' + diagnostics.length + ')';
  $('diagnostics').replaceChildren(...diagnostics.map(item => node('li', item.message + ' · ' + locationText(item.source))));
}
function current() {
  const view = state.view;
  const baseline = state.catalog.baseline;
  if (view.type === 'baseline') return { title: 'Startup baseline', items: baseline.items, relationships: baseline.relationships, model: baseline.model };
  const session = state.session;
  if (view.type === 'usage') {
    const usage = session.usage.find(item => item.id === view.id);
    return { title: 'Reported usage event', items: [], relationships: [], model: usage.model, usage };
  }
  if (view.type === 'turn') {
    const index = session.turns.findIndex(turn => turn.id === view.id);
    const turn = session.turns[index];
    const ids = new Set(turn.item_ids);
    // Tool results may reference an earlier call. Keep its source visible
    // as related evidence, while turn membership remains explicit.
    const relationships = session.relationships.filter(edge => ids.has(edge.target_id) || ids.has(edge.source_id));
    const related = new Set(relationships.flatMap(edge => [edge.source_id, edge.target_id]));
    const models = new Set(session.items.filter(item => ids.has(item.id) && item.model).map(item => item.model));
    return { title: 'Turn ' + (index + 1), items: session.items.filter(item => ids.has(item.id) || related.has(item.id)), relationships, ids, previous: session.turns[index - 1], model: models.size === 1 ? [...models][0] : null };
  }
  return { title: 'Observed session actions', items: session.items, relationships: session.relationships, model: null };
}
function render() {
  renderTimeline();
  const data = current();
  $('view-title').textContent = data.title;
  $('scope-label').textContent = state.view.type === 'baseline' ? 'CURRENT CONFIGURATION' : 'HISTORICAL SESSION EVIDENCE';
  $('coverage').textContent = state.view.type === 'baseline' ? 'Configured' : 'Partial capture';
  $('reported').textContent = number(data.usage?.input_tokens);
  $('cached').textContent = 'Cached: ' + number(data.usage?.cached_input_tokens);
  const summaryItems = data.ids ? data.items.filter(item => data.ids.has(item.id)) : data.items;
  const measured = summaryItems.filter(item => item.measurement?.tokens != null);
  $('estimated').textContent = measured.length ? number(measured.reduce((sum, item) => sum + item.measurement.tokens, 0)) : '—';
  $('unknown').textContent = data.usage ? '—' : number(summaryItems.length - measured.length);
  $('compare').disabled = !data.previous;
  if (!data.previous) $('compare').checked = false;
  renderGraph(data);
}
function itemNode(item, extra = '') {
  const selected = state.selected?.type === 'item' && state.selected.item.id === item.id;
  const element = button(null, () => {
    state.selected = { type: 'item', item };
    showInspector();
    renderGraph(current());
  }, 'node' + (selected ? ' selected' : '') + (extra ? ' previous' : ''));
  element.append(node('span', types[item.kind] || item.kind, 'type'), node('strong', item.label), node('small', extra || (item.source.line ? 'Line ' + item.source.line : item.state.replaceAll('_', ' '))));
  element.title = locationText(item.source);
  return element;
}
function edgeNode(edge) {
  const chosen = state.selected?.edge;
  const selected = chosen && chosen.source_id === edge.source_id && chosen.target_id === edge.target_id && chosen.relation === edge.relation;
  return button(edge.relation.replaceAll('_', ' '), () => {
    state.selected = { type: 'edge', edge };
    showInspector();
    renderGraph(current());
  }, 'edge' + (edge.certainty === 'configured' ? ' configured' : '') + (selected ? ' selected' : ''));
}
function renderGraph(data) {
  const graph = $('graph');
  const openGroups = new Map([...graph.querySelectorAll('details[data-kind]')].map(group => [group.dataset.kind, group.open]));
  graph.replaceChildren();
  graph.style.zoom = String(state.zoom);
  const heading = node('div', null, 'graph-heading');
  heading.append(node('div', data.title, 'hub'), node('small', data.model ? 'Model: ' + data.model : 'Model / request inclusion unknown'));
  graph.append(heading);
  if (data.usage) {
    graph.append(node('p', 'This trace reports input usage for a model response. It does not identify which individual context items were included in its request.', 'reason'));
    graph.append(button('Inspect usage evidence', () => { state.selected = { type: 'usage', usage: data.usage }; showInspector(); }));
    return;
  }
  const term = $('search').value.toLowerCase();
  const kind = $('kind').value;
  const connected = $('connections').checked && state.selected?.type === 'item';
  const focus = state.selected?.item?.id;
  const allowed = new Set([focus]);
  if (connected) data.relationships.forEach(edge => {
    if (edge.source_id === focus || edge.target_id === focus) { allowed.add(edge.source_id); allowed.add(edge.target_id); }
  });
  const visible = data.items.filter(item => (!kind || item.kind === kind) &&
    (!term || [item.label, item.source.path, item.kind].some(value => value.toLowerCase().includes(term))) &&
    (!connected || allowed.has(item.id)));
  const byId = new Map(visible.map(item => [item.id, item]));
  const placed = new Set();
  const relations = node('div', null, 'lanes');
  data.relationships.forEach(edge => {
    const from = byId.get(edge.source_id), to = byId.get(edge.target_id);
    if (!from || !to) return;
    const lane = node('div', null, 'lane');
    lane.append(itemNode(from, data.ids && !data.ids.has(from.id) ? 'Related earlier action' : ''), edgeNode(edge), itemNode(to, data.ids && !data.ids.has(to.id) ? 'Related action' : ''));
    placed.add(from.id); placed.add(to.id); relations.append(lane);
  });
  graph.append(relations);
  const rest = visible.filter(item => !placed.has(item.id));
  for (const kind of Object.keys(types)) {
    const groupItems = rest.filter(item => item.kind === kind);
    if (!groupItems.length) continue;
    const group = node('details', null, 'group');
    group.dataset.kind = kind;
    group.open = !!term || (openGroups.get(kind) ?? groupItems.length <= 8);
    group.append(node('summary', types[kind] + ' · ' + groupItems.length));
    const lanes = node('div', null, 'lanes');
    groupItems.forEach(item => {
      const lane = node('div', null, 'lane');
      if (item.state === 'configured') {
        lane.append(edgeNode({ relation: 'configured', certainty: 'configured', evidence: item.source, source_id: 'workspace', target_id: item.id }));
      }
      lane.append(itemNode(item, data.ids && !data.ids.has(item.id) ? 'Related action' : ''));
      lanes.append(lane);
    });
    group.append(lanes); graph.append(group);
  }
  if (!visible.length) graph.append(node('p', 'No matching context evidence in this selection.', 'empty'));
  if ($('compare').checked && data.previous) {
    const previous = state.session.items.filter(item => data.previous.item_ids.includes(item.id) && !data.ids.has(item.id));
    const group = node('details', null, 'group'); group.open = true;
    group.append(node('summary', 'Previous-turn actions · ' + previous.length));
    const added = data.items.filter(item => data.ids.has(item.id) && !data.previous.item_ids.includes(item.id)).length;
    group.append(node('p', added + ' newly observed action(s) in this turn. ' + previous.length + ' previous-only observation(s).', 'group-title'));
    group.append(node('p', 'These actions were observed in the previous turn. Their absence here does not establish removal from model context.', 'empty'));
    previous.filter(item => (!kind || item.kind === kind) && (!term || (item.label + item.source.path).toLowerCase().includes(term))).forEach(item => {
      const lane = node('div', null, 'lane'); lane.append(itemNode(item, 'Current inclusion unknown')); group.append(lane);
    });
    graph.append(group);
  }
}
function fields(entries) {
  const list = node('dl', null, 'meta');
  entries.forEach(([key, value]) => { const row = node('div'); row.append(node('dt', key), node('dd', value ?? 'Unknown')); list.append(row); });
  return list;
}
function reason(label, text) {
  const element = node('div', null, 'reason'); element.append(node('strong', label), node('span', text)); return element;
}
function showInspector() {
  const panel = $('inspector');
  panel.replaceChildren();
  const selected = state.selected;
  if (!selected) { panel.append(node('p', 'Select an item or relationship to inspect its evidence.', 'empty')); return; }
  if (selected.type === 'edge') {
    const edge = selected.edge;
    panel.append(node('h3', edge.relation.replaceAll('_', ' ')), fields([['Certainty', edge.certainty], ['From', edge.source_id], ['To', edge.target_id], ['Evidence', locationText(edge.evidence)]]),
      reason(edge.certainty === 'observed' ? 'Observed' : 'Configured', edge.relation === 'references' ? 'The cited instruction contains an explicit relative Markdown link to this file.' : edge.certainty === 'observed' ? 'The call and result share an explicit call identifier in the trace.' : 'The source exists within the selected configuration scope. Inclusion is unknown.'));
    return;
  }
  if (selected.type === 'usage') {
    const usage = selected.usage;
    panel.append(node('h3', 'Reported usage'), fields([['Source', locationText(usage.source)], ['Timestamp', usage.timestamp], ['Model', usage.model], ['Input tokens', number(usage.input_tokens)], ['Cached input subset', number(usage.cached_input_tokens)], ['Coverage', usage.coverage]]), reason('Observed', 'Reported in a token_count event. Cached tokens are a subset of input tokens. Request item attribution is unknown.'));
    return;
  }
  const item = selected.item;
  panel.append(node('h3', item.label), node('span', item.state.replaceAll('_', ' '), 'pill'),
    fields([['Type', types[item.kind]], ['Source', locationText(item.source)], ['Scope', item.scope], ['Timestamp', item.timestamp], ['Model', item.model], ['Characters', number(item.measurement?.characters)], ['UTF-8 bytes', number(item.measurement?.bytes)], ['Text tokens', number(item.measurement?.tokens)], ['Tokenizer', item.measurement?.tokenizer], ['Content hash', item.content_hash], ['Request inclusion', 'Unknown']]),
    reason(item.state === 'configured' ? 'Configured' : 'Observed', item.state === 'configured' ? 'Found within the selected configuration scope. The original prompt may contain a different excerpt or descriptor.' : 'A supported action record exists at the cited line. Its body is available only by explicit preview when supported. Request inclusion is unknown.'));
  if ((['instruction', 'skill'].includes(item.kind) && state.view.type === 'baseline') || ['tool_call', 'tool_result', 'message'].includes(item.kind)) {
    const preview = node('pre'); preview.hidden = true;
    const reveal = button('Show source text', async () => {
      if (!preview.hidden) { preview.hidden = true; preview.textContent = ''; reveal.textContent = 'Show source text'; return; }
      try {
        const isInstruction = state.view.type === 'baseline';
        const index = isInstruction ? state.catalog.baseline.items.indexOf(item) : state.session.items.indexOf(item);
        const data = await api(isInstruction ? '/api/workspace/' + $('workspace').value + '/preview/' + index : '/api/session/' + $('session').value + '/preview/' + index);
        if (state.selected?.item !== item) return;
        const count = data.measurement;
        if (count) {
          item.measurement = count;
          render();
          for (const row of panel.querySelectorAll('.meta div')) {
            const label = row.querySelector('dt').textContent;
            const values = { 'Characters': number(count.characters), 'UTF-8 bytes': number(count.bytes), 'Text tokens': number(count.tokens), 'Tokenizer': count.tokenizer || 'Unknown' };
            if (label in values) row.querySelector('dd').textContent = values[label];
          }
        }
        const suffix = count ? '\n\nText measurement: ' + number(count.characters) + ' characters · ' + number(count.bytes) + ' bytes · ' + number(count.tokens) + ' tokens (' + (count.tokenizer || 'unknown tokenizer') + ')' : (data.redacted ? '\n\nOriginal measurement omitted due to redaction.' : '');
        preview.textContent = data.text + suffix; preview.hidden = false; reveal.textContent = 'Hide source text';
      } catch (err) { if (state.selected?.item === item) { preview.textContent = err.message; preview.hidden = false; } }
    });
    const meta = panel.querySelector('.meta');
    panel.insertBefore(node('p', 'Preview omits lines matching common sensitive patterns.', 'empty'), meta);
    panel.insertBefore(reveal, meta);
    panel.insertBefore(preview, meta);
  }
}
async function init() {
  try {
    state.catalog = await api('/api/catalog');
    state.catalog.workspaces.forEach((path, index) => $('workspace').append(new Option(path, String(index))));
    $('session').append(new Option('No session selected', ''));
    state.catalog.sessions.forEach((path, index) => $('session').append(new Option(path.split(/[\\/]/).pop(), String(index))));
    Object.entries(types).forEach(([value, label]) => $('kind').append(new Option(label, value)));
    render();
  } catch (err) { error(err.message); }
}
let workspaceLoad = 0;
$('workspace').addEventListener('change', async () => {
  const request = ++workspaceLoad;
  const index = $('workspace').value;
  error('');
  try {
    const baseline = await api('/api/workspace/' + index);
    if (request !== workspaceLoad) return;
    state.catalog.baseline = baseline;
    select({ type: 'baseline' });
  } catch (err) {
    if (request === workspaceLoad) error(err.message);
  }
});
$('session').addEventListener('change', async () => {
  const request = ++state.load;
  const value = $('session').value;
  error('');
  try {
    const session = value === '' ? null : await api('/api/session/' + value);
    if (request !== state.load) return;
    state.session = session;
    if (session?.session_cwd && session.session_cwd !== state.catalog.workspaces[Number($('workspace').value)]) {
      error('This historical session reports a different working directory: ' + session.session_cwd);
    }
    select({ type: session ? 'session' : 'baseline' });
  } catch (err) {
    if (request !== state.load) return;
    state.session = null; $('session').value = ''; select({ type: 'baseline' }); error(err.message);
  }
});
for (const id of ['search', 'kind', 'connections', 'compare']) {
  $(id).addEventListener('input', () => { if (state.catalog) renderGraph(current()); });
}
function zoom(value) {
  state.zoom = Math.min(1.6, Math.max(.55, value));
  $('reset').textContent = Math.round(state.zoom * 100) + '%';
  if (state.catalog) renderGraph(current());
}
$('minus').addEventListener('click', () => zoom(state.zoom - .15));
$('plus').addEventListener('click', () => zoom(state.zoom + .15));
$('reset').addEventListener('click', () => zoom(1));
const scroll = $('graph-scroll');
let drag = null;
scroll.addEventListener('pointerdown', event => {
  if (event.target.closest('button, summary, details')) return;
  drag = { x: event.clientX, y: event.clientY, left: scroll.scrollLeft, top: scroll.scrollTop };
  scroll.setPointerCapture(event.pointerId);
});
scroll.addEventListener('pointermove', event => {
  if (drag) { scroll.scrollLeft = drag.left - event.clientX + drag.x; scroll.scrollTop = drag.top - event.clientY + drag.y; }
});
scroll.addEventListener('pointerup', () => { drag = null; });
scroll.addEventListener('pointercancel', () => { drag = null; });
init();
