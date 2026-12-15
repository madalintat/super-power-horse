// Getting more models: find them on Hugging Face, see how each fits this
// computer, download one. Lives on the full app's This computer. Names from
// the internet go on the page as text.
import { el } from './now.js';

const FIT = { Fast: 'Fast on your card', Slower: 'Slower, from memory', TooBig: 'Too big for this computer' };
const gb = b => `${(b / 2 ** 30).toFixed(1)} GB`;
const button = (label, on) => {
  const b = el('button', 'act', label);
  b.type = 'button';
  b.addEventListener('click', on);
  return b;
};

/* the engine restarts to add a download: wait for it to come back; the engine's state, or null */
export async function afterRestart(invoke) {
  let saw = false;
  for (let i = 0; i < 1200; i++) {
    await new Promise(r => setTimeout(r, 250));
    const s = await invoke('status').catch(() => null);
    if (s?.kind === 'Starting') { saw = true; continue; }
    // a restart quicker than our first look still counts after a few seconds
    if (!saw && i < 20) continue;
    return s;
  }
  return null;
}

/* `list` gets the found models; `form` holds the search box; `onAdded` runs once a download is in the engine */
export function setupMore({ list, form, invoke, Channel, onAdded = () => {} }) {
  const find = form.querySelector('input');
  let found = [], plans = {}, fetching = null;

  function row(f) {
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
      const b = button('Download', () => get(f.repo));
      b.disabled = !plan || !!plan.error || plan.fit === 'TooBig' || (fetching && fetching.kind === 'Progress');
      acts.append(b);
    }
    li.append(top, el('p', 'meta', bits.join(', ')), bar, acts);
    return li;
  }

  const draw = () => { if (found.length) list.replaceChildren(...found.map(row)); };

  function get(repo) {
    const on = new Channel();
    fetching = { repo, kind: 'Progress', done: 0, total: plans[repo]?.size || 0, text: 'Starting' };
    on.onmessage = async ev => {
      if (ev.kind === 'Progress') {
        fetching = { repo, kind: 'Progress', done: ev.done, total: ev.total, text: `${gb(ev.done).replace(' GB', '')} of ${gb(ev.total)}` };
      } else if (ev.kind === 'Done') {
        fetching = { repo, kind: 'Done', text: 'Downloaded. Adding it…' };
        draw();
        const s = await afterRestart(invoke);
        if (fetching?.repo === repo) fetching = { repo, kind: s?.kind === 'Failed' ? 'Failed' : 'Done', text: s?.kind === 'Failed' ? s.text : 'Added. It is in the list above' };
        onAdded();
      } else {
        fetching = { repo, kind: 'Failed', text: ev.text };
      }
      draw();
    };
    invoke('download', { repo, on }).catch(e => on.onmessage({ kind: 'Failed', text: String(e) }));
    draw();
  }

  async function search(query) {
    list.replaceChildren(el('li', 'note', 'Looking on Hugging Face…'));
    try {
      found = await invoke('search', { query }) || [];
    } catch (e) {
      found = [];
      return list.replaceChildren(el('li', 'note', String(e)));
    }
    if (!found.length) return list.replaceChildren(el('li', 'note', 'Nothing found. Try another name.'));
    draw();
    for (const f of found) {
      if (plans[f.repo] && !plans[f.repo].error) continue;
      invoke('plan', { repo: f.repo })
        .then(p => { plans[f.repo] = p; }, e => { plans[f.repo] = { error: String(e) }; })
        .finally(draw);
    }
  }

  form.addEventListener('submit', e => { e.preventDefault(); search(find.value.trim() || null); });
  return { search };
}
