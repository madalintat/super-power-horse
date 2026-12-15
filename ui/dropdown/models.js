// The models view: what is on this computer and on the card, live, and getting more.
// Everything from the app or the internet goes on the page as text.
import { setupRoles } from './roles.js';
import { drawNow } from './now.js';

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

  /* what is running now, and what is missing, first in the list */
  const nowItem = el('li', 'tasks-item now-item'), running = el('ul', 'tasks running'), gaps = el('ul', 'tasks missing');
  running.setAttribute('aria-label', 'Running now');
  gaps.setAttribute('aria-label', 'Missing');
  nowItem.append(el('h3', 'tasks-title', 'Running now'), running, el('h3', 'tasks-title', 'Missing'), gaps);
  let now = null;
  const drawRunning = () => drawNow(running, gaps, now, { invoke, Channel, tell });
  drawRunning();

  /* the roles: which model does each job */
  const tasksItem = el('li', 'tasks-item'), tasks = el('ul', 'tasks');
  tasks.id = 'roles';
  tasks.setAttribute('aria-label', 'Roles');
  tasksItem.append(el('h3', 'tasks-title', 'Roles'), tasks);
  const roles = setupRoles({
    list: tasks, invoke, Channel, tell,
    onChange: () => invoke('models').then(m => { mine = m || []; if (mode === 'mine') draw(); }, tell),
    onSaid: ev => {
      busy('sample', ev.kind === 'Speaking' || ev.kind === 'Waiting');
      if (ev.kind === 'Waiting') foot('Getting the voice ready', ev.text);
      else if (ev.kind === 'Speaking') foot('Speaking', 'A short sample of the voice');
      else if (ev.kind === 'Done') foot('Ready', '');
      else foot('Not said', ev.text);
    },
  });

  /* your models */
  function liveText(st) {
    // loaded is in memory: on the card, in the computer's memory, or both
    if (st.kind === 'Loaded') return 'Loaded';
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
          roles.refresh();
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
    // once loaded or unloaded the footer says Ready with what is in memory, kept up to date by the app
    else if (state.kind === 'Loaded') foot('Ready', `${id} is loaded`);
    else foot('Ready', `${id} is unloaded`);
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
    if (mode === 'mine') rows.replaceChildren(nowItem, tasksItem, ...mine.map(mineRow));
    else if (found.length) rows.replaceChildren(...found.map(foundRow));
  }

  async function refresh() {
    roles.refresh();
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
    /* the app's live picture of what is running */
    now(n) { now = n; drawRunning(); },
    get(repo) { mode = 'more'; card.dataset.view = 'models'; getModel(repo); },
  };
  $('#back').addEventListener('click', () => api.back());
  return api;
}

/* first run: no model to talk to yet. What this computer can do, models found
   elsewhere to use as they are, and the starter pack or just a quick model. */
const FAST = 12.5e6;  // bytes a second on a 100 Mbit line, for the time shown before a download
const minutes = s => (s < 90 ? 'about a minute' : `about ${Math.round(s / 60)} minutes`);

export function setupFirstRun({ invoke, Channel, busy, foot, onShow = () => {} }) {
  const $ = s => document.querySelector(s);
  const card = $('.card'), sheet = $('.first'), can = $('.first .can'), found = $('.first .found');
  const choices = $('.first .choices'), doing = $('.first .doing'), bar = $('.first .bar'), stop = $('.first .halt');
  const licences = $('.first .licences');
  let data = null, getting = null, starting = false;

  function cost(btn, pack) {
    const left = pack.left < pack.size ? `${gb(pack.left)} left` : gb(pack.size);
    btn.querySelector('.cost').textContent = `${left}, ${minutes(pack.left / FAST)}`;
  }

  function draw() {
    can.textContent = data.can;
    found.replaceChildren(...data.found.map(f => {
      const li = el('li', 'row');
      const top = el('div', 'top');
      top.append(el('span', 'name', f.label), button('Use these', () => useFolder(f.path)));
      li.append(top, el('p', 'meta', `Ready to use, no download: ${f.models.join(', ')}`));
      return li;
    }));
    found.hidden = !data.found.length;
    cost($('#starter'), data.starter);
    cost($('#talk-only'), data.talk);
    // one line per licence, naming the models under it
    const by = new Map();
    for (const m of data.starter.models) by.set(m.licence, [...(by.get(m.licence) || []), m.name]);
    licences.replaceChildren(...[...by].map(([l, names]) => el('li', null, `${names.join(', ')}: ${l}`)));
    sheet.dataset.getting = getting ? 'yes' : '';
  }

  function useFolder(path) {
    invoke('use_folder', { path }).then(() => {
      doing.textContent = 'Starting the models found there…';
      starting = true;
      busy('first', true);
    }, e => { doing.textContent = String(e); });
  }

  function get(which) {
    const on = new Channel();
    const t0 = Date.now();
    getting = { which };
    busy('first', true);
    doing.textContent = 'Starting the download';
    bar.style.setProperty('--done', '0');
    on.onmessage = ev => {
      if (ev.kind === 'Progress') {
        const secs = (Date.now() - t0) / 1000, rate = ev.done / Math.max(secs, 0.001);
        const eta = secs > 3 && rate > 0 ? `, ${minutes((ev.total - ev.done) / rate)} left` : '';
        doing.textContent = `${gb(ev.done).replace(' GB', '')} of ${gb(ev.total)}${eta}`;
        bar.style.setProperty('--done', String(ev.done / ev.total));
        return foot('Downloading', `${which === 'starter' ? 'The starter pack' : 'A quick model'}, ${doing.textContent}`);
      }
      getting = null;
      if (ev.kind === 'Done') {
        doing.textContent = 'Downloaded and checked. Starting the models…';
        starting = true;
        return foot('Downloaded', 'Starting the models');
      }
      busy('first', false);
      doing.textContent = ev.text === 'Stopped.' ? 'Stopped. It carries on from where it stopped.' : ev.text;
      foot('No models yet', ev.text === 'Stopped.' ? 'Stopped' : 'Not downloaded');
      api.check(true);
    };
    invoke('get_pack', { which, on }).catch(e => on.onmessage({ kind: 'Failed', text: String(e) }));
    draw();
  }

  $('#starter').addEventListener('click', () => get('starter'));
  $('#talk-only').addEventListener('click', () => get('talk'));
  stop.addEventListener('click', () => invoke('stop_download'));

  const api = {
    get active() { return card.dataset.view === 'first'; },
    /* asks the app whether this is a first run; shows the sheet if so. `again` refreshes the sizes. */
    async check(again = false) {
      if (data && !again) return true;
      const d = await invoke('first_run').catch(() => null);
      if (!d) return false;
      const fresh = !data;
      data = d;
      card.dataset.view = 'first';
      draw();
      if (fresh) {
        foot('No models yet', 'Get some, or use ones already here');
        $('#starter').focus();
        onShow(d);
      }
      return true;
    },
    /* the engine could not start the models just fetched or chosen: say why, and offer the choices again */
    failed(text) {
      if (!starting) return;
      starting = false;
      busy('first', false);
      doing.textContent = `Could not start the models: ${text}`;
      foot('Could not start', text);
      draw();
    },
    /* the engine is up: the box takes the sheet's place */
    done() {
      if (!api.active) return;
      data = null;
      starting = false;
      busy('first', false);
      card.dataset.view = 'ask';
    },
  };
  return api;
}
