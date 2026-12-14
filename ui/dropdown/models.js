// The models view: what is on this computer and on the card, live, and getting more.
// Everything from the app or the internet goes on the page as text.

const ROLE = { talk: 'Ask', 'talk-careful': 'Careful', quick: 'Quick', see: 'Pictures' };
const FIT = { Fast: 'Fast on your card', Slower: 'Slower, from memory', TooBig: 'Too big for this computer' };
const INPUT = { image: 'reads pictures', audio: 'hears speech' };
const gb = b => `${(b / 2 ** 30).toFixed(1)} GB`;
const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
};
const button = (label, on) => {
  const b = el('button', 'act', label);
  b.type = 'button';
  b.addEventListener('click', on);
  return b;
};

export function setupModels({ invoke, Channel, busy, foot, onChange = () => {}, onFetch = () => {} }) {
  const $ = s => document.querySelector(s);
  const card = $('.card'), rows = $('.rows'), more = $('#more'), title = $('.shelf-title'), find = $('#find');
  let mine = [], found = [], plans = {}, fetching = null, open = null;
  let mode = 'mine';

  const tell = e => foot('Not done', String(e));

  /* your models */
  function liveText(st) {
    if (st.kind === 'Loaded') return 'On the card';
    if (st.kind === 'Loading') return `Loading ${Math.round((st.progress || 0) * 100)}%`;
    return '';
  }

  function mineRow(m) {
    const li = el('li', 'row');
    li.dataset.id = m.id;
    li.dataset.state = m.state.kind;
    const top = el('button', 'top');
    top.type = 'button';
    top.setAttribute('aria-expanded', String(open === m.id));
    top.append(el('span', 'name', m.id), el('span', 'live', liveText(m.state)));
    top.addEventListener('click', () => { open = open === m.id ? null : m.id; draw(); });
    const meta = el('p', 'meta', [gb(m.size), ...m.inputs.map(i => INPUT[i]).filter(Boolean), m.context && `${Math.round(m.context / 1024)}K context`].filter(Boolean).join(' · '));
    const roles = el('p', 'roles');
    Object.keys(ROLE).filter(r => m.roles.includes(r)).forEach(r => roles.append(el('span', 'role', ROLE[r])));
    const bar = el('div', 'bar');
    bar.style.setProperty('--done', String(m.state.progress || 0));
    li.append(top, meta, roles, bar);
    if (open === m.id) {
      const acts = el('div', 'acts');
      if (!m.roles.includes('talk')) {
        acts.append(button('Use for Ask', () => invoke('use_for', { role: 'talk', id: m.id }).then(() => {
          mine.forEach(x => { x.roles = x.roles.filter(r => r !== 'talk'); });
          m.roles.unshift('talk');
          draw();
        }, tell)));
      }
      acts.append(m.state.kind === 'Unloaded'
        ? button('Load', () => invoke('load', { id: m.id }).catch(tell))
        : button('Unload', () => invoke('unload', { id: m.id }).catch(tell)));
      li.append(acts);
    }
    return li;
  }

  function change({ id, state }) {
    onChange(id, state);
    const m = mine.find(x => x.id === id);
    if (!m) return;
    m.state = state;
    busy('load', mine.some(x => x.state.kind === 'Loading'));
    if (state.kind === 'Loading') foot('Loading', `${id}, ${Math.round((state.progress || 0) * 100)}%`);
    else if (state.kind === 'Loaded') foot('On the card', id);
    else foot('Ready', `${id} is off the card`);
    if (mode === 'mine') draw();
  }

  /* getting more */
  function foundRow(f) {
    const li = el('li', 'row');
    li.dataset.repo = f.repo;
    const [who, name] = f.repo.split('/');
    const plan = plans[f.repo];
    const dl = fetching && fetching.repo === f.repo ? fetching : null;
    li.dataset.state = dl ? dl.kind : '';
    const top = el('div', 'top');
    top.append(el('span', 'name', name.replace(/-GGUF$/i, '')), el('span', 'live', dl ? dl.text : ''));
    const bits = [who];
    if (plan && plan.error) bits.push(plan.error);
    else if (plan) bits.push(gb(plan.size), FIT[plan.fit]);
    if (f.vision) bits.push('reads pictures');
    const bar = el('div', 'bar');
    if (dl && dl.total) bar.style.setProperty('--done', String(dl.done / dl.total));
    const acts = el('div', 'acts');
    if (dl && dl.kind === 'Progress') {
      acts.append(button('Stop', () => invoke('stop_download')));
    } else {
      const b = button('Download', () => getModel(f.repo));
      b.disabled = !plan || !!plan.error || plan.fit === 'TooBig' || (fetching && fetching.kind === 'Progress');
      acts.append(b);
    }
    li.append(top, el('p', 'meta', bits.join(' · ')), bar, acts);
    return li;
  }

  function getModel(repo) {
    const on = new Channel();
    fetching = { repo, kind: 'Progress', done: 0, total: plans[repo]?.size || 0, text: 'Starting' };
    busy('fetch', true);
    on.onmessage = ev => {
      onFetch(repo, ev);
      const name = repo.split('/')[1];
      if (ev.kind === 'Progress') {
        fetching = { repo, kind: 'Progress', done: ev.done, total: ev.total, text: `${gb(ev.done).replace(' GB', '')} of ${gb(ev.total)}` };
        foot('Downloading', `${name}, ${fetching.text}`);
      } else if (ev.kind === 'Done') {
        fetching = { repo, kind: 'Done', text: 'Downloaded. Adding it…' };
        busy('fetch', false);
        foot('Downloaded', `${name}. Adding it to the engine`);
        afterRestart(repo);
      } else {
        fetching = { repo, kind: 'Failed', text: ev.text };
        busy('fetch', false);
        foot('Not downloaded', ev.text);
      }
      if (mode === 'more') draw();
    };
    invoke('download', { repo, on }).catch(e => on.onmessage({ kind: 'Failed', text: String(e) }));
    draw();
  }

  // the engine restarts to add a download: wait for it to come back, then show the model
  async function afterRestart(repo) {
    let saw = false;
    for (let i = 0; i < 1200; i++) {
      await new Promise(r => setTimeout(r, 250));
      const s = await invoke('status').catch(() => null);
      if (s?.kind === 'Starting') { saw = true; continue; }
      // a restart quicker than our first look still counts after a few seconds
      if (!saw && i < 20) continue;
      if (fetching?.repo === repo) {
        fetching = { repo, kind: s?.kind === 'Failed' ? 'Failed' : 'Done', text: s?.kind === 'Failed' ? s.text : 'Added. It is in Your models' };
      }
      await refresh();
      return;
    }
  }

  async function search(query) {
    rows.replaceChildren(el('li', 'note', 'Looking on Hugging Face…'));
    try {
      found = await invoke('search', { query });
    } catch (e) {
      found = [];
      rows.replaceChildren(el('li', 'note', String(e)));
      return;
    }
    if (!found.length) return rows.replaceChildren(el('li', 'note', 'Nothing found. Try another name.'));
    draw();
    for (const f of found) {
      if (plans[f.repo] && !plans[f.repo].error) continue;
      invoke('plan', { repo: f.repo })
        .then(p => { plans[f.repo] = p; }, e => { plans[f.repo] = { error: String(e) }; })
        .finally(() => mode === 'more' && draw());
    }
  }

  /* drawing and switching */
  function draw() {
    card.dataset.shelf = mode;
    title.textContent = mode === 'mine' ? 'Models' : 'Get more';
    more.textContent = mode === 'mine' ? 'Get more' : 'Your models';
    if (mode === 'mine') rows.replaceChildren(...mine.map(mineRow));
    else if (found.length) rows.replaceChildren(...found.map(foundRow));
  }

  async function refresh() {
    try { mine = await invoke('models') || []; } catch (e) { tell(e); }
    busy('load', mine.some(x => x.state.kind === 'Loading'));
    const on = new Channel();
    on.onmessage = change;
    invoke('watch_models', { on });
    draw();
  }

  more.addEventListener('click', () => {
    mode = mode === 'mine' ? 'more' : 'mine';
    if (mode === 'more' && !found.length) search(null);
    draw();
    if (mode === 'more') find.focus();
  });
  $('.find').addEventListener('submit', e => { e.preventDefault(); search(find.value.trim() || null); });

  const api = {
    show() { card.dataset.view = 'models'; mode = 'mine'; refresh(); },
    hide() { card.dataset.view = 'ask'; },
    /* one step back: Get more to Your models, Your models to the box; false at the box */
    back() {
      if (card.dataset.view !== 'models') return false;
      if (mode === 'more') { mode = 'mine'; draw(); return true; }
      api.hide();
      api.onBack?.();
      return true;
    },
    refresh() { if (card.dataset.view === 'models') refresh(); },
    get(repo) { mode = 'more'; card.dataset.view = 'models'; getModel(repo); },
  };
  $('#back').addEventListener('click', () => api.back());
  return api;
}
