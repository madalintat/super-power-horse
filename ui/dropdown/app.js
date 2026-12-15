// The dropdown: one box; the answer is written onto the sheet while the horse runs.
import { HORSE, HORSE_VIEWBOX, GALLOP, STILL } from './horse.js';
import { render } from './markdown.js';
import { setupModels, setupFirstRun } from './models.js';
import { setupDrawing } from './drawing.js';
import { placeCard } from './place.js';
import { trace, clear } from './trace.js';

const { invoke, Channel } = window.__TAURI__.core;
const $ = s => document.querySelector(s);
const card = $('.card'), input = $('#q'), asked = $('.asked'), answer = $('.answer');
const horse = $('svg.horse'), stateEl = $('.state'), detailEl = $('.detail');
const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;

let status = { kind: 'Starting', text: '' };
let lastKind = null;
let pending = null;          // a question asked before the engine was ready
let messages = [];           // the conversation, as [role, text]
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

function foot(state, detail = '') {
  stateEl.textContent = state;
  detailEl.textContent = detail;
}

function show(s) {
  card.dataset.state = s;
}

/* the engine's state */
async function poll() {
  try { status = await invoke('status'); } catch { status = { kind: 'Failed', text: 'The app is not answering.' }; }
  if (card.dataset.state === 'asking') return setTimeout(poll, 2000);
  const was = lastKind;
  lastKind = status.kind;
  if (status.kind === 'Starting') {
    busy('start', true);
    foot('Getting ready', pending ? 'Your question goes in as soon as it is' : status.text);
    return setTimeout(poll, 400);
  }
  if (status.kind === 'Failed') {
    busy('start', false);
    // no model to talk to: the first-run sheet says what to do instead
    if (!(await first.check())) foot('Could not start', status.text);
    else first.failed(status.text);
    return setTimeout(poll, 2000);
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
    pickMode('listen');
    record();
    const me = hearing;
    const wait = setInterval(() => {
      if (!me.recording) return;
      clearInterval(wait);
      invoke('selftest_step', { step: 'recording' });
      setTimeout(() => me.finish(true), secs * 1000);
    }, 100);
  }
  // HORSE_SELFTEST=listen:<file>: write a real recording down, report, quit
  if (selftest?.startsWith('listen:')) {
    const file = selftest.slice(7);
    selftest = 'listening';
    pickMode('listen');
    hear(file);
  }
  if (selftest?.startsWith('draw:')) {
    const prompt = selftest.slice(5);
    selftest = 'drawing';
    document.querySelector('.pick[data-mode="draw"]').click();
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
    pickMode('speak');
    say(words);
  }
  // HORSE_SELFTEST=talk:<turns>: talk that many turns hands-free, report each step, quit
  if (selftest?.startsWith('talk:')) {
    turnsLeft = Number(selftest.slice(5));
    selftest = 'talking';
    if (turnsLeft > 1) $('#keep').click();
    talkPress();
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
  setTimeout(poll, 2000);
}

/* asking */
function send(q, spoken = false) {
  // a conversation started by voice is answered aloud until New, or until the voice is turned off
  if (spoken && voice === null) setVoice(true);
  // whole turns only, oldest first, so it always starts with a question
  messages = [...messages, ['user', q]].slice(-(MAX_TURNS * 2 - 1));
  asked.textContent = q;
  answer.textContent = '';
  show('asking');
  shelf.hide();
  busy('answer', true);
  foot('Thinking');
  clearTrace();
  const me = { stopped: false, words: '', model: '' };
  current = me;
  const on = new Channel();
  on.onmessage = piece => {
    if (me !== current || me.stopped) return;
    if (piece.kind === 'Thinking') return foot('Thinking');
    if (piece.kind === 'Words') {
      foot('Writing', me.model);
      me.words += piece.text;
      answer.replaceChildren(render(me.words));
      $('.sheet').scrollTop = $('.sheet').scrollHeight;
      return;
    }
    finish(me, piece.kind === 'Failed' ? piece.text : null);
  };
  const aloud = voice === true;
  if (aloud) voiceTurn = me;
  const said = new Channel();
  said.onmessage = v => {
    if (me !== voiceTurn) return;
    if (v.kind === 'Waiting') return foot('Speaking', v.text);
    if (v.kind === 'Speaking') {
      me.speaking = true;
      busy('speak', true);
      setTalk('speaking');
      if (me.done) foot('Speaking', me.model);
      if (selftest === 'talking') invoke('selftest_step', { step: 'speaking' });
      return;
    }
    voiceTurn = null;
    busy('speak', false);
    setTalk(null);
    if (v.kind === 'Failed' && v.text !== 'Stopped.') foot('Not said', v.text);
    else if (me.done && !me.stopped) foot('Done', me.model);
    if (selftest === 'talking') {
      invoke('selftest_step', { step: `said ${v.kind} ${v.text || ''}` });
      if (--turnsLeft <= 0) {
        keepOn(false);
        setTimeout(() => invoke('selftest_step', { step: 'quit' }), 2000);
      }
    }
    // never over a picture being drawn or something else already listening or speaking
    if (v.kind === 'Done' && keepTalking && !hearing && !drawing.active && !speakingNow) listenTurn();
  };
  invoke('ask', { messages: messages.slice(), on, speak: aloud, voice: said }).then(m => { me.model = m || ''; }, e => {
    if (voiceTurn === me) voiceTurn = null;
    finish(me, String(e));
  });
}

function finish(me, error) {
  if (me.done) return;
  me.done = true;
  // a question with no answer is dropped, so the conversation keeps alternating
  if (me.words) messages.push(['assistant', me.words]);
  else messages.pop();
  show('answered');
  busy('answer', false);
  if (error) {
    foot('Stopped', error);
    if (selftest === 'talking') invoke('selftest_step', { step: `Failed ${error}` }).then(() => invoke('selftest_step', { step: 'quit' }));
  } else {
    foot(me.stopped ? 'Stopped' : me === voiceTurn && me.speaking ? 'Speaking' : 'Done', me.model || '');
    const seed = (me.words.length * 7919 + Date.now()) % 100000;
    localStorage.setItem('horse.trace', String(seed));
    drawTrace(seed, true);
  }
  if (selftest === 'asked') {
    invoke('selftest_step', { step: 'done' });
    setTimeout(() => invoke('selftest_step', { step: 'quit' }), 4000);
  }
}

/* Ask or Draw: what Enter does with the words */
let mode = 'ask';
const PLACEHOLDER = { ask: 'What do you want?', draw: 'Describe a picture', listen: 'Drop a recording, or paste its path', speak: 'Type something to hear it' };
document.querySelectorAll('.pick[data-mode]').forEach(b => b.addEventListener('click', () => {
  mode = b.dataset.mode;
  card.dataset.mode = mode;
  document.querySelectorAll('.pick[data-mode]').forEach(o => o.setAttribute('aria-pressed', String(o === b)));
  input.placeholder = PLACEHOLDER[mode];
  input.focus();
}));
const drawing = setupDrawing({
  invoke, Channel, busy, foot, show,
  // the end-to-end check (HORSE_SELFTEST=draw:<description>): report each piece, quit when done
  onPiece: p => {
    if (selftest !== 'drawing') return;
    invoke('selftest_step', { step: p.kind === 'Step' ? `step ${p.done} ${p.total} ${p.preview ? 'preview' : ''}` : `${p.kind} ${p.path || p.text || ''}` });
    if (p.kind === 'Done' || p.kind === 'Failed') setTimeout(() => invoke('selftest_step', { step: 'quit' }), 3000);
  },
});

$('.ask').addEventListener('submit', e => {
  e.preventDefault();
  if (hearing?.talk) return hearing.finish(true);
  const q = input.value.trim();
  if (!q || card.dataset.state === 'asking' || drawing.active) return;
  if (mode === 'listen') {
    input.value = '';
    return hear(q);
  }
  if (mode === 'speak') {
    input.value = '';
    return say(q);
  }
  if (mode === 'draw') {
    input.value = '';
    pending = null;  // the newer request wins; never answer over a drawing
    waitingFile = null;
    shelf.hide();
    clearTrace();
    return drawing.start(q);
  }
  drawing.clear();
  input.value = '';
  waitingFile = null;
  if (status.kind !== 'Ready') {
    pending = q;
    asked.textContent = q;
    answer.textContent = '';
    show('waiting');
    foot('Getting ready', 'Your question goes in as soon as it is');
    return;
  }
  send(q);
});

/* Listen: a recording's words written down; they stay plain text */
let hearing = null;          // the recording being written down
let waitingFile = null;      // a recording given before the engine was ready
function hear(path) {
  if (status.kind !== 'Ready') {
    waitingFile = path;
    pending = null;  // the newest request wins
    asked.textContent = path.split('/').pop();
    answer.textContent = '';
    show('waiting');
    return foot('Getting ready', 'Your recording goes in as soon as it is');
  }
  waitingFile = null;
  writeDown(path.split('/').pop(), 'listen_file', { path });
}

/* the microphone: on until Stop (written down) or Cancel (thrown away) */
function record() {
  writeDown('From the microphone', 'record', {}, true);
}

function writeDown(title, command, args, mic = false) {
  const me = { done: false, recording: false, mic, clock: null };
  hearing = me;
  pending = null;
  drawing.clear();
  shelf.hide();
  clearTrace();
  asked.textContent = title;
  answer.textContent = '';
  show('asking');
  busy('listen', true);
  foot('Listening', mic ? 'Opening the microphone' : 'Getting the speech model ready');
  const stopClock = () => { clearInterval(me.clock); me.recording = false; delete card.dataset.recording; };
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
    if (me.cancelled) {
      asked.textContent = '';
      show('rest');
      foot('Ready', 'Ask anything');
      return input.focus();
    }
    show('answered');
    if (error) return foot('Not written down', error);
    answer.textContent = text || '';
    foot('Written down', text ? (mic ? '' : title) : 'No speech was heard in it.');
  };
  me.finish = keep => {
    if (!me.recording) return;
    stopClock();
    me.cancelled = !keep;
    foot('Listening', 'Getting the speech model ready');
    invoke('finish_record', { keep });
  };
  const on = new Channel();
  on.onmessage = p => {
    if (me !== hearing) return;
    if (p.kind === 'Recording') {
      me.opened = true;
      if (me.cancelled) return;
      me.recording = true;
      card.dataset.recording = 'yes';
      const t0 = Date.now();
      const tick = () => {
        const s = Math.floor((Date.now() - t0) / 1000);
        foot('Recording', `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`);
      };
      tick();
      me.clock = setInterval(tick, 250);
      return;
    }
    if (p.kind === 'Piece') {
      stopClock();  // the recording is over (Stop, or the app's time limit): now it is written down
      if (selftest === 'listening') invoke('selftest_step', { step: `piece ${p.done} of ${p.total}` });
      return foot('Listening', `Piece ${p.done} of ${p.total}`);
    }
    end(p.text, p.kind === 'Failed' ? p.text : null);
  };
  invoke(command, { ...args, on }).catch(e => end(null, String(e)));
}
/* Talk: say a question, hear the answer said back */
const micBtn = $('#mic'), keepBtn = $('#keep'), voiceBtn = $('#voice');
let voice = null;            // this conversation's voice: null (never spoken in), true, or false (turned off)
let voiceTurn = null;        // the answer being said out loud
let keepTalking = false;     // listen again when an answer has been said
let turnsLeft = 0;           // the talk check's turns
function setTalk(s) {
  if (s) card.dataset.talk = s; else delete card.dataset.talk;
  micBtn.setAttribute('aria-pressed', String(s === 'listening'));
}
function setVoice(v) {
  voice = v;
  if (v === null) delete card.dataset.voice; else card.dataset.voice = v ? 'on' : 'off';
  voiceBtn.setAttribute('aria-pressed', String(!!v));
  voiceBtn.setAttribute('aria-label', v ? 'Voice on' : 'Voice off');
  voiceBtn.title = v ? 'Answers in this conversation are said out loud. Press to turn the voice off.' : 'The voice is off. Press to hear the answers again.';
}
function keepOn(on) {
  keepTalking = on;
  keepBtn.setAttribute('aria-pressed', String(on));
}
function talkPress() {
  if (hearing?.talk) return hearing.finish(true);  // pressed again: that was the question
  if (hearing || drawing.active || speakingNow) return;
  if (status.kind !== 'Ready') return foot('Getting ready', 'Talk once it is');
  // barge in: whatever is being written or said stops, and it listens
  if ((current && !current.done) || voiceTurn) {
    invoke('stop');
    if (current && !current.done) { current.stopped = true; finish(current, null); }
    voiceTurn = null;
    busy('speak', false);
  }
  listenTurn();
}
function listenTurn() {
  const me = { talk: true, done: false, recording: false, opened: false, cancelled: false, clock: null };
  hearing = me;
  pending = waitingFile = null;
  drawing.clear();
  shelf.hide();
  busy('listen', true);
  setTalk('listening');
  foot('Listening', 'Opening the microphone');
  const quiet = () => { clearInterval(me.clock); me.recording = false; card.style.removeProperty('--level'); };
  const end = (text, error) => {
    if (me.done || me !== hearing) return;
    me.done = true;
    quiet();
    hearing = null;
    busy('listen', false);
    if (card.dataset.talk !== 'speaking') setTalk(null);
    if (selftest === 'talking') {
      invoke('selftest_step', { step: error ? `Failed ${error}` : `heard ${text}` });
      if (error || !text) setTimeout(() => invoke('selftest_step', { step: 'quit' }), 1000);
    }
    if (me.cancelled) return foot('Ready', 'Ask anything');
    if (error) return foot('Not heard', error);
    if (!text) return foot('Not heard', 'No speech was heard.');
    send(text, true);
  };
  me.finish = keep => {
    if (keep) {
      if (!me.recording) return;
      quiet();
      setTalk('hearing');
      foot('Listening', 'Writing down what you said');
      return invoke('finish_record', { keep: true });
    }
    me.cancelled = true;
    quiet();
    setTalk(null);
    foot('Ready', 'Ask anything');
    invoke('finish_record', { keep: false });
  };
  const on = new Channel();
  on.onmessage = p => {
    if (me !== hearing) return;
    if (p.kind === 'Recording') {
      me.opened = true;
      if (me.cancelled) return;
      me.recording = true;
      const t0 = Date.now();
      const tick = () => {
        const s = Math.floor((Date.now() - t0) / 1000);
        foot('Listening', `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`);
      };
      tick();
      me.clock = setInterval(tick, 250);
      if (selftest === 'talking') invoke('selftest_step', { step: 'recording' });
      return;
    }
    if (p.kind === 'Level') return card.style.setProperty('--level', p.level.toFixed(2));
    if (p.kind === 'Piece') {
      quiet();
      setTalk('hearing');
      return foot('Listening', 'Writing down what you said');
    }
    end(p.kind === 'Done' ? p.text : null, p.kind === 'Failed' ? p.text : null);
  };
  invoke('record', { on, talk: true }).catch(e => end(null, String(e)));
}
micBtn.addEventListener('click', talkPress);
keepBtn.addEventListener('click', () => keepOn(!keepTalking));
voiceBtn.addEventListener('click', () => {
  setVoice(!voice);
  if (voice || !voiceTurn) return;
  invoke('stop_speaking');
  voiceTurn = null;
  busy('speak', false);
  if (card.dataset.talk === 'speaking') setTalk(null);
});

function pickMode(m) {
  document.querySelector(`.pick[data-mode="${m}"]`)?.click();
}
// a file dropped anywhere on the panel
window.__TAURI__.event?.listen('tauri://drag-drop', e => {
  const path = e.payload?.paths?.[0];
  if (!path || card.dataset.state === 'asking' || drawing.active) return;
  pickMode('listen');
  hear(path);
});

/* Speak: the words typed in the box, said out loud */
let speakingNow = null;      // the words being said
function say(text) {
  const me = { done: false };
  speakingNow = me;
  pending = waitingFile = null;
  drawing.clear();
  shelf.hide();
  clearTrace();
  asked.textContent = text;
  answer.textContent = '';
  show('asking');
  busy('speak', true);
  foot('Speaking', 'Getting the voice ready');
  const end = error => {
    if (me.done || me !== speakingNow) return;
    me.done = true;
    speakingNow = null;
    busy('speak', false);
    show('answered');
    if (error === 'Stopped.') foot('Stopped');
    else if (error) foot('Not said', error);
    else foot('Said');
    input.focus();
    if (selftest === 'speaking') {
      invoke('selftest_step', { step: error ? `Failed ${error}` : 'Done' });
      setTimeout(() => invoke('selftest_step', { step: 'quit' }), 3000);
    }
  };
  const on = new Channel();
  on.onmessage = p => {
    if (me !== speakingNow) return;
    if (p.kind === 'Waiting') return foot('Speaking', p.text);
    if (p.kind === 'Speaking') return foot('Speaking');
    end(p.kind === 'Failed' ? p.text : null);
  };
  invoke('say', { text, on }).catch(e => end(String(e)));
}

// a fresh conversation: also the way out of one grown too long for the model
$('#record').addEventListener('click', () => {
  if (card.dataset.state === 'asking' || drawing.active) return;
  input.value = '';
  record();
});
$('#cancel').addEventListener('click', () => hearing?.finish(false));

$('#fresh').addEventListener('click', () => {
  // a turn still listening belongs to the conversation being put away
  if (hearing?.talk) hearing.finish(false);
  if (voiceTurn) invoke('stop_speaking');
  setVoice(null);
  drawing.clear();
  pending = waitingFile = null;
  messages = [];
  answer.textContent = '';
  asked.textContent = '';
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
$('#sheets').addEventListener('click', () => invoke('open_sheets'));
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
  if (hearing?.talk) return hearing.finish(false);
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
  if (speakingNow) return invoke('stop_speaking');
  if (hearing?.recording) return hearing.finish(true);
  // before the microphone is on, Stop means never mind
  if (hearing?.mic && !hearing.opened) { hearing.cancelled = true; return invoke('finish_record', { keep: false }); }
  if (hearing) return invoke('stop_listen');
  if (!current) return;
  current.stopped = true;
  invoke('stop');
  finish(current, null);
});

/* closing: Esc, or a click anywhere outside the card */
addEventListener('keydown', e => {
  if (e.key === 'Escape' && hearing?.talk) return hearing.finish(false);
  if (e.key === 'Escape' && !shelf.back()) invoke('hide_panel');
  if (e.code === 'Space' && e.ctrlKey && card.dataset.view === 'ask') {
    e.preventDefault();
    if (mode !== 'ask') pickMode('ask');
    talkPress();
  }
});
addEventListener('mousedown', e => { if (!card.contains(e.target)) invoke('hide_panel'); });
addEventListener('focus', () => input.focus());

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
invoke('selftest_step', { step: 'start' }).then(t => { selftest = t; }).finally(poll);
