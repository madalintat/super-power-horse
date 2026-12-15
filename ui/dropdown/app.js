// The dropdown: one box, Ask or Draw, and one microphone for both.
// The whole conversation stays on the sheet; each answer can be read aloud.
import { HORSE, HORSE_VIEWBOX, GALLOP, STILL } from './horse.js';
import { render } from './markdown.js';
import { setupModels, setupFirstRun } from './models.js';
import { setupDrawing } from './drawing.js';
import { setupLive } from './live.js';
import { placeCard } from './place.js';
import { trace, clear } from './trace.js';
import { watchNow } from './now.js';
import { guess, aboutPicture } from './guess.js';

const { invoke, Channel } = window.__TAURI__.core;
const $ = s => document.querySelector(s);
const card = $('.card'), input = $('#q'), asked = $('.asked'), answer = $('.answer');
const sheet = $('.sheet'), past = $('.past'), turn = $('.turn'), aloud = $('.turn .aloud');
const by = $('.turn .by'), laterEl = $('.turn .later'), guessBtn = $('#guess');
const horse = $('svg.horse'), stateEl = $('.state'), detailEl = $('.detail');
const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;

let status = { kind: 'Starting', text: '' };
let lastKind = null;
let pending = null;          // a question asked before the engine was ready
let messages = [];           // the conversation, as [role, text], with `true` third on a picture drawn
let later = [];              // questions asked while a picture is drawn, as [question, spoken]
let misses = 0;              // turns in a row not caught
// a picture in the conversation, as the models read it; the picture itself goes with a question about it
const DREW = 'I drew the picture you asked for. It is on the sheet.';
const LATER = "I'll answer when the picture is done";
// how sure the speech model must be of a turn heard right after the answer
// shortcut: one fixed line from Silero's averages (clean speech 0.9 and up); measure rooms if it bites
const UNSURE = 0.7;
let current = null;          // { stopped } for the answer being written
let selftest = null;         // set only by the end-to-end check (HORSE_SELFTEST=ask:<question>)
const MAX_TURNS = 10;

/* the horse: ink and still at rest, pen blue and running at work */
horse.setAttribute('viewBox', HORSE_VIEWBOX);
const path = horse.querySelector('path');
let frame = 0, working = false, timer = null;
function setWorking(on) {
  working = on;
  horse.setAttribute('class', on ? 'horse work' : 'horse rest');
  clearInterval(timer);
  if (on && !reduce) {
    timer = setInterval(() => path.setAttribute('d', HORSE[GALLOP[frame++ % GALLOP.length]]), 85);
  } else {
    path.setAttribute('d', HORSE[on ? '7' : STILL]);
  }
}
setWorking(false);

/* the horse works while anything is being done: starting, answering, loading, downloading */
const reasons = new Set();
function busy(reason, on) {
  if (on) reasons.add(reason); else reasons.delete(reason);
  if ((reasons.size > 0) !== working) setWorking(reasons.size > 0);
}

/* the footer: what the page is doing, unless the machine is doing something it does not
   know about (loading, unloading, downloading, starting the voice), which comes first */
let own = ['Getting ready', ''], line = null;
const PAGE_KNOWS = new Set(['Listening', 'Speaking', 'Drawing']);
function foot(state, detail = '') {
  own = [state, detail];
  paint();
}
function paint() {
  // work always comes first; a failure only when the page has nothing of its own to say
  const atRest = card.dataset.state === 'rest' && card.dataset.view !== 'first';
  const machine = line && !PAGE_KNOWS.has(line.state) && (line.level === 'work' || (line.level === 'fail' && atRest));
  let [s, d] = machine ? [line.state, line.detail] : own;
  if (!machine && line && s === 'Ready' && status.kind === 'Ready') d = line.detail;
  // the states check (HORSE_SELFTEST=states:<question>) hears every change of the footer
  if (selftest?.startsWith('states') && (stateEl.textContent !== s || detailEl.textContent !== d)) invoke('selftest_step', { step: `foot ${s} ${d}` });
  stateEl.textContent = s;
  detailEl.textContent = d;
  detailEl.title = d;
  busy('machine', machine && line.level === 'work');
}

function show(s) {
  card.dataset.state = s;
}

/* the engine's state: looked at when it changes, never polled at rest */
let retry = null;            // one look again after the answer, however often the engine changes meanwhile
async function poll(st = status) {
  status = st;
  if (card.dataset.state === 'asking') {
    retry ??= setTimeout(() => { retry = null; poll(status); }, 2000);
    return;
  }
  const was = lastKind;
  lastKind = status.kind;
  if (status.kind === 'Starting') {
    busy('start', true);
    foot('Getting ready', pending ? 'Your question goes in as soon as it is' : status.text);
    return;
  }
  if (status.kind === 'Failed') {
    busy('start', false);
    // no model to talk to: the first-run sheet says what to do instead
    if (!(await first.check())) foot('Could not start', status.text);
    else first.failed(status.text);
    return;
  }
  busy('start', false);
  first.done();
  if (was !== 'Ready') shelf.refresh();
  if (selftest === 'got' && was === 'Starting') {
    selftest = 'asked';
    const ids = (await invoke('models')).map(m => m.id).join(' ');
    invoke('selftest_step', { step: `models ${ids}` });
    setTimeout(() => invoke('selftest_step', { step: 'quit' }), 1000);
  }
  // HORSE_SELFTEST=record:<seconds>: record the microphone that long, write it down, report, quit
  if (selftest?.startsWith('record:')) {
    const secs = Number(selftest.slice(7));
    selftest = 'listening';
    writeDown('From the microphone', 'record', {}, true);
    const me = hearing;
    const wait = setInterval(() => {
      if (!me.recording) return;
      clearInterval(wait);
      invoke('selftest_step', { step: 'recording' });
      setTimeout(() => me.finish(true), secs * 1000);
    }, 100);
  }
  // HORSE_SELFTEST=listen:<file>: its path given in the box, as a person would paste it
  if (selftest?.startsWith('listen:')) {
    const file = selftest.slice(7);
    selftest = 'listening';
    window.horseAsk(file);
  }
  if (selftest?.startsWith('draw:')) {
    const prompt = selftest.slice(5);
    selftest = 'drawing';
    pickMode('draw');
    drawing.start(prompt);
  }
  if (selftest?.startsWith('get:')) {
    const repo = selftest.slice(4);
    selftest = `getting:${repo}`;
    shelf.get(repo);
  }
  if (selftest?.startsWith('load:')) {
    const id = selftest.slice(5);
    selftest = `loading:${id}`;
    shelf.show();
    setTimeout(() => invoke('load', { id }), 1500);
  }
  // HORSE_SELFTEST=speak:<words>: say them, report, quit
  if (selftest?.startsWith('speak:')) {
    const words = selftest.slice(6);
    selftest = 'speaking';
    readAloud(words, false, null);
  }
  // HORSE_SELFTEST=talk: talk hands-free, report each step, quit when nothing more is said
  if (selftest === 'talk') {
    selftest = 'talking';
    talkPress();
  }
  if (selftest?.startsWith('states:')) {
    pending = selftest.slice(7);
    selftest = 'states';
  }
  if (selftest?.startsWith('ask:')) {
    pending = selftest.slice(4);
    selftest = 'asked';
  }
  if (waitingFile && status.kind === 'Ready') {
    hear(waitingFile);
  } else if (pending) {
    const q = pending;
    pending = null;
    send(q);
  } else if (card.dataset.state === 'rest' && card.dataset.view === 'ask') {
    foot('Ready', 'Ask anything');
  }
}

/* the states check: after the answer, Running now; then Unload the model from there, see it go, quit */
async function statesCheck(model) {
  const step = t => invoke('selftest_step', { step: t });
  const until = async (ok, ms = 60000) => { for (let t = 0; t < ms && !ok(); t += 250) await new Promise(r => setTimeout(r, 250)); return ok(); };
  selftest = 'states-after';
  step('done');
  await new Promise(r => setTimeout(r, 2000));
  shelf.show();
  const row = () => document.querySelector(`.running .run[data-kind="model"][data-id="${CSS.escape(model)}"]`);
  await until(() => row()?.dataset.state === 'Ready');
  step(`shelf ${row()?.querySelector('.meta')?.textContent}`);
  await new Promise(r => setTimeout(r, 3000));
  row()?.querySelector('button.act')?.click();
  step('unload');
  step((await until(() => !row())) ? 'unloaded' : 'still there');
  await new Promise(r => setTimeout(r, 3000));
  step('quit');
}

/* the app's live picture: the engine, the footer's line, Running now */
function onNow(n) {
  if (n.line) line = n.line;
  if (n.running) shelf.now(n);
  const was = JSON.stringify(status);
  if (n.engine && JSON.stringify(n.engine) !== was) poll(n.engine);
  else paint();
}

/* the conversation: a finished turn moves up the sheet, newest at the bottom */
function archive() {
  if (!['answered', 'drawn'].includes(card.dataset.state) || !(asked.textContent || answer.textContent)) return drawing.clear();
  const old = turn.cloneNode(true);
  old.className = 'turn was';
  old.querySelector('.asked').className = 'q';
  old.querySelector('.answer').className = 'a';
  old.querySelector('#hatch')?.remove();
  old.querySelector('.later')?.remove();
  const fig = old.querySelector('figure'), img = fig.querySelector('img');
  if (fig.hidden || !img || img.hidden) fig.remove(); else { fig.className = 'picture'; fig.dataset.path = drawing.path || ''; }
  // an answer still being read takes its Stop reading up with it; the new answer starts unread
  if (reading?.btn === aloud) { reading.btn = old.querySelector('.aloud'); setAloud(aloud, false); }
  else setAloud(old.querySelector('.aloud'), false);
  past.append(old);
  lighten();
  asked.textContent = '';
  answer.textContent = '';
  by.textContent = '';
  aloud.hidden = true;
  drawing.clear();
  stick = true;
}

/* a question asked while a picture is drawn: never dropped, answered when the picture is done */
function wait(q, spoken) {
  later.push([q, spoken]);
  showLater();
  foot('Drawing', LATER);
  if (selftest === 'talking') invoke('selftest_step', { step: `waiting ${q}` });
}
function showLater() {
  laterEl.textContent = later.map(l => l[0]).join('\n');
  laterEl.hidden = !later.length;
}
function nextLater() {
  if (!later.length || drawing.active || (current && !current.done)) return false;
  const [q, spoken] = later.shift();
  showLater();
  send(q, spoken);
  return true;
}

// only the last 3 pictures stay on the sheet as images (the page may show only PNG data, not
// files); older ones become a line that opens the saved file
const KEEP_PICTURES = 3;
function lighten() {
  const pics = past.querySelectorAll('figure.picture');
  for (const fig of [...pics].slice(0, -KEEP_PICTURES)) {
    const line = document.createElement('p'), open = document.createElement('button');
    line.className = 'picture-line';
    line.textContent = `Picture: ${fig.querySelector('img').alt} — `;
    open.className = 'plain'; open.type = 'button'; open.textContent = 'Open';
    const path = fig.dataset.path;
    open.addEventListener('click', () => invoke('open_picture', { path }).catch(e => foot('Not opened', String(e))));
    line.append(open);
    fig.replaceWith(line);
  }
}

let stick = true;            // follow the newest words, unless the person scrolled up to read
let anchor = 'end';          // an answer is followed as it is written; a picture or a recording's words from their start
const behind = () => card.toggleAttribute('data-behind', !stick && sheet.scrollHeight > sheet.clientHeight + 24);
function follow() {
  if (stick) sheet.scrollTop = anchor === 'start' ? turn.offsetTop - 24 : sheet.scrollHeight;
  behind();
}
sheet.addEventListener('scroll', () => {
  stick = sheet.scrollHeight - sheet.scrollTop - sheet.clientHeight < 24;
  behind();
});
new MutationObserver(follow).observe(sheet, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ['src', 'hidden'] });
$('#newest').addEventListener('click', () => { stick = true; follow(); });

/* asking: a spoken question is answered aloud too, a typed one only in words */
function send(q, spoken = false) {
  archive();
  anchor = 'end';
  // a question about the conversation's picture goes with it to the model that reads pictures
  const picture = messages.some(m => m[2]) && aboutPicture(q);
  // whole turns only, oldest first, so it always starts with a question
  messages = [...messages, ['user', q]].slice(-(MAX_TURNS * 2 - 1));
  asked.textContent = q;
  answer.textContent = '';
  show('asking');
  shelf.hide();
  busy('answer', true);
  foot('Thinking');
  clearTrace();
  const me = { stopped: false, words: '', model: '', spoken, picture };
  current = me;
  liveNow();
  const on = new Channel();
  on.onmessage = piece => {
    if (me !== current || me.stopped) return;
    if (piece.kind === 'Thinking') return foot('Thinking');
    if (piece.kind === 'Words') {
      foot('Writing', me.model);
      me.words += piece.text;
      answer.replaceChildren(render(me.words));
      return;
    }
    finish(me, piece.kind === 'Failed' ? piece.text : null);
  };
  if (spoken) voiceTurn = me;
  const said = new Channel();
  said.onmessage = v => {
    if (me !== voiceTurn) return;
    if (v.kind === 'Level') {
      me.levels = (me.levels || 0) + 1;
      me.loudest = Math.max(me.loudest || 0, v.level);
      return live.level(v.level);
    }
    if (v.kind === 'Waiting') return foot('Speaking', v.text);
    if (v.kind === 'Speaking') {
      me.speaking = true;
      busy('speak', true);
      setTalk('speaking');
      if (me.done) speakingFoot(me.model);
      if (selftest === 'talking') invoke('selftest_step', { step: 'speaking' });
      // a spoken conversation listens while the answer is said, so the person can cut in
      if (handsFree) listenAgain(true);
      return;
    }
    voiceTurn = null;
    busy('speak', false);
    // the turn listening under the voice comes into view, unless the voice failed
    const next = hearing?.overVoice ? hearing : null;
    if (!next) setTalk(null);
    if (v.kind === 'Failed' && v.text !== 'Stopped.') foot('Not said', v.text);
    else if (me.done && !me.stopped && !me.error) foot('Done', me.model);
    if (!next && nextLater()) return;
    // the talk check goes on until nothing more is said: the hands-free end quits it
    // with how often the strands were told the voice's loudness while it spoke
    if (selftest === 'talking') invoke('selftest_step', { step: `said ${v.kind} ${v.text || ''} strands ${me.levels || 0} loudest ${(me.loudest || 0).toFixed(2)}` });
    // a failed answer keeps its reason on the card, and the microphone stays off
    if (next && !me.error && (v.kind === 'Done' || v.text === 'Stopped.')) next.live();
    else if (next) next.finish(false);
    else if (v.kind === 'Done' && !me.error) listenAgain();
  };
  invoke('ask', { messages: messages.map(([r, t]) => [r, t]), on, speak: spoken, picture, voice: said }).then(m => { me.model = m || ''; }, e => {
    if (voiceTurn === me) voiceTurn = null;
    finish(me, String(e));
  });
}

function finish(me, error) {
  if (me.done) return;
  me.done = true;
  me.error = error;
  // a question with no answer is dropped, so the conversation keeps alternating
  if (me.words) messages.push(['assistant', me.words]);
  else messages.pop();
  show('answered');
  busy('answer', false);
  liveNow();
  if (me.words) {
    aloud.dataset.words = me.words;
    aloud.hidden = false;
  }
  by.textContent = me.model && me.words ? `Answered by ${me.model}` : '';
  if (selftest === 'talking') invoke('selftest_step', { step: `answered by ${me.model || '?'}${me.picture ? ' with the picture' : ''}: ${me.words.replace(/\s+/g, ' ')}` });
  if (error) {
    // the reason stays on the card, not only in the footer
    const why = document.createElement('p');
    why.className = 'why';
    why.textContent = error;
    answer.append(why);
    foot('Stopped', error);
    if (selftest === 'talking') invoke('selftest_step', { step: `Failed ${error}` }).then(() => invoke('selftest_step', { step: 'quit' }));
  } else {
    if (!me.stopped && me === voiceTurn && me.speaking) speakingFoot(me.model || '');
    else foot(me.stopped ? 'Stopped' : 'Done', me.model || '');
    const seed = (me.words.length * 7919 + Date.now()) % 100000;
    localStorage.setItem('horse.trace', String(seed));
    drawTrace(seed, true);
  }
  if (!(me === voiceTurn && me.speaking)) nextLater();
  if (selftest === 'states') statesCheck(me.model);
  if (selftest === 'asked') {
    invoke('selftest_step', { step: 'done' });
    setTimeout(() => invoke('selftest_step', { step: 'quit' }), 4000);
  }
}

/* Ask or Draw: what Enter, or the microphone, does with the words */
let mode = 'ask';
const PLACEHOLDER = { ask: 'Ask anything', draw: 'Describe a picture' };
document.querySelectorAll('.pick[data-mode]').forEach(b => b.addEventListener('click', () => {
  mode = b.dataset.mode;
  card.dataset.mode = mode;
  document.querySelectorAll('.pick[data-mode]').forEach(o => o.setAttribute('aria-pressed', String(o === b)));
  input.placeholder = PLACEHOLDER[mode];
  flip = null;
  showGuess();
  input.focus();
}));
function pickMode(m) {
  document.querySelector(`.pick[data-mode="${m}"]`)?.click();
}
const drawing = setupDrawing({
  invoke, Channel, busy, show,
  // a question waiting for the picture stays in the footer over the steps; listening shows its own
  foot: (s, d) => {
    if (hearing?.talk && !hearing.overVoice && s === 'Drawing') return;
    foot(s, later.length && s === 'Drawing' ? LATER : d);
  },
  extra: () => ({ fresh: messages.length === 0 }),
  // the picture is part of the conversation; then what was asked while it was drawn
  after: (job, p) => {
    if (p.kind === 'Done') messages = [...messages, ['user', job.asked], ['assistant', DREW, true]].slice(-(MAX_TURNS * 2));
    if (selftest === 'talking') invoke('selftest_step', { step: p.kind === 'Done' ? `drew ${p.path}` : `Not drawn ${p.text}` });
    nextLater();
  },
  // a new picture, or Again, leaves the last one in the conversation above it
  before: () => { archive(); anchor = 'start'; pending = waitingFile = null; shelf.hide(); clearTrace(); },
  // the end-to-end check (HORSE_SELFTEST=draw:<description>): report each piece, quit when done
  onPiece: p => {
    if (selftest !== 'drawing') return;
    invoke('selftest_step', { step: p.kind === 'Step' ? `step ${p.done} ${p.total} ${p.preview ? 'preview' : ''}` : `${p.kind} ${p.path || p.text || ''}` });
    if (p.kind === 'Done' || p.kind === 'Failed') setTimeout(() => invoke('selftest_step', { step: 'quit' }), 3000);
  },
});

// a recording or a video, by where it is: written down, whatever is chosen
const RECORDING = /\.(mp3|wav|ogg|oga|opus|flac|m4a|aac|wma|webm|mp4|mkv|mov|avi|m4v)$/i;
const isRecording = s => {
  const p = s.replace(/^['"]|['"]$/g, '');
  return /^(\/|~\/|file:\/\/)/.test(p) && RECORDING.test(p);
};

$('.ask').addEventListener('submit', e => {
  e.preventDefault();
  if (hearing?.talk) return hearing.finish(true);
  const q = input.value.trim();
  if (!q || card.dataset.state === 'asking') return;
  if (drawing.active && isRecording(q)) return foot('Drawing', 'Give the recording once the picture is done');
  const g = flip ? { mode: flip.to, text: q } : guess(q, mode);
  if (g.mode === 'draw' && drawing.active) return foot('Drawing', 'One picture at a time. Ask again once this one is done');
  input.value = '';
  showGuess();
  if (isRecording(q)) return hear(q);
  if (g.mode === 'draw') return drawing.start(g.text, q, g.text !== q ? `Drawing: ${g.text}` : '');
  if (g.mode === 'speak') return readThis(g.text);
  if (drawing.active) return wait(q, false);
  waitingFile = null;
  if (status.kind !== 'Ready') {
    archive();
    pending = q;
    asked.textContent = q;
    answer.textContent = '';
    show('waiting');
    foot('Getting ready', 'Your question goes in as soon as it is');
    return;
  }
  send(q);
});
// typing takes over from the voice: the hands-free conversation ends
input.addEventListener('input', () => {
  handsFree = false;
  if (hearing?.talk) hearing.finish(false);
  showGuess();
});

/* the guess, for typed words: a small label says what Enter does when it is not the choice made,
   and a click or Alt+Enter flips it back to the choice (Tab moves on, as everywhere) */
const SAYS = { ask: 'Ask it', draw: 'Draw it', speak: 'Read it aloud' };
let flip = null;             // { from: what was guessed, to: what the person chose instead }
function showGuess() {
  const t = input.value.trim(), g = guess(t, mode);
  if (flip && flip.from !== g.mode) flip = null;
  guessBtn.hidden = !t || g.mode === mode;
  guessBtn.textContent = SAYS[flip ? flip.to : g.mode];
  guessBtn.setAttribute('aria-pressed', String(!!flip));
}
function flipGuess() {
  flip = flip ? null : { from: guess(input.value.trim(), mode).mode, to: mode };
  showGuess();
  input.focus();
}
guessBtn.addEventListener('click', flipGuess);
input.addEventListener('keydown', e => {
  if (e.key === 'Enter' && e.altKey && !guessBtn.hidden) { e.preventDefault(); flipGuess(); }
});

/* "read this aloud": the words after it, or the newest answer */
function readThis(text) {
  const last = text || aloud.dataset.words || [...past.querySelectorAll('.aloud')].at(-1)?.dataset.words;
  if (!last) return foot('Nothing to read', 'Ask something first, or give the words after "read this aloud"');
  readAloud(last, !text, null);
}

/* a recording's words written down; they stay plain text */
let hearing = null;          // the recording being written down, or the question being heard
let waitingFile = null;      // a recording given before the engine was ready
const fileName = p => {
  const name = p.replace(/['"]$/, '').split('/').pop();
  try { return p.includes('file://') ? decodeURIComponent(name) : name; } catch { return name; }
};
function hear(path) {
  if (status.kind !== 'Ready') {
    archive();
    waitingFile = path;
    pending = null;  // the newest request wins
    asked.textContent = fileName(path);
    answer.textContent = '';
    show('waiting');
    return foot('Getting ready', 'Your recording goes in as soon as it is');
  }
  waitingFile = null;
  writeDown(fileName(path), 'listen_file', { path });
}

// `mic` only for the microphone check (HORSE_SELFTEST=record): the panel's microphone is Talk
function writeDown(title, command, args, mic = false) {
  archive();
  anchor = 'start';
  const me = { done: false, recording: false, mic, clock: null };
  hearing = me;
  pending = null;
  shelf.hide();
  clearTrace();
  asked.textContent = title;
  answer.textContent = '';
  show('asking');
  busy('listen', true);
  foot('Writing down', mic ? 'Opening the microphone' : title);
  const stopClock = () => { clearInterval(me.clock); me.recording = false; };
  const end = (text, error) => {
    if (me.done || me !== hearing) return;
    me.done = true;
    stopClock();
    if (selftest === 'listening') {
      invoke('selftest_step', { step: error ? `Failed ${error}` : `Done ${text}` });
      setTimeout(() => invoke('selftest_step', { step: 'quit' }), 3000);
    }
    hearing = null;
    busy('listen', false);
    show('answered');
    if (error) return foot('Not written down', error);
    answer.textContent = text || '';
    foot('Written down', text ? title : 'No speech was heard in it.');
  };
  me.finish = keep => {
    if (!me.recording) return;
    stopClock();
    invoke('finish_record', { keep });
  };
  const on = new Channel();
  on.onmessage = p => {
    if (me !== hearing) return;
    if (p.kind === 'Recording') {
      me.recording = true;
      const t0 = Date.now();
      me.clock = setInterval(() => foot('Recording', `${Math.floor((Date.now() - t0) / 1000)} s`), 250);
      return;
    }
    if (p.kind === 'Piece') {
      stopClock();
      if (selftest === 'listening') invoke('selftest_step', { step: `piece ${p.done} of ${p.total}` });
      return foot('Writing down', `${title}, piece ${p.done} of ${p.total}`);
    }
    end(p.text, p.kind === 'Failed' ? p.text : null);
  };
  invoke(command, { ...args, on }).catch(e => end(null, String(e)));
}

/* the microphone: in Ask the words are a question answered aloud, in Draw a picture */
const micBtn = $('#mic');
let voiceTurn = null;        // the answer being said out loud
let handsFree = false;       // a spoken conversation: listen again when the answer has been said
function setTalk(s) {
  if (s) card.dataset.talk = s; else delete card.dataset.talk;
  micBtn.setAttribute('aria-pressed', String(s === 'listening'));
  liveNow();
}
// while the answer is said: how to cut in, once the microphone listens under it
function speakingFoot(model) {
  foot('Speaking', hearing?.overVoice && hearing.recording ? 'Talk over it to cut in' : model);
}
function talkPress() {
  // pressed while the answer is said: it stops, and the turn listening under it is the next
  if (hearing?.overVoice) {
    invoke('stop');
    cutIn();
    return hearing.live();
  }
  if (hearing?.talk) return hearing.finish(true);  // pressed again: that was the question
  if (hearing) return;
  if (status.kind !== 'Ready') return foot('Getting ready', 'Talk once it is');
  // barge in: whatever is being written or said stops, and it listens
  if (reading) quiet();
  if ((current && !current.done) || voiceTurn) {
    invoke('stop');
    if (current && !current.done) { current.stopped = true; finish(current, null); }
    voiceTurn = null;
    busy('speak', false);
  }
  listenTurn(false);
}
// like a phone call; never over a picture, a reading, or anything else listening
// while a picture is drawn too: what is asked then waits for it, and one waiting is enough
function listenAgain(overVoice = false, note = '') {
  if (handsFree && !hearing && !reading && !later.length && card.dataset.view === 'ask') listenTurn(true, overVoice, note);
}
// the answer being said stops: the person cut in
function cutIn() {
  if (current && !current.done) { current.stopped = true; finish(current, null); }
  voiceTurn = null;
  busy('speak', false);
}
// `overVoice`: opened while the answer is said, out of sight until the voice ends or is cut into
// `note`: said in the footer for the first moments ("Didn't catch that")
function listenTurn(again, overVoice = false, note = '') {
  const me = { talk: true, again, overVoice, done: false, recording: false, cancelled: false, clock: null };
  hearing = me;
  pending = waitingFile = null;
  shelf.hide();
  const clock = () => {
    if (me.clock || !me.recording || me.overVoice) return;
    const t0 = Date.now();
    const tick = () => {
      const s = Math.floor((Date.now() - t0) / 1000);
      foot('Listening', note && s < 3 ? note : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`);
    };
    tick();
    me.clock = setInterval(tick, 250);
    if (selftest === 'talking') invoke('selftest_step', { step: 'recording' });
  };
  me.live = () => {
    me.overVoice = false;
    busy('listen', true);
    setTalk('listening');
    foot('Listening', note || (again ? 'Say the next question' : 'Opening the microphone'));
    clock();
  };
  if (!overVoice) me.live();
  const still = () => { clearInterval(me.clock); me.recording = false; card.style.removeProperty('--level'); };
  const end = (text, error, sure = 1) => {
    if (me.done || me !== hearing) return;
    me.done = true;
    still();
    hearing = null;
    busy('listen', false);
    if (card.dataset.talk !== 'speaking') setTalk(null);
    const quit = () => selftest === 'talking' && setTimeout(() => invoke('selftest_step', { step: 'quit' }), 1000);
    if (selftest === 'talking') invoke('selftest_step', { step: error ? `Failed ${error}` : `heard ${text} (sure ${sure.toFixed(2)})` });
    if (me.cancelled) { quit(); return foot('Ready', 'Ask anything'); }
    // not speech: noise the speech model made words of, or heard right after the answer and unsure;
    // never asked, and it listens once more
    if (error === "Didn't catch that." || (text && again && sure < UNSURE)) {
      if (selftest === 'talking' && !error) invoke('selftest_step', { step: `ignored ${text}` });
      if (handsFree && ++misses < 2) return listenAgain(false, "Didn't catch that. Say it again");
      handsFree = false;
      misses = 0;
      quit();
      return foot("Didn't catch that", 'So the microphone is off');
    }
    if (error || !text) {
      handsFree = false;
      quit();
      if (again && (!text || error === 'Nothing was heard.')) return foot('Ready', 'Nothing heard, so the microphone is off');
      return foot('Not heard', error || 'No speech was heard.');
    }
    misses = 0;
    // the guess, and the choice when the words arrive: Draw pressed while it listened draws them
    const g = guess(text, mode);
    if (g.mode === 'speak') {
      handsFree = false;
      return readThis(g.text);
    }
    handsFree = true;
    if (g.mode === 'draw') {
      if (drawing.active) {
        foot('Drawing', 'One picture at a time. Say it again once this one is done');
        return listenAgain();
      }
      drawing.start(g.text, text, `Drawing: ${g.text}`);
      // the conversation goes on while it draws
      return listenAgain();
    }
    // a question asked in Draw: the conversation goes on in Ask, so what follows is asked too
    if (mode === 'draw') pickMode('ask');
    if (drawing.active) return wait(text, true);
    send(text, true);
  };
  me.finish = keep => {
    // what was heard under the voice is the room and the voice: ending it cuts in instead
    if (keep && me.overVoice) return talkPress();
    if (keep) {
      if (!me.recording) return;
      still();
      setTalk('hearing');
      foot('Listening', 'Writing down what you said');
      return invoke('finish_record', { keep: true });
    }
    me.cancelled = true;
    handsFree = false;
    still();
    // one under the voice goes quietly and at once: the answer is still being said
    if (me.overVoice) {
      me.done = true;
      hearing = null;
    } else {
      setTalk(null);
      foot('Ready', 'Ask anything');
    }
    invoke('finish_record', { keep: false });
  };
  const on = new Channel();
  on.onmessage = p => {
    if (me !== hearing) return;
    if (p.kind === 'Waiting') return foot('Listening', p.text);
    if (p.kind === 'Recording') {
      if (me.cancelled) return;
      me.recording = true;
      // the microphone opens under the voice only where the person can be told from it
      if (me.overVoice) return speakingFoot(current?.model || '');
      return clock();
    }
    if (p.kind === 'CutIn') {
      cutIn();
      if (selftest === 'talking') invoke('selftest_step', { step: `cut in ${Date.now() / 1000}` });
      return me.overVoice && me.live();
    }
    if (p.kind === 'Level') {
      live.level(p.level);
      return card.style.setProperty('--level', p.level.toFixed(2));
    }
    if (p.kind === 'Piece') {
      still();
      setTalk('hearing');
      return foot('Listening', 'Writing down what you said');
    }
    end(p.kind === 'Done' ? p.text : null, p.kind === 'Failed' ? p.text : null, p.sure ?? 1);
  };
  invoke('record', { on, talk: true }).catch(e => end(null, String(e)));
}
micBtn.addEventListener('click', talkPress);

/* Read aloud: an answer said when asked for; pressed again, it stops */
let reading = null;          // { btn } for the words being read
function setAloud(btn, on) {
  if (!btn) return;
  btn.setAttribute('aria-pressed', String(on));
  btn.querySelector('span').textContent = on ? 'Stop reading' : 'Read aloud';
}
function quiet() {
  invoke('stop_speaking');
  setAloud(reading.btn, false);
  reading = null;
  busy('speak', false);
  setTalk(null);
}
function readAloud(text, isAnswer, btn) {
  if (reading) setAloud(reading.btn, false);
  if (voiceTurn) { voiceTurn = null; handsFree = false; }   // the new reading takes the voice's place
  const me = { btn };
  reading = me;
  setAloud(btn, true);
  busy('speak', true);
  setTalk('speaking');
  foot('Reading aloud', 'Getting the voice ready');
  const end = error => {
    if (me !== reading) return;
    reading = null;
    setAloud(me.btn, false);
    busy('speak', false);
    setTalk(null);
    if (error === 'Stopped.') foot('Stopped');
    else if (error) foot('Not said', error);
    else foot('Read aloud');
    if (selftest === 'speaking') {
      invoke('selftest_step', { step: error ? `Failed ${error}` : 'Done' });
      setTimeout(() => invoke('selftest_step', { step: 'quit' }), 3000);
    }
  };
  const on = new Channel();
  on.onmessage = p => {
    if (me !== reading) return;
    if (p.kind === 'Level') return live.level(p.level);
    if (p.kind === 'Waiting') return foot('Reading aloud', p.text);
    if (p.kind === 'Speaking') return foot('Reading aloud');
    end(p.kind === 'Failed' ? p.text : null);
  };
  invoke('say', { text, answer: isAnswer, on }).catch(e => end(String(e)));
}
sheet.addEventListener('click', e => {
  const btn = e.target.closest('.aloud');
  if (!btn) return;
  if (reading?.btn === btn) return invoke('stop_speaking');
  if (hearing) return;
  readAloud(btn.dataset.words, true, btn);
});

// a file dropped anywhere on the panel
window.__TAURI__.event?.listen('tauri://drag-drop', e => {
  const path = e.payload?.paths?.[0];
  if (!path || card.dataset.state === 'asking' || drawing.active || hearing) return;
  // a name that is not UTF-8 arrives with its unreadable letters replaced, so that file cannot be found
  if (path.includes('\uFFFD')) return foot('Not written down', 'This file\'s name has letters that cannot be read. Rename it and drop it again.');
  hear(path);
});

// a fresh conversation: also the way out of one grown too long for the model
$('#fresh').addEventListener('click', () => {
  handsFree = false;
  // a turn still listening belongs to the conversation being put away
  if (hearing?.talk) hearing.finish(false);
  if (voiceTurn) invoke('stop_speaking');
  if (reading) quiet();
  drawing.stop();
  drawing.clear();
  pending = waitingFile = null;
  messages = [];
  later = [];
  showLater();
  past.replaceChildren();
  answer.textContent = '';
  asked.textContent = '';
  by.textContent = '';
  aloud.hidden = true;
  show('rest');
  foot('Ready', 'Ask anything');
  input.focus();
});

const shelf = setupModels({
  invoke, Channel, busy, foot,
  // the end-to-end check (HORSE_SELFTEST=load:<id>): load a real model, see it arrive, quit
  onChange: (id, state) => {
    if (selftest !== `loading:${id}`) return;
    invoke('selftest_step', { step: `state ${state.kind}` });
    if (state.kind === 'Loaded') {
      selftest = 'loaded';
      setTimeout(() => invoke('selftest_step', { step: 'quit' }), 3000);
    }
  },
  // HORSE_SELFTEST=get:<repo>: download it for real, then list the models once the engine is back
  onFetch: (repo, ev) => {
    if (selftest !== `getting:${repo}`) return;
    if (ev.kind === 'Progress') return;
    invoke('selftest_step', { step: `fetch ${ev.kind} ${ev.text || ''}` });
    selftest = ev.kind === 'Done' ? 'got' : 'asked';
    if (ev.kind !== 'Done') setTimeout(() => invoke('selftest_step', { step: 'quit' }), 1000);
  },
});
$('#models').addEventListener('click', () => shelf.show());
$('#sheets').addEventListener('click', () => invoke('open_sheets').catch(e => foot('Not opened', String(e))));
const first = setupFirstRun({
  invoke, Channel, busy, foot,
  // the first-run check (HORSE_SELFTEST=first): say the sheet is up and what it offers
  onShow: d => {
    if (selftest !== 'first') return;
    invoke('selftest_step', { step: `first ${d.starter.models.length} models ${d.starter.size} bytes, ${d.found.length} folders found` });
  },
});
shelf.onBack = () => input.focus();

$('#stop').addEventListener('click', () => {
  handsFree = false;
  // a turn listening under the voice goes, and the voice with it
  const overVoice = hearing?.overVoice;
  if (hearing?.talk) {
    hearing.finish(false);
    if (!overVoice) return;
  }
  if (reading) return invoke('stop_speaking');
  if (voiceTurn) {
    // the app stops the voice with the words
    voiceTurn = null;
    busy('speak', false);
    setTalk(null);
    invoke('stop');
    if (current && !current.done) { current.stopped = true; finish(current, null); }
    return foot('Stopped', current?.model || '');
  }
  if (drawing.active) return drawing.stop();
  if (hearing?.recording) return hearing.finish(true);
  if (hearing) return invoke('stop_listen');
  if (!current) return;
  current.stopped = true;
  invoke('stop');
  finish(current, null);
});

/* closing: Esc, or a click anywhere outside the card; a hidden panel never listens again */
// put away: a turn still listening is thrown away, and nothing listens again
// a question waiting for the picture goes too: nothing is asked or said with the panel hidden
const putAway = () => { handsFree = false; later = []; showLater(); if (hearing?.talk) hearing.finish(false); };
const hide = () => { putAway(); invoke('hide_panel'); };
window.__TAURI__.event?.listen('panel-hidden', putAway);
addEventListener('keydown', e => {
  if (e.key === 'Escape' && hearing?.talk && !hearing.overVoice) return hearing.finish(false);
  if (e.key === 'Escape' && !shelf.back()) hide();
  if (e.code === 'Space' && e.ctrlKey && card.dataset.view === 'ask') {
    e.preventDefault();
    talkPress();
  }
});
addEventListener('mousedown', e => { if (!card.contains(e.target)) hide(); });
// put away by the hotkey or `horse toggle`, if the page is told
document.addEventListener('visibilitychange', () => { if (document.hidden) putAway(); });
addEventListener('focus', () => input.focus());

/* the live strands: listening, speaking, or thinking and writing */
const live = setupLive($('#live'), card, reduce);
function liveNow() {
  const t = card.dataset.talk;
  live.set(t === 'listening' ? 'listen' : t === 'speaking' ? 'speak' : t === 'hearing' || (current && !current.done) ? 'think' : null);
}

/* the trace: each answer leaves its own pen drawing on the sheet */
const canvas = $('#trace');
const clearTrace = () => clear(canvas);
const drawTrace = (seed, animate) => trace(canvas, seed, animate && !reduce);
const saved = Number(localStorage.getItem('horse.trace'));
drawTrace(saved || 1878, false);

/* used by the end-to-end check */
window.horseAsk = q => { input.value = q; $('.ask').requestSubmit(); };

input.focus();
placeCard(card, invoke);
// a page started again (a reload) must not leave a recording on that it cannot see
invoke('finish_record', { keep: false });
invoke('selftest_step', { step: 'start' }).then(t => { selftest = t; })
  .finally(async () => {
    try { await poll(await invoke('status')); } catch { await poll({ kind: 'Failed', text: 'The app is not answering.' }); }
    watchNow(invoke, Channel, onNow);
  });
