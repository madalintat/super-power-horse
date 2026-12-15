// Roles: which model does each job, changed at once. Shared by the dropdown's
// Models view and the full app's This computer. Names from disk go on the page as text.

const NAME = {
  talk: 'Answers what you type',
  'talk-spoken': 'Answers when you talk',
  quick: 'Quick answers',
  'talk-careful': 'Careful answers',
  see: 'Reads pictures',
  listen: 'Writes down speech',
  voice: 'Reads aloud',
  'voice-to-voice': 'Hears and answers aloud',
};
const NOTE = {
  'voice-to-voice': 'When one is chosen, Talk sends what you say to it as sound, and it answers aloud. Other apps use it through the address too.',
};
const KOKORO_LANG = { a: 'American', b: 'British', e: 'Spanish', f: 'French', h: 'Hindi', i: 'Italian', j: 'Japanese', p: 'Brazilian', z: 'Chinese' };
const LANG = { en: 'English', fr: 'French', de: 'German', es: 'Spanish', it: 'Italian', pt: 'Portuguese', hi: 'Hindi', te: 'Telugu', ko: 'Korean', zh: 'Chinese', ja: 'Japanese' };
const SEX = { f: 'woman', m: 'man' };
const title = s => s.split(/[_\s]+/).map(w => w.charAt(0).toUpperCase() + w.slice(1)).join(' ');

export const size = b => (b < 2 ** 30 ? `${Math.max(1, Math.round(b / 2 ** 20))} MB` : `${(b / 2 ** 30).toFixed(1)} GB`);

/* a speaker's name as people say it: "af_heart" is "Heart, American woman" */
export function speakerName(s) {
  let m = /^([abefhijpz])([fm])_([a-z]+)$/.exec(s);
  if (m) return `${title(m[3])}, ${KOKORO_LANG[m[1]]} ${SEX[m[2]]}`;
  m = /^([A-Za-z]+)_([a-z]{2})(?:-([a-z]+))?_([FM])_\d+$/i.exec(s);
  if (m) return `${m[1]}, ${m[3] || LANG[m[2]] || m[2]} ${SEX[m[4].toLowerCase()]}`;
  return title(s);
}

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
};
const button = (cls, label, on) => {
  const b = el('button', cls, label);
  b.type = 'button';
  b.addEventListener('click', on);
  return b;
};

/* fills `list` with one row per role; `onChange` runs after a choice counts, `onSaid` hears Hear it */
export function setupRoles({ list, invoke, Channel, tell, onChange = () => {}, onSaid = () => {} }) {
  let data = { roles: [], tried: [] }, open = null, copying = null;

  const change = p => p.then(() => { onChange(); return refresh(); }, tell);

  function current(r) {
    if (r.role === 'voice') {
      const v = r.choices.find(c => c.id === r.current);
      if (!v) return 'Kokoro, fetched the first time something is read aloud';
      return r.speaker ? `${v.folder}, ${speakerName(r.speaker)}` : v.folder;
    }
    if (r.current) return r.current;
    return r.role === 'talk-spoken' ? 'The same as typed questions' : 'None chosen';
  }

  function voiceExtras(r, li) {
    const v = r.choices.find(c => c.id === r.current);
    if (v && v.speakers.length > 1) {
      const id = `speaker-${list.id || 'roles'}`;
      const label = el('label', 'speaker-label', 'Speaker');
      label.htmlFor = id;
      const pick = el('select', 'speaker');
      pick.id = id;
      for (const s of v.speakers) {
        const o = el('option', null, speakerName(s));
        o.value = s;
        o.selected = s === (r.speaker || v.default_speaker);
        pick.append(o);
      }
      pick.addEventListener('change', () => change(invoke('use_voice', { id: v.id, speaker: pick.value })));
      const line = el('div', 'speaker-line');
      line.append(label, pick);
      li.append(line);
    }
    if (v) {
      const hear = button('act hear', 'Hear it', () => {
        const on = new Channel();
        on.onmessage = onSaid;
        const speaker = li.querySelector('select.speaker')?.value || r.speaker || null;
        invoke('hear_voice', { id: v.id, speaker, on }).catch(tell);
      });
      const acts = el('div', 'acts');
      acts.append(hear);
      li.append(acts);
    }
    if (data.tried.length) {
      li.append(el('p', 'meta tried-title', 'Voices you tried on this computer. Use copies one into your models folder; the original stays.'));
      const ul = el('ul', 'options');
      for (const t of data.tried) {
        const row = el('li', 'option-row');
        row.dataset.id = t.id;
        const busy = copying === t.id;
        const b = button('act', busy ? 'Copying…' : `Use, ${size(t.size)}`, () => {
          copying = t.id;
          draw();
          change(invoke('copy_voice', { id: t.id })).finally(() => { copying = null; draw(); });
        });
        b.disabled = !!copying;
        row.append(el('span', 'name', t.folder), b);
        ul.append(row);
      }
      li.append(ul);
    }
  }

  function row(r) {
    const li = el('li', 'task');
    li.dataset.role = r.role;
    const top = el('div', 'top');
    const name = el('span', 'name', NAME[r.role] || r.role);
    const toggle = button('act', open === r.role ? 'Done' : 'Change', () => {
      open = open === r.role ? null : r.role;
      draw();
      // the choices open below the row: bring them into the card's view
      if (open) list.querySelector(`.task[data-role="${open}"]`)?.scrollIntoView({ block: 'start' });
    });
    toggle.setAttribute('aria-expanded', String(open === r.role));
    toggle.setAttribute('aria-label', `${open === r.role ? 'Done changing' : 'Change'}: ${NAME[r.role] || r.role}`);
    top.append(name, toggle);
    li.append(top, el('p', 'meta now', current(r)));
    if (NOTE[r.role]) li.append(el('p', 'meta', NOTE[r.role]));
    if (open !== r.role) return li;
    const ul = el('ul', 'options');
    ul.setAttribute('aria-label', NAME[r.role] || r.role);
    for (const c of r.choices) {
      const b = button('option', null, () => change(r.role === 'voice'
        ? invoke('use_voice', { id: c.id, speaker: null })
        : invoke('use_for', { role: r.role, id: c.id })));
      b.dataset.id = c.id;
      b.setAttribute('aria-pressed', String(c.id === r.current));
      const bits = [size(c.size), c.fit];
      if (c.speakers.length > 1) bits.push(`${c.speakers.length} speakers`);
      b.append(el('span', 'name', r.role === 'voice' ? c.folder : c.id), el('span', 'meta', bits.join(' · ')));
      const item = el('li');
      item.append(b);
      ul.append(item);
    }
    if (!r.choices.length) ul.append(el('li', 'meta', 'Nothing on this computer can do this yet.'));
    li.append(ul);
    if (r.role === 'voice') voiceExtras(r, li);
    return li;
  }

  function draw() { list.replaceChildren(...data.roles.map(row)); }

  async function refresh() {
    try { data = await invoke('roles') || { roles: [], tried: [] }; } catch (e) { tell(e); }
    draw();
  }

  return { refresh };
}
