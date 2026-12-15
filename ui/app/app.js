// The full app: the stack of sheets, the open sheet, its facts, and This computer.
// Everything a sheet holds is shown as text or a picture, never parsed as HTML.
import { HORSE, HORSE_VIEWBOX, STILL, GALLOP } from '../horse.js';
import { render } from '../markdown.js';
import { trace } from '../trace.js';
import { setupBoard, NAME } from '../roles.js';
import { watchNow, drawRunning as drawInMemory } from '../now.js';
import { setupMore, afterRestart } from '../more.js';

const { invoke, Channel } = window.__TAURI__.core;
const $ = s => document.querySelector(s);
const el = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
const stack = $('.stack'), body = $('.sheet .body'), facts = $('.facts');
const confirmBox = $('.confirm');

const horse = $('svg.horse');
horse.setAttribute('viewBox', HORSE_VIEWBOX);
horse.querySelector('path').setAttribute('d', HORSE[STILL]);

let sheets = [], openId = null;
const pictures = new Map();  // sheet id -> data URL of its picture

const DID = { ask: 'Asked', draw: 'Drawn', listen: 'Heard', speak: 'Said' };
const GB = 2 ** 30;
const gb = b => { const g = b / GB; return g >= 10 || g % 1 < 0.05 ? g.toFixed(0) : g.toFixed(1); };

function when(secs) {
  const d = new Date(secs * 1000), now = new Date();
  const day = x => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((day(now) - day(d)) / 864e5);
  const time = d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  if (days === 0) return `Today, ${time}`;
  if (days === 1) return 'Yesterday';
  if (days < 7) return d.toLocaleDateString([], { weekday: 'long' });
  return d.toLocaleDateString([], { day: 'numeric', month: 'short', year: days > 300 ? 'numeric' : undefined });
}

function seconds(ms) {
  const s = Math.max(1, Math.round(ms / 1000));
  if (s < 90) return `${s} second${s === 1 ? '' : 's'}`;
  return `${Math.round(s / 60)} minutes`;
}

// `name`: one of the sheet's pictures, its first when not given
async function picture(s, name = s.files?.[0]) {
  if (!name) return null;
  const k = `${s.id}/${name}`;
  if (!pictures.has(k)) {
    const b64 = await invoke('sheet_file', { id: s.id, name }).catch(() => null);
    pictures.set(k, b64 ? `data:image/png;base64,${b64}` : null);
  }
  return pictures.get(k);
}

/* the stack */
async function load(want, focus = false) {
  focus ||= stack.contains(document.activeElement);
  sheets = await invoke('list_sheets').catch(() => []);
  document.body.dataset.sheets = sheets.length ? 'yes' : 'no';
  $('.empty').hidden = sheets.length > 0;
  stack.hidden = !sheets.length;
  // shortcut: every picture is read for its thumbnail; fine for hundreds, page the stack past that
  stack.replaceChildren(...sheets.map(s => {
    const thumb = s.kind === 'draw' ? el('img', { alt: '' }) : el('canvas', { ariaHidden: 'true' });
    const li = el('li', { role: 'option', tabIndex: -1 }, thumb, el('div', {}, el('b', { textContent: s.title || DID[s.kind] }), el('span', { textContent: `${DID[s.kind]}, ${when(s.created)}` })));
    li.dataset.id = s.id;
    li.addEventListener('click', () => show(s.id, true));
    if (s.kind === 'draw') picture(s).then(src => { if (src) thumb.src = src; });
    return li;
  }));
  stack.querySelectorAll('canvas').forEach((c, i) => trace(c, sheets.filter(s => s.kind !== 'draw')[i].seed, false, { count: 22, alpha: 0.9 }));
  const next = sheets.find(s => s.id === want) ?? sheets[0];
  if (next) await show(next.id, focus);
  else { body.replaceChildren(); facts.replaceChildren(); openId = null; }
}

stack.addEventListener('keydown', e => {
  const items = [...stack.children], i = items.findIndex(li => li.dataset.id === openId);
  const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: items.length - 1 }[e.key];
  if (to === undefined || !items[to]) return;
  e.preventDefault();
  show(items[to].dataset.id, true);
});

/* the open sheet */
async function show(id, focus) {
  const s = sheets.find(x => x.id === id);
  if (!s) return;
  openId = id;
  document.body.dataset.view = 'sheet';
  closeConfirm(false);
  for (const li of stack.children) {
    const on = li.dataset.id === id;
    li.setAttribute('aria-selected', String(on));
    li.tabIndex = on ? 0 : -1;
    if (on && focus) li.focus();
  }
  const q = t => el('p', { className: 'q', textContent: t });
  const kids = [];
  const fig = (alt, name) => {
    const img = el('img', { alt });
    picture(s, name).then(src => { if (src && openId === id) img.src = src; });
    return el('figure', { className: 'picture' }, img);
  };
  // a conversation, pictures drawn in it in their place
  if (s.kind === 'ask' || s.turns.length) {
    s.turns.forEach(([role, text], i) => kids.push(
      role === 'user' ? q(text)
        : role === 'picture' ? fig(s.turns[i - 1]?.[1] ?? '', text)
          : el('div', { className: 'a' }, render(text))));
  } else if (s.kind === 'draw') {
    kids.push(q(s.prompt), fig(s.prompt));
  } else if (s.kind === 'listen') {
    kids.push(q(s.title), el('p', { className: 'a', textContent: s.text }));
  } else {
    kids.push(q('Said out loud'), el('p', { className: 'a', textContent: s.prompt }));
  }
  body.replaceChildren(...kids);
  const tr = $('.sheet .tr');
  tr.hidden = s.kind === 'draw';
  if (!tr.hidden) trace(tr, s.seed, false, { count: 110, alpha: 0.5 });
  $('.sheet').scrollTop = 0;

  const answers = s.turns.filter(t => t[0] === 'assistant').length;
  const what = {
    ask: answers === 1 ? 'A question and its answer' : `A conversation, ${answers} answers`,
    draw: 'A picture, also saved in Pictures',
    listen: 'The words of a recording; the recording itself is not kept',
    speak: 'Words said out loud',
  }[s.kind];
  const by = { ask: 'Answered by', listen: 'Written down by', draw: 'Drawn by', speak: 'Said by' }[s.kind];
  const rows = [['What', what], ['When', new Date(s.created * 1000).toLocaleString([], { dateStyle: 'long', timeStyle: 'short' })]];
  if (s.model) rows.push([by, s.model]);
  if (s.took_ms) rows.push([s.kind === 'ask' ? 'The last answer took' : 'It took', seconds(s.took_ms)]);
  facts.replaceChildren(...rows.map(([k, v]) => el('div', {}, el('dt', { textContent: k }), el('dd', { textContent: v }))));
}

/* deleting: asked first, inside the page */
const del = $('#delete');
function closeConfirm(refocus) {
  confirmBox.hidden = true;
  del.hidden = false;
  if (refocus) del.focus();
}
del.addEventListener('click', () => {
  del.hidden = true;
  $('#confirm-q').textContent = 'Delete this sheet? It is gone for good.';
  confirmBox.hidden = false;
  $('#keep').focus();
});
$('#keep').addEventListener('click', () => closeConfirm(true));
confirmBox.addEventListener('keydown', e => { if (e.key === 'Escape') { e.preventDefault(); closeConfirm(true); } });
$('#yes').addEventListener('click', async () => {
  const i = sheets.findIndex(s => s.id === openId);
  try {
    await invoke('delete_sheet', { id: openId });
  } catch (e) {
    $('#confirm-q').textContent = `It could not be deleted: ${e}`;
    return;
  }
  for (const k of pictures.keys()) if (k.startsWith(`${openId}/`)) pictures.delete(k);
  const after = sheets[i + 1] ?? sheets[i - 1];
  await load(after?.id);
  (stack.querySelector('[aria-selected="true"]') ?? $('#computer')).focus();
});

/* This computer */
const short = name => name.replace(/\((R|TM)\)/g, '').replace(/\s+/g, ' ').trim();
function fitBar(canvas, part) {
  const r = canvas.getBoundingClientRect(), d = devicePixelRatio || 1;
  canvas.width = r.width * d; canvas.height = r.height * d;
  const x = canvas.getContext('2d'); x.scale(d, d);
  const w = r.width, h = r.height, ink = getComputedStyle(document.documentElement).getPropertyValue('--color-pen').trim();
  x.fillStyle = ink; x.fillRect(0, 4, w * part, h - 8);
  x.strokeStyle = ink; x.lineWidth = 0.8;
  x.save(); x.beginPath(); x.rect(w * part, 4, w - w * part, h - 8); x.clip();
  for (let i = w * part - 6; i < w; i += 4) { x.beginPath(); x.moveTo(i, h - 4); x.lineTo(i + 6, 4); x.stroke(); }
  x.restore();
  x.strokeRect(0.5, 4.5, w - 1, h - 9);
}
const said = $('.said');
const tell = e => { said.textContent = String(e); };
const SAID = { Waiting: 'Getting the voice ready', Speaking: 'Speaking a short sample', Done: '' };
const board = setupBoard({
  list: $('#board-app'), invoke, Channel, tell,
  onChange: () => computer(),
  onSaid: ev => { said.textContent = SAID[ev.kind] ?? ev.text; },
});
// what a model can do, from the jobs it could be chosen for
const CAN = { talk: 'Answers', 'talk-spoken': 'Answers', quick: 'Answers', 'talk-careful': 'Answers', see: 'Reads pictures', listen: 'Writes down speech', 'voice-to-voice': 'Hears and answers aloud' };
const INPUT = { image: 'Reads pictures', audio: 'Hears sound' };
async function computer() {
  document.body.dataset.view = 'computer';
  // Get more shows what is popular the first time This computer opens
  if (!looked) { looked = true; more.search(null); }
  const roles = invoke('roles').catch(() => null);
  board.refresh();
  const [m, models, r, hidden] = await Promise.all([invoke('this_computer'), invoke('models').catch(() => []), roles, invoke('hidden_models').catch(() => [])]);
  board.models(models);
  const vram = Math.max(0, ...m.cards.map(c => c.vram));
  const big = (label, n, unit, detail = '') => el('div', {}, el('small', { textContent: label }), el('b', {}, n, el('span', { textContent: unit })), el('p', { textContent: detail }));
  const card = m.cards.find(c => c.vram === vram) ?? m.cards[0];
  const total = models.reduce((a, x) => a + x.size, 0);
  $('.hw').replaceChildren(
    vram ? big('Graphics card', gb(vram), 'GB', card.name) : big('Graphics card', 'None', '', card ? `${card.name}, shares memory` : 'Models run on the processor'),
    big('Memory', gb(m.ram), 'GB'),
    big('Processor', String(m.threads), 'threads', short(m.cpu)),
    big('Models here', String(models.length), '', `using ${gb(total)} GB`),
  );
  // shortcut: fit counts the model's files only, not its context memory
  const rows = models.map(x => {
    const part = vram ? Math.min(1, vram / x.size) : 0;
    const note = !vram ? 'Runs on the processor'
      : part >= 1 ? 'Fits on the graphics card, fast'
      : x.size <= vram + m.ram ? 'Part on the graphics card, the rest in memory, slower'
      : 'Too big for this computer';
    const can = new Set([
      ...(r?.roles || []).filter(j => j.choices.some(c => c.id === x.id)).map(j => CAN[j.role]).filter(Boolean),
      ...x.inputs.map(i => INPUT[i]).filter(Boolean),
    ]);
    const used = x.roles.map(j => NAME[j]).filter(Boolean);
    const bar = el('canvas', { ariaHidden: 'true' });
    const off = el('button', { className: 'act', type: 'button', textContent: 'Remove from list' });
    // a job uses it: the app would refuse, so the button says which job instead
    if (used.length) Object.assign(off, { disabled: true, title: `Used for ${used.join(', ')}. Choose another model for that job first.` });
    off.addEventListener('click', () => listModel(x.id, false, off));
    const fit = el('td', {}, bar, el('small', { className: 'note', textContent: note }));
    return [el('tr', {}, el('td', { textContent: x.id }), el('td', { className: 'n', textContent: `${gb(x.size)} GB` }),
      el('td', { className: 'can', textContent: [...can].join(', ') }), el('td', { className: 'used', textContent: used.join(', ') }), fit, el('td', {}, off)), bar, part];
  });
  const tbody = $('.models tbody');
  tbody.replaceChildren(...rows.map(x => x[0]));
  if (!rows.length) tbody.append(el('tr', {}, el('td', { colSpan: 6, className: 'note', textContent: 'The models are listed once the engine is ready.' })));
  rows.forEach(([, bar, part]) => fitBar(bar, part));
  $('.off-list').hidden = !hidden.length;
  $('.off-list ul').replaceChildren(...hidden.map(id => {
    const back = el('button', { className: 'act', type: 'button', textContent: 'Put back' });
    back.addEventListener('click', () => listModel(id, true, back));
    return el('li', {}, el('span', { textContent: id }), back);
  }));
}
/* off the list, or back on it: the engine starts again with the change, and the list is read once it is back */
async function listModel(id, listed, button) {
  button.disabled = true;
  try {
    await invoke('list_model', { id, listed });
  } catch (e) {
    button.disabled = false;
    return tell(e);
  }
  said.textContent = listed ? `Putting ${id} back. The engine is starting again with it.` : `Taking ${id} off the list; its files stay. The engine is starting again without it.`;
  await afterRestart(invoke);
  await computer();
}
const more = setupMore({ list: $('.more'), form: $('.machine .find'), invoke, Channel, onAdded: () => computer() });
let looked = false;
$('#computer').addEventListener('click', computer);

/* what is running now, and the memory used and free: pushed by the app as it changes */
let now = null;
function drawMemory() {
  const m = now?.memory;
  const used = (label, u, t) => el('div', {}, el('small', { textContent: label }), el('b', {}, gb(u), el('span', { textContent: `of ${gb(t)} GB used` })), el('p', { textContent: `${gb(Math.max(0, t - u))} GB free` }));
  const kids = [];
  if (m?.gpu_total) kids.push(used('Graphics card memory, now', m.gpu_used, m.gpu_total));
  if (m?.ram_total) kids.push(used('Memory, now', m.ram_used, m.ram_total));
  $('.mem').replaceChildren(...kids);
}
function drawRunning() {
  drawInMemory($('#running-app'), now, { invoke, Channel, tell });
  board.now(now);
  drawMemory();
}
drawRunning();
/* the mark says what the machine is doing on every screen; its horse runs while it works */
const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
let gallop = null;
function drawLine() {
  $('.doing-now').textContent = now?.line?.text ?? '';
  const work = now?.line?.level === 'work';
  horse.setAttribute('class', work ? 'horse work' : 'horse rest');
  if (work && !gallop && !reduce) { let f = 0; gallop = setInterval(() => horse.querySelector('path').setAttribute('d', HORSE[GALLOP[f++ % GALLOP.length]]), 85); }
  if (!work && gallop) { clearInterval(gallop); gallop = null; horse.querySelector('path').setAttribute('d', HORSE[STILL]); }
}
watchNow(invoke, Channel, n => { now = n; drawRunning(); drawLine(); });

// the keys start in the stack; opened from the dropdown's Models, on This computer
const asked = () => { if (location.hash === '#computer') computer(); };
let loading = load(undefined, true).then(asked).finally(() => { loading = null; });
window.addEventListener('hashchange', asked);
// the panel keeps making sheets while this window waits behind others;
// one load at a time, and never under a question being asked
window.addEventListener('focus', () => {
  if (loading || !confirmBox.hidden || document.body.dataset.view === 'computer') return;
  loading = load(openId).finally(() => { loading = null; });
});
