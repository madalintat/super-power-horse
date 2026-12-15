// What the machine is doing, live from the app: Running now and Missing, shared
// by the dropdown's Models view and the full app's This computer. Names, errors
// and file names come from the computer and the internet: text only.

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
};

export const mb = b => (b >= 2 ** 30 ? `${(b / 2 ** 30).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 2 ** 20))} MB`);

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

function button(act, { invoke, Channel, tell }) {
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

/* fills `running` and `missing` (two lists) from the picture `now` */
export function drawNow(running, missing, now, ctx) {
  const things = now?.running || [];
  running.replaceChildren(...things.map(t => {
    const li = el('li', 'row run');
    li.dataset.kind = t.kind;
    li.dataset.state = t.state;
    li.dataset.id = t.id;
    const top = el('div', 'top');
    top.append(el('span', 'name', t.name), el('span', 'live', t.state === 'Ready' ? '' : t.state));
    li.append(top, el('p', 'meta', t.text));
    if (t.progress != null) {
      const bar = el('div', 'bar');
      bar.style.setProperty('--done', String(t.progress));
      li.append(bar);
    }
    if (t.act) {
      const acts = el('div', 'acts');
      acts.append(button(t.act, ctx));
      li.append(acts);
    }
    return li;
  }));
  if (!things.length) running.append(el('li', 'row run quiet', now ? 'Nothing is running. Models load when they are asked.' : 'Finding out what is running…'));
  const gaps = now?.missing || [];
  missing.replaceChildren(...gaps.map(m => {
    const li = el('li', 'row gap');
    li.append(el('div', 'top'), el('p', 'meta', m.text));
    li.firstChild.append(el('span', 'name', m.job));
    if (m.fix) {
      const acts = el('div', 'acts');
      acts.append(button(m.fix, ctx));
      li.append(acts);
    }
    return li;
  }));
  missing.hidden = !gaps.length;
  missing.previousElementSibling.hidden = !gaps.length;
}
