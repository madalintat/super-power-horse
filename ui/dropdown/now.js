// What the machine is doing, live from the app: what is in memory and the
// memory it fills, shared by the dropdown's Models view and the full app's
// This computer. Names, errors and file names come from the computer and the
// internet: text only.

export const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
};

export const mb = b => (b >= 2 ** 30 ? `${(b / 2 ** 30).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 2 ** 20))} MB`);

/* a model's name as people glance at it: "qwen3.6-35b-a3b-fast" is "qwen3.6-35b" */
const TAIL = /-(GGUF|F32|F16|BF16|I?Q\d\w*|fast|it)$/i;
export function short(id) {
  let s = String(id), t;
  while ((t = s.replace(TAIL, '')) !== s) s = t;
  return s.split('-').slice(0, 2).join('-');
}

/* the app pushes the picture on every change; `on` gets each one */
export function watchNow(invoke, Channel, on) {
  const ch = new Channel();
  ch.onmessage = on;
  return invoke('watch_now', { on: ch }).catch(() => {});
}

/* the button's command and its arguments */
function run(act, invoke, Channel) {
  if (act.cmd === 'get_model') return invoke('get_model', { id: act.id, on: new Channel() });
  if (['unload', 'load'].includes(act.cmd)) return invoke(act.cmd, { id: act.id });
  return invoke(act.cmd);
}

/* the one button of a running thing or a missing job */
export function button(act, { invoke, Channel, tell }) {
  const b = el('button', 'act', act.label);
  b.type = 'button';
  b.dataset.cmd = act.cmd;
  b.addEventListener('click', () => {
    // pressed: it says so until the next picture replaces it
    b.disabled = true;
    b.textContent = { unload: 'Unloading…', load: 'Loading…', get_model: 'Starting…', get_draw_engine: 'Starting…' }[act.cmd] || 'Stopping…';
    run(act, invoke, Channel).catch(e => { b.disabled = false; b.textContent = act.label; tell(e); });
  });
  return b;
}

const pct = p => `${Math.round((p || 0) * 100)}%`;
// a failure or a stop is read; a model in memory only glanced at
const SAY = ['Failed', 'Stalled', 'Stopped'];

/* fills `list` with one short item per running thing, each with its one button */
export function drawRunning(list, now, ctx) {
  const things = now?.running || [];
  list.replaceChildren(...things.map(t => {
    const li = el('li', 'run');
    li.dataset.kind = t.kind;
    li.dataset.state = t.state;
    li.dataset.id = t.id;
    const model = t.kind === 'model';
    // where its memory is, so it reads against the card's bar
    const where = [t.gpu && `${mb(t.gpu)} on the card`, t.ram && `${mb(t.ram)} in memory`].filter(Boolean).join(', ');
    const live = t.progress != null ? pct(t.progress)
      : model && t.state === 'Ready' ? where || 'in memory'
      : t.state === 'Ready' ? 'ready' : t.state.toLowerCase();
    li.append(el('span', 'name', model ? short(t.id) : t.name), el('span', 'live', live));
    li.title = `${model ? t.id : t.name}: ${t.text}`;
    // the whole sentence stays for readers of the page and the end-to-end check
    li.append(el('span', SAY.includes(t.state) ? 'meta' : 'meta hidden', t.text));
    if (t.progress != null) {
      const bar = el('span', 'bar');
      bar.style.setProperty('--done', String(t.progress));
      li.append(bar);
    }
    if (t.act) li.append(button(t.act, ctx));
    return li;
  }));
  if (!things.length) list.append(el('li', 'run quiet', now ? 'Nothing is running. Models load when they are asked.' : 'Finding out what is running…'));
}

/* the memory models fill: the graphics card when there is one, else the computer's */
export function drawMemory(box, now) {
  const m = now?.memory;
  box.hidden = !m;
  if (!m) return box.replaceChildren();
  const card = m.gpu_total != null;
  const [used, total] = card ? [m.gpu_used, m.gpu_total] : [m.ram_used, m.ram_total];
  const track = el('div', 'track');
  track.setAttribute('aria-hidden', 'true');
  let ours = 0;
  for (const t of (now.running || []).filter(t => t.kind === 'model')) {
    const b = card ? t.gpu : t.ram;
    if (!b) continue;
    ours += b;
    const seg = el('span', 'seg');
    seg.style.width = `${(100 * b) / total}%`;
    seg.title = `${short(t.id)}, ${mb(b)}`;
    track.append(seg);
  }
  // the rest of what is used: other programs, and the desktop itself
  const other = el('span', 'other');
  other.title = 'Other programs';
  other.style.width = `${(100 * Math.max(0, used - ours)) / total}%`;
  track.append(other);
  const label = el('div', 'mem-label');
  label.append(el('span', 'mem-what', card ? 'Graphics card memory' : 'Memory'), track, el('span', 'mem-n', `${mb(used)} used of ${mb(total)}`));
  box.replaceChildren(label);
}
