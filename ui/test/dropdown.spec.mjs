// The dropdown page, driven in a real browser with the app's commands stubbed.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { chromium } from 'playwright-core';

const ROOT = path.resolve(import.meta.dirname, '../dropdown');
// screenshots go to a scratch folder; SHOTS_TO_DOCS=1 refreshes the committed ones in docs/design/screens
const SHOTS = path.resolve(import.meta.dirname, process.env.SHOTS_TO_DOCS === '1' ? '../../docs/design/screens' : 'shots');
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' };
let server, browser, url;

before(async () => {
  server = http.createServer((req, res) => {
    const f = path.join(ROOT, decodeURIComponent(new URL(req.url, 'http://x').pathname === '/' ? '/index.html' : new URL(req.url, 'http://x').pathname));
    if (!f.startsWith(ROOT) || !fs.existsSync(f)) { res.writeHead(404); return res.end(); }
    res.writeHead(200, { 'Content-Type': TYPES[path.extname(f)] || 'application/octet-stream' });
    fs.createReadStream(f).pipe(res);
  }).listen(0, '127.0.0.1');
  await new Promise(r => server.once('listening', r));
  url = `http://127.0.0.1:${server.address().port}/`;
  browser = await chromium.launch();
  fs.mkdirSync(SHOTS, { recursive: true });
});
after(async () => { await browser?.close(); server?.close(); });

/** A page with the app's commands stubbed. `script.status` is the status list
 * returned in order (last one repeats); `script.pieces` is what `ask` plays. */
async function open(script) {
  const page = await browser.newPage({ viewport: script.viewport ?? { width: 1280, height: 800 } });
  await page.emulateMedia({ reducedMotion: script.reduce ? 'reduce' : 'no-preference' });
  await page.addInitScript(s => {
    // frames asked for, so a test can see that nothing runs at rest
    window.__raf = 0;
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = cb => { window.__raf++; return raf(cb); };
    window.__calls = [];
    window.__ch = {};
    let n = 0;
    class Channel { constructor() { this.onmessage = () => {}; } }
    window.__TAURI__ = { event: { listen: async (name, cb) => { window.__events = { ...window.__events, [name]: cb }; return () => {}; } },
      core: { Channel, invoke: async (cmd, args) => {
      window.__calls.push([cmd, args]);
      if (cmd === 'status') return window.__status ?? s.status[Math.min(n++, s.status.length - 1)];
      // the app pushes the engine's state when it changes; here the script's list plays out
      if (cmd === 'watch_now') {
        window.__ch.now = args.on;
        let last = null;
        setInterval(() => {
          const st = window.__status ?? s.status[Math.min(n++, s.status.length - 1)];
          if (JSON.stringify(st) !== last) { last = JSON.stringify(st); args.on.onmessage({ engine: st }); }
        }, 200);
        return null;
      }
      if (cmd === 'ask') {
        if (window.__replies?.ask?.error) throw window.__replies.ask.error;
        window.__ch.voice = args.voice;
        s.pieces.forEach((p, i) => setTimeout(() => args.on.onmessage(p), 60 * (i + 1)));
        return s.model ?? 'minicpm5-15b-a2.5b';
      }
      if (args && args.on) window.__ch[cmd] = args.on;
      // replies are plain data (they cross into the page as JSON):
      // { error } throws, and `plan` is looked up by repo
      // window.__replies changes a reply while the test runs
      let r = cmd in (window.__replies || {}) ? window.__replies[cmd] : (s.replies || {})[cmd];
      if (cmd === 'plan' && r) r = r[args.repo];
      if (r && r.error) throw r.error;
      return r ?? null;
    } } };
  }, script);
  await page.goto(url);
  return page;
}

const READY = { status: [{ kind: 'Ready' }], pieces: [] };
const words = (...w) => w.map(t => ({ kind: 'Words', text: t }));
const calls = (page, cmd) => page.evaluate(c => window.__calls.filter(x => x[0] === c), cmd);

test('rest state shows one box and Ready', async () => {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  assert.equal(await page.locator('input#q').count(), 1);
  assert.equal(await page.locator('#q').getAttribute('placeholder'), 'Ask anything');
  assert.equal(await page.locator('.pick[aria-pressed="true"]').innerText(), 'Ask');
  assert.deepEqual(await page.locator('.pick:disabled').allInnerTexts(), []);
  await page.screenshot({ path: `${SHOTS}/dropdown-rest.png` });
});

test('typing and Enter streams words in order', async () => {
  const page = await open({ ...READY, pieces: [...words('The sky ', 'is orange.'), { kind: 'Done' }] });
  await page.fill('#q', 'Why is the sky orange?');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.locator('.asked').innerText(), 'Why is the sky orange?');
  assert.equal(await page.locator('.answer').innerText(), 'The sky is orange.');
  const [[, args]] = await calls(page, 'ask');
  assert.deepEqual(args.messages, [['user', 'Why is the sky orange?']]);
  assert.equal(await page.inputValue('#q'), '');
  await page.waitForTimeout(1500);
  await page.screenshot({ path: `${SHOTS}/dropdown-answered.png` });
});

test('a follow up carries the conversation', async () => {
  const page = await open({ ...READY, pieces: [...words('Blue.'), { kind: 'Done' }] });
  for (const q of ['First?', 'Second?']) {
    await page.fill('#q', q);
    await page.press('#q', 'Enter');
    await page.waitForFunction(n => window.__calls.filter(c => c[0] === 'ask').length === n && document.querySelector('.card').dataset.state === 'answered', q === 'First?' ? 1 : 2);
  }
  const asks = await calls(page, 'ask');
  assert.deepEqual(asks[1][1].messages, [['user', 'First?'], ['assistant', 'Blue.'], ['user', 'Second?']]);
});

test('thinking shows Thinking, then the words', async () => {
  const page = await open({ ...READY, pieces: [{ kind: 'Thinking' }, { kind: 'Thinking' }, ...words('Done thinking.'), { kind: 'Done' }] });
  await page.fill('#q', 'Hard one');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.foot .state:text("Thinking")');
  await page.screenshot({ path: `${SHOTS}/dropdown-thinking.png` });
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.locator('.answer').innerText(), 'Done thinking.');
});

test('the answer is text, never HTML', async () => {
  const page = await open({ ...READY, pieces: [...words('<img src=x onerror="window.__pwned=1">'), { kind: 'Done' }] });
  await page.fill('#q', 'x');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.locator('.answer img').count(), 0);
  assert.equal(await page.locator('.answer').innerText(), '<img src=x onerror="window.__pwned=1">');
  assert.equal(await page.evaluate(() => window.__pwned), undefined);
});

test('Stop keeps the words and stands the horse', async () => {
  const many = words(...Array.from({ length: 40 }, (_, i) => `w${i} `));
  const page = await open({ ...READY, pieces: [...many, { kind: 'Done' }] });
  await page.fill('#q', 'Long one');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => document.querySelector('.answer').textContent.length > 6);
  await page.screenshot({ path: `${SHOTS}/dropdown-asking.png` });
  await page.click('button#stop');
  assert.equal((await calls(page, 'stop')).length, 1);
  await page.waitForSelector('.card[data-state="answered"]');
  assert.ok((await page.locator('.answer').innerText()).startsWith('w0'));
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse rest');
});

test('Esc and a click outside hide the panel', async () => {
  const page = await open(READY);
  await page.press('#q', 'Escape');
  await page.mouse.click(40, 700);
  assert.equal((await calls(page, 'hide_panel')).length, 2);
  await page.click('.card .picks');
  assert.equal((await calls(page, 'hide_panel')).length, 2);
});

test('getting ready holds the question until ready', async () => {
  const st = [{ kind: 'Starting', text: 'Downloading the engine, 12 of 647 MB' }];
  const page = await open({ status: [...st, ...st, ...st, ...st, { kind: 'Ready' }], pieces: [...words('Hi.'), { kind: 'Done' }] });
  await page.waitForSelector('.foot .state:text("Getting ready")');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Downloading the engine, 12 of 647 MB');
  await page.screenshot({ path: `${SHOTS}/dropdown-getting-ready.png` });
  await page.fill('#q', 'Early question');
  await page.press('#q', 'Enter');
  assert.equal((await calls(page, 'ask')).length, 0);
  await page.waitForSelector('.card[data-state="answered"]', { timeout: 8000 });
  assert.equal(await page.locator('.answer').innerText(), 'Hi.');
});

test('a failed start says why in plain words', async () => {
  const page = await open({ status: [{ kind: 'Failed', text: 'No models found in /home/x/models.' }], pieces: [] });
  await page.waitForSelector('.foot .state:text("Could not start")');
  assert.equal(await page.locator('.foot .detail').innerText(), 'No models found in /home/x/models.');
});

test('a failed answer leaves no lone question in the conversation', async () => {
  const page = await open({ ...READY, pieces: [{ kind: 'Failed', text: 'The engine is not running.' }] });
  await page.fill('#q', 'First?');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  await page.fill('#q', 'Second?');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'ask').length === 2);
  const asks = await calls(page, 'ask');
  assert.deepEqual(asks[1][1].messages, [['user', 'Second?']]);
});

test('a long conversation is trimmed to whole turns, starting with a question', async () => {
  const page = await open({ ...READY, pieces: [...words('A.'), { kind: 'Done' }] });
  for (let i = 0; i < 12; i++) {
    await page.fill('#q', `Q${i}`);
    await page.press('#q', 'Enter');
    await page.waitForFunction(n => window.__calls.filter(c => c[0] === 'ask').length === n && document.querySelector('.card').dataset.state === 'answered', i + 1);
  }
  const asks = await calls(page, 'ask');
  const last = asks.at(-1)[1].messages;
  assert.equal(last[0][0], 'user');
  assert.equal(last.at(-1)[1], 'Q11');
  assert.ok(last.length <= 19 && last.length % 2 === 1);
  last.forEach(([role], i) => assert.equal(role, i % 2 ? 'assistant' : 'user'));
});

test('at rest the card is just the box, and an answer grows it within the screen', async () => {
  const page = await open({ ...READY, pieces: [...words('Line. '.repeat(400)), { kind: 'Done' }] });
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.waitForSelector('.foot .state:text("Ready")');
  const rest = await page.locator('.card').boundingBox();
  assert.ok(rest.height < 200, `rest height ${rest.height}`);
  await page.fill('#q', 'Long?');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  const big = await page.locator('.card').boundingBox();
  assert.ok(big.height > rest.height && big.y + big.height <= 720 - 8, JSON.stringify(big));
});

test('markdown in an answer is formatted, and stays text', async () => {
  const md = 'Hey! A joke:\n\n**Why did the computer go to the doctor?**  \nIt caught a *virus*.\n\n- one `bug`\n- two\n\n```\nlet x = <b>1</b>;\n```\n\n## Done <img src=x onerror="window.__pwned=1">';
  const page = await open({ ...READY, pieces: [...words(md.slice(0, 20), md.slice(20)), { kind: 'Done' }] });
  await page.fill('#q', 'joke');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  const a = page.locator('.answer');
  assert.equal(await a.locator('strong').innerText(), 'Why did the computer go to the doctor?');
  assert.equal(await a.locator('em').innerText(), 'virus');
  assert.equal(await a.locator('li').count(), 2);
  assert.equal(await a.locator('li code').innerText(), 'bug');
  assert.equal(await a.locator('pre').innerText(), 'let x = <b>1</b>;');
  assert.equal(await a.locator('h3').innerText(), 'Done <img src=x onerror="window.__pwned=1">');
  assert.equal(await a.locator('img, b').count(), 0);
  assert.ok(!(await a.innerText()).includes('**'));
  await page.screenshot({ path: `${SHOTS}/dropdown-markdown.png` });
});

/* Models: a board, one line per job, with what is in memory now on top */
const GB = 2 ** 30;
const MB = 2 ** 20;
const choice = (id, size, fit, extra = {}) => ({ id, size, fit, folder: '', speakers: [], default_speaker: null, ...extra });
const MINI = choice('minicpm5-15b-a2.5b', 9.1 * GB, 'Part on the graphics card, slower');
const LFM = choice('lfm3-1.7b', 1.2 * GB, 'Fits on the graphics card, fast');
const QWEN = choice('qwen3.6-35b-a3b-fast', 21.3 * GB, 'Part on the graphics card, slower');
const ROLES = {
  roles: [
    { role: 'talk', current: MINI.id, speaker: null, choices: [MINI, LFM] },
    { role: 'talk-spoken', current: null, speaker: null, choices: [MINI, LFM] },
    { role: 'quick', current: LFM.id, speaker: null, choices: [LFM, MINI] },
    { role: 'talk-careful', current: QWEN.id, speaker: null, choices: [QWEN, MINI] },
    { role: 'see', current: QWEN.id, speaker: null, choices: [QWEN] },
    { role: 'listen', current: 'cohere-transcribe-nano', speaker: null, choices: [choice('cohere-transcribe-nano', 410 * MB, 'Runs on the processor')] },
    { role: 'voice', current: 'Kokoro-82M-F32', speaker: null, choices: [
      choice('Kokoro-82M-F32', 258 * MB, 'Runs on the processor', { folder: 'Kokoro-82M-GGUF', speakers: ['af_heart', 'am_adam', 'bf_emma'], default_speaker: 'af_heart' }),
      choice('pocket-tts-en', 203 * MB, 'Runs on the processor', { folder: 'pocket-tts-without-voice-cloning', speakers: ['alba', 'bill_boerst'] })] },
    { role: 'voice-to-voice', current: null, speaker: null, choices: [choice('LFM3-Omni-2B-Q4_K_M', 1.5 * GB, 'Fits on the graphics card, fast')] },
  ],
  tried: [choice('ZONOS3-Mini-Q8_0', 1.9 * GB, 'Runs on the processor', { folder: 'ZONOS3-Mini-GGUF', speakers: ['Savannah_en-American_F_1'], default_speaker: 'Savannah_en-American_F_1' })],
};
const SHELF = {
  roles: ROLES,
  models: [
    { id: MINI.id, size: MINI.size, roles: ['talk'], state: { kind: 'Loaded' }, inputs: [], context: 16384 },
    { id: QWEN.id, size: QWEN.size, roles: ['see', 'talk-careful'], state: { kind: 'Unloaded' }, inputs: ['image'], context: 16384 },
    { id: LFM.id, size: LFM.size, roles: ['quick'], state: { kind: 'Unloaded' }, inputs: [], context: 32768 },
  ],
};
const unload = id => ({ label: 'Unload', cmd: 'unload', id });
const RUN = {
  mini: { kind: 'model', id: MINI.id, name: `${MINI.id}, answers what you type`, state: 'Ready', progress: null, text: 'Ready, 1.0 GB on the graphics card, 8.0 GB in memory', gpu: 1 * GB, ram: 8 * GB, act: unload(MINI.id) },
  lfm: { kind: 'model', id: LFM.id, name: `${LFM.id}, quick answers`, state: 'Loading', progress: 0.42, text: 'Loading, 42%', gpu: 0, ram: 0, act: unload(LFM.id) },
  qwen: { kind: 'model', id: QWEN.id, name: `${QWEN.id}, careful answers`, state: 'Asleep', progress: null, text: 'Asleep, its memory let go; it wakes when asked', gpu: 0, ram: 0, act: unload(QWEN.id) },
  dl: { kind: 'download', id: 'models', name: 'Downloading LFM3 1.7B', state: 'Downloading', progress: 0.48, text: '310/650 MB, 10 MB/s, 34 s left', gpu: 0, ram: 0, act: { label: 'Stop', cmd: 'stop_download', id: 'models' } },
};
const MEMORY = { ram_used: 12 * GB, ram_total: 31 * GB, gpu_used: 1.4 * GB, gpu_total: 4 * GB };
const NOW = { engine: { kind: 'Ready' }, running: [RUN.mini, RUN.lfm, RUN.qwen], missing: [], memory: MEMORY, using: [] };
const push = (page, n) => page.evaluate(n => window.__ch.now.onmessage(n), { engine: { kind: 'Ready' }, missing: [], running: [], using: [], ...n });

async function openShelf(extra = {}, script = {}) {
  const page = await open({ ...READY, ...script, replies: { ...SHELF, ...extra } });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.click('button#models');
  await page.waitForSelector('.card[data-view="models"] .job');
  return page;
}
const job = (page, role) => page.locator(`.job[data-role="${role}"]`);
const lineOf = async (page, role) => {
  const j = job(page, role);
  return [await j.locator('.model').innerText(), await j.locator('.state').innerText(), await j.locator('.size').innerText()];
};

test('Models is a board: one line per job with its model, what it is doing now, and its size', async () => {
  const page = await openShelf();
  await push(page, NOW);
  await page.waitForSelector('.job[data-role="quick"][data-state="loading"]');
  assert.deepEqual(await page.locator('.job .job-name').allInnerTexts(),
    ['Answers what you type', 'Answers when you talk', 'Quick', 'Careful', 'Reads pictures', 'Writes down speech', 'Reads aloud', 'Hears and answers aloud']);
  assert.deepEqual(await lineOf(page, 'talk'), ['minicpm5-15b', 'in memory', '9.1 GB']);
  assert.deepEqual(await lineOf(page, 'talk-spoken'), ['same as typed', 'in memory', '9.1 GB']);
  assert.deepEqual(await lineOf(page, 'quick'), ['lfm3-1.7b', 'loading 42%', '1.2 GB']);
  assert.deepEqual(await lineOf(page, 'talk-careful'), ['qwen3.6-35b', 'asleep', '21.3 GB']);
  assert.deepEqual(await lineOf(page, 'listen'), ['cohere-transcribe', 'not loaded', '410 MB']);
  assert.deepEqual(await lineOf(page, 'voice'), ['Kokoro-82M', 'not loaded', '258 MB']);
  assert.deepEqual(await lineOf(page, 'voice-to-voice'), ['none chosen', '', '']);
  // the whole name is there for whoever points at it
  assert.equal(await job(page, 'talk').locator('.model').getAttribute('title'), MINI.id);
  assert.equal(await page.locator('.shelf .find, #more').count(), 0, 'getting more lives in the full app');
  await page.screenshot({ path: `${SHOTS}/dropdown-models.png` });
  // live: the next picture changes the line, with nothing asked
  await push(page, { ...NOW, running: [RUN.mini, { ...RUN.lfm, state: 'Ready', progress: null, text: 'Ready' }] });
  await page.waitForSelector('.job[data-role="quick"][data-state="in-memory"]');
  assert.deepEqual(await lineOf(page, 'talk-careful'), ['qwen3.6-35b', 'not loaded', '21.3 GB']);
});

test('a job line opens a chooser with only the models that can do that job: size, where it runs, whether it fits now', async () => {
  const page = await openShelf();
  await push(page, NOW);
  await job(page, 'talk').locator('button.job-line').click();
  assert.equal(await job(page, 'talk').locator('button.job-line').getAttribute('aria-expanded'), 'true');
  const opts = job(page, 'talk').locator('.option');
  assert.deepEqual(await opts.evaluateAll(o => o.map(b => b.dataset.id)), [MINI.id, LFM.id]);
  assert.equal(await opts.nth(0).getAttribute('aria-pressed'), 'true');
  assert.match(await opts.nth(0).innerText(), /9\.1 GB[\s\S]*Part on the graphics card, slower\. In memory now/);
  assert.match(await opts.nth(1).innerText(), /1\.2 GB[\s\S]*Fits on the graphics card, fast\. Fits in free graphics memory now/);
  await page.screenshot({ path: `${SHOTS}/dropdown-models-choose.png` });
  // one chooser at a time
  await job(page, 'see').locator('button.job-line').click();
  assert.equal(await page.locator('.job .options').count(), 1);
  assert.deepEqual(await job(page, 'see').locator('.option').evaluateAll(o => o.map(b => b.dataset.id)), [QWEN.id]);
  // too big for what is free now: says so before it is picked
  await push(page, { ...NOW, memory: { ...MEMORY, gpu_used: 3.9 * GB, ram_used: 30 * GB } });
  await page.waitForFunction(() => /Unload something first/.test(document.querySelector('.job[data-role="see"] .option').textContent));
});

test('picking is instant: the job uses the model and its line shows it at once', async () => {
  const page = await openShelf();
  await push(page, NOW);
  await job(page, 'talk-spoken').locator('button.job-line').click();
  await page.evaluate(roles => { roles.roles[1].current = 'lfm3-1.7b'; window.__replies = { ...(window.__replies || {}), roles }; }, structuredClone(ROLES));
  await job(page, 'talk-spoken').locator(`.option[data-id="${LFM.id}"]`).click();
  assert.deepEqual((await calls(page, 'use_for'))[0][1], { role: 'talk-spoken', id: LFM.id });
  await page.waitForFunction(() => document.querySelector('.job[data-role="talk-spoken"] .model').textContent === 'lfm3-1.7b');
  assert.deepEqual(await lineOf(page, 'talk-spoken'), ['lfm3-1.7b', 'loading 42%', '1.2 GB']);
  // picked: the chooser closes and the line keeps the keys
  assert.equal(await page.locator('.job .options').count(), 0);
  assert.equal(await page.evaluate(() => document.activeElement.closest('.job')?.dataset.role), 'talk-spoken');
});

test('a pick that is refused says why', async () => {
  const page = await openShelf({ use_for: { error: 'lfm3-1.7b cannot do that.' } });
  await job(page, 'talk').locator('button.job-line').click();
  await job(page, 'talk').locator(`.option[data-id="${LFM.id}"]`).click();
  await page.waitForSelector('.foot .detail:text("lfm3-1.7b cannot do that.")');
  assert.equal(await job(page, 'talk').locator('.model').innerText(), 'minicpm5-15b');
});

test('the job being used right now is lit: in use, answering', async () => {
  const page = await openShelf();
  await push(page, { ...NOW, using: [{ role: 'talk', doing: 'answering' }, { role: 'voice', doing: 'reading aloud' }] });
  await page.waitForSelector('.job[data-role="talk"][data-using]');
  assert.equal(await job(page, 'talk').locator('.state').innerText(), 'in use: answering');
  assert.equal(await job(page, 'voice').locator('.state').innerText(), 'in use: reading aloud');
  assert.equal(await page.locator('.job[data-using]').count(), 2);
  await page.screenshot({ path: `${SHOTS}/dropdown-models-in-use.png` });
  await push(page, NOW);
  await page.waitForFunction(() => !document.querySelector('.job[data-using]'));
  assert.equal(await job(page, 'talk').locator('.state').innerText(), 'in memory');
});

test('Now: the graphics card memory, what fills it, Unload each, and a download with Stop', async () => {
  const page = await openShelf();
  await push(page, { ...NOW, running: [RUN.mini, RUN.lfm, RUN.dl] });
  await page.waitForSelector('.now-strip .run[data-kind="download"]');
  assert.match(await page.locator('.now-strip .mem-label').innerText(), /Graphics card memory[\s\S]*1\.4 GB used of 4\.0 GB/);
  assert.equal(await page.locator('.now-strip .seg').count(), 1, 'one model on the card');
  assert.equal(await page.locator('.now-strip .seg').getAttribute('title'), 'minicpm5-15b, 1.0 GB');
  const mini = page.locator(`.now-strip .run[data-id="${MINI.id}"]`);
  assert.equal(await mini.locator('.name').innerText(), 'minicpm5-15b');
  // where its memory is, so it reads against the card's bar
  assert.equal(await mini.locator('.live').innerText(), '1.0 GB on the card, 8.0 GB in memory');
  assert.match(await mini.locator('.meta').textContent(), /^Ready/);
  const dl = page.locator('.now-strip .run[data-kind="download"]');
  assert.match(await dl.innerText(), /LFM3 1\.7B[\s\S]*48%/);
  await page.screenshot({ path: `${SHOTS}/dropdown-running-now.png` });
  await mini.locator('button.act').click();
  assert.deepEqual((await calls(page, 'unload')).map(c => c[1]), [{ id: MINI.id }]);
  assert.equal(await mini.locator('button.act').innerText(), 'Unloading…');
  await dl.locator('button.act').click();
  assert.equal((await calls(page, 'stop_download')).length, 1);
  // nothing in memory: one quiet line; no card: the computer's memory instead
  await push(page, { running: [], memory: { ram_used: 12 * GB, ram_total: 31 * GB, gpu_used: null, gpu_total: null } });
  await page.waitForSelector('.now-strip .run.quiet');
  assert.match(await page.locator('.now-strip .mem-label').innerText(), /^Memory[\s\S]*12\.0 GB used of 31\.0 GB/);
});

test('a missing job says so on its own line, with its one fix there', async () => {
  const fix = { label: 'Get Kokoro, 310 MB', cmd: 'get_model', id: 'kokoro' };
  const page = await openShelf();
  await push(page, { ...NOW, missing: [
    { job: 'Reads aloud', text: 'No voice yet.', fix },
    { job: 'Draws pictures', text: 'The drawing engine is not downloaded yet.', fix: { label: 'Get the drawing engine', cmd: 'get_draw_engine', id: '' } },
  ] });
  await page.waitForSelector('.job[data-role="voice"][data-state="missing"]');
  const v = job(page, 'voice');
  assert.equal(await v.locator('.state').innerText(), 'missing');
  assert.equal(await v.locator('.gap-text').innerText(), 'No voice yet.');
  await v.locator('button.act').click();
  assert.equal((await calls(page, 'get_model'))[0][1].id, 'kokoro');
  assert.equal(await v.locator('button.act').innerText(), 'Starting…');
  // drawing is not a role, so it gets its own line, last
  const draw = job(page, 'draw');
  assert.equal(await draw.locator('.job-name').innerText(), 'Draws pictures');
  await draw.locator('button.act').click();
  assert.equal((await calls(page, 'get_draw_engine')).length, 1);
  assert.equal(await page.locator('.missing, h3:text("Missing")').count(), 0, 'no separate Missing list');
  await page.screenshot({ path: `${SHOTS}/dropdown-models-missing.png` });
  await push(page, NOW);
  await page.waitForFunction(() => !document.querySelector('.job[data-state="missing"]'));
  assert.equal(await job(page, 'draw').count(), 0);
});

test('by keyboard: arrows move between jobs, Enter opens the chooser, Esc closes it, focus is shown', async () => {
  const page = await openShelf();
  await push(page, NOW);
  const role = () => page.evaluate(() => document.activeElement.closest('.job')?.dataset.role);
  await page.waitForFunction(() => document.activeElement.closest('.job'));
  assert.equal(await role(), 'talk', 'the first job has the keys when Models opens');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  assert.equal(await role(), 'quick');
  await page.keyboard.press('ArrowUp');
  assert.equal(await role(), 'talk-spoken');
  await page.keyboard.press('End');
  assert.equal(await role(), 'voice-to-voice');
  await page.keyboard.press('Home');
  assert.equal(await role(), 'talk');
  const outline = await page.evaluate(() => getComputedStyle(document.activeElement).outlineStyle);
  assert.equal(outline, 'solid', 'focus is visible');
  await page.keyboard.press('Enter');
  assert.equal(await page.evaluate(() => document.activeElement.dataset.id), MINI.id, 'the chooser opens on the one in use');
  await page.keyboard.press('ArrowDown');
  assert.equal(await page.evaluate(() => document.activeElement.dataset.id), LFM.id);
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('.job .options').count(), 0);
  assert.equal(await role(), 'talk');
  assert.ok(await page.locator('.card[data-view="models"]').count(), 'Esc closed only the chooser');
  await page.keyboard.press('Escape');
  assert.ok(await page.locator('#q').isVisible(), 'then Esc goes back to the box');
});

test('eight jobs and what is in memory fit the card with no scrolling, also on a 1280 x 720 screen', async () => {
  for (const viewport of [{ width: 1280, height: 800 }, SMALL]) {
    const page = await openShelf({ panel_place: { bar: 22, x: 1210 } }, { viewport });
    await push(page, { ...NOW, running: [RUN.mini, RUN.lfm, RUN.dl] });
    await page.waitForSelector('.now-strip .run[data-kind="download"]');
    assert.equal(await page.locator('.job').count(), 8);
    const b = await page.locator('.card').boundingBox();
    assert.ok(b.height <= 560, `the card is ${b.height} tall`);
    const [h, c] = await page.locator('.board-scroll').evaluate(e => [e.scrollHeight, e.clientHeight]);
    assert.ok(h <= c, `the board scrolls: ${h} in ${c}`);
    if (viewport === SMALL) await page.screenshot({ path: `${SHOTS}/dropdown-models-small-screen.png` });
  }
});

test('Open in the full app goes to This computer, where getting more lives', async () => {
  const page = await openShelf();
  await page.click('#full');
  assert.deepEqual((await calls(page, 'open_sheets'))[0][1], { view: 'computer' });
});

test('the voice chooser: voices with their speakers in plain words, and Hear it', async () => {
  const page = await openShelf();
  await job(page, 'voice').locator('button.job-line').click();
  const v = job(page, 'voice');
  assert.deepEqual(await v.locator('.option .name').allInnerTexts(), ['Kokoro-82M-GGUF', 'pocket-tts-without-voice-cloning']);
  assert.match(await v.locator('.option').first().innerText(), /258 MB[\s\S]*Runs on the processor\. 3 speakers/);
  assert.deepEqual(await v.locator('select.speaker option').allInnerTexts(), ['Heart, American woman', 'Adam, American man', 'Emma, British woman']);
  assert.equal(await v.locator('select.speaker').inputValue(), 'af_heart');
  assert.equal(await page.locator('label[for="speaker-board"]').innerText(), 'Speaker');
  await page.screenshot({ path: `${SHOTS}/dropdown-roles-voice.png` });
  await page.evaluate(roles => { roles.roles[6].speaker = 'bf_emma'; window.__replies = { ...(window.__replies || {}), roles }; }, structuredClone(ROLES));
  await v.locator('select.speaker').selectOption('bf_emma');
  assert.deepEqual((await calls(page, 'use_voice'))[0][1], { id: 'Kokoro-82M-F32', speaker: 'bf_emma' });
  assert.equal((await calls(page, 'hear_voice')).length, 0, 'nothing plays until Hear it');
  await page.waitForFunction(() => document.querySelector('.job[data-role="voice"] .model').title === 'Kokoro-82M-GGUF, Emma, British woman');
  await v.locator('button:text("Hear it")').click();
  const [[, args]] = await calls(page, 'hear_voice');
  assert.deepEqual([args.id, args.speaker], ['Kokoro-82M-F32', 'bf_emma']);
  await page.evaluate(() => window.__ch.hear_voice.onmessage({ kind: 'Speaking' }));
  await page.waitForSelector('.foot .state:text("Speaking")');
  await page.evaluate(() => window.__ch.hear_voice.onmessage({ kind: 'Done' }));
  await page.waitForSelector('.foot .state:text("Ready")');
  await v.locator('.option[data-id="pocket-tts-en"]').click();
  assert.deepEqual((await calls(page, 'use_voice'))[1][1], { id: 'pocket-tts-en', speaker: null });
});

test('a new picture of the machine never takes the keys from the voice chooser', async () => {
  const page = await openShelf();
  await push(page, NOW);
  await job(page, 'voice').locator('button.job-line').click();
  for (const sel of ['select.speaker', 'button.hear', '.option-row[data-id="ZONOS3-Mini-Q8_0"] button']) {
    await job(page, 'voice').locator(sel).focus();
    await push(page, { ...NOW, memory: { ...MEMORY, ram_used: Math.random() * GB } });
    await page.waitForTimeout(100);
    assert.ok(await page.evaluate(s => document.activeElement.matches(s), sel), `${sel} keeps the keys`);
  }
  // when the keys leave, the board catches up
  await push(page, { ...NOW, running: [RUN.mini, { ...RUN.lfm, state: 'Ready', progress: null }] });
  await job(page, 'talk').locator('button.job-line').focus();
  await page.waitForSelector('.job[data-role="quick"][data-state="in-memory"]');
});

test('for answering jobs, the model in memory steps off for the new one: what it frees counts', async () => {
  const page = await openShelf();
  await push(page, { ...NOW, running: [{ ...RUN.mini, gpu: 3.5 * GB, ram: 1 * GB }], memory: { ...MEMORY, gpu_used: 3.9 * GB, ram_used: 30 * GB } });
  await job(page, 'quick').locator('button.job-line').click();
  assert.match(await job(page, 'quick').locator(`.option[data-id="${LFM.id}"]`).innerText(), /Fits now, in place of minicpm5-15b/);
});

test('a voice tried on this computer is copied in with one press, its size shown first', async () => {
  const page = await openShelf();
  await job(page, 'voice').locator('button.job-line').click();
  const tried = job(page, 'voice').locator('.option-row[data-id="ZONOS3-Mini-Q8_0"]');
  assert.equal(await tried.locator('button').innerText(), 'Use, 1.9 GB');
  assert.match(await job(page, 'voice').innerText(), /the original stays/);
  await tried.locator('button').click();
  assert.deepEqual((await calls(page, 'copy_voice'))[0][1], { id: 'ZONOS3-Mini-Q8_0' });
});

test('the board is read again each time Models opens, so a choice made is still there', async () => {
  const page = await openShelf();
  await page.click('#back');
  await page.evaluate(roles => { roles.roles[6].current = 'pocket-tts-en'; window.__replies = { ...(window.__replies || {}), roles }; }, structuredClone(ROLES));
  await page.click('button#models');
  await page.waitForFunction(() => document.querySelector('.job[data-role="voice"] .model').textContent === 'pocket-tts');
  assert.ok((await calls(page, 'roles')).length >= 2);
});

test('a model loading by itself shows live on its line and in the footer', async () => {
  const page = await openShelf();
  await page.waitForFunction(() => window.__ch.watch_models);
  await page.evaluate(() => window.__ch.watch_models.onmessage({ id: 'lfm3-1.7b', state: { kind: 'Loading', progress: 0.4 } }));
  assert.equal(await job(page, 'quick').locator('.state').innerText(), 'loading 40%');
  assert.equal(await page.locator('.foot .detail').innerText(), 'lfm3-1.7b, 40%');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse work');
  await page.screenshot({ path: `${SHOTS}/dropdown-models-loading.png` });
  await page.evaluate(() => window.__ch.watch_models.onmessage({ id: 'lfm3-1.7b', state: { kind: 'Loaded' } }));
  assert.equal(await job(page, 'quick').locator('.state').innerText(), 'in memory');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse rest');
});

test('names and errors from the computer go on the board as text', async () => {
  const bad = '<img src=x onerror="window.__pwned=1">';
  const roles = structuredClone(ROLES);
  roles.roles[0].current = bad;
  roles.roles[0].choices = [choice(bad, GB, bad)];
  const page = await openShelf({ roles });
  await push(page, { line: { state: 'Could not load', detail: bad, level: 'fail', text: bad }, running: [{ ...RUN.mini, id: bad, name: bad, state: 'Failed', text: bad, act: { label: 'Try again', cmd: 'load', id: bad } }], missing: [{ job: 'Reads aloud', text: bad, fix: null }] });
  await page.waitForSelector('.now-strip .run[data-state="Failed"]');
  await job(page, 'talk').locator('button.job-line').click();
  assert.equal(await page.locator('.shelf img, .foot img').count(), 0);
  assert.equal(await job(page, 'talk').locator('.model').getAttribute('title'), bad);
  assert.equal(await job(page, 'voice').locator('.gap-text').innerText(), bad);
  assert.equal(await page.evaluate(() => window.__pwned), undefined);
});

test('under the answer: which model wrote it', async () => {
  const page = await open({ ...READY, model: 'lfm3-1.7b', pieces: [...words('Hi.'), { kind: 'Done' }] });
  await page.fill('#q', 'hi');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.locator('.foot .detail').innerText(), 'lfm3-1.7b');
});

test('New starts a fresh conversation, the way out of one grown too long', async () => {
  const page = await open({ ...READY, pieces: [...words('Hi.'), { kind: 'Done' }] });
  assert.ok(!(await page.locator('#fresh').isVisible()));
  await page.fill('#q', 'first');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  await page.click('#fresh');
  assert.equal(await page.locator('.card').getAttribute('data-state'), 'rest');
  assert.equal(await page.locator('.answer').innerText(), '');
  assert.ok(await page.evaluate(() => document.activeElement.id === 'q'));
  await page.fill('#q', 'second');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'ask').length === 2);
  assert.deepEqual((await calls(page, 'ask'))[1][1].messages, [['user', 'second']]);
});

/* Draw */
// a real PNG made in the page: dark at the top, light at the bottom
const PNG = page => page.evaluate(() => {
  const c = document.createElement('canvas'); c.width = c.height = 32;
  const x = c.getContext('2d'); const g = x.createLinearGradient(0, 0, 0, 32);
  g.addColorStop(0, '#000'); g.addColorStop(1, '#fff'); x.fillStyle = g; x.fillRect(0, 0, 32, 32);
  return c.toDataURL('image/png').split(',')[1];
});
async function drawing(prompt = 'a red fox asleep in the snow') {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.click('.pick:text("Draw")');
  await page.fill('#q', prompt);
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__ch.draw);
  return page;
}
const inkRows = page => page.evaluate(() => {
  // which quarters of the hatching canvas have pen on them
  const c = document.querySelector('#hatch'); const x = c.getContext('2d');
  return [0, 1, 2, 3].map(q => {
    const d = x.getImageData(0, Math.floor(q * c.height / 4), c.width, Math.floor(c.height / 4)).data;
    let n = 0; for (let i = 3; i < d.length; i += 4) if (d[i] > 0) n++;
    return n;
  });
});

test('Draw is a choice: it says what to type', async () => {
  const page = await open(READY);
  const draw = page.locator('.pick:text("Draw")');
  assert.ok(await draw.isEnabled());
  await draw.click();
  assert.equal(await draw.getAttribute('aria-pressed'), 'true');
  assert.equal(await page.locator('.pick:text("Ask")').getAttribute('aria-pressed'), 'false');
  assert.equal(await page.getAttribute('#q', 'placeholder'), 'Describe a picture');
  await page.click('.pick:text("Ask")');
  assert.equal(await page.getAttribute('#q', 'placeholder'), 'Ask anything');
});

test('a picture is hatched in pen, row by row, as the steps come', async () => {
  const page = await drawing();
  assert.deepEqual((await calls(page, 'draw'))[0][1].prompt, 'a red fox asleep in the snow');
  assert.equal(await page.locator('.asked').innerText(), 'a red fox asleep in the snow');
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Waiting', text: 'Loading the drawing model' }));
  assert.equal(await page.locator('.foot .state').innerText(), 'Drawing');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Loading the drawing model');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse work');
  const png = await PNG(page);
  await page.evaluate(p => window.__ch.draw.onmessage({ kind: 'Step', done: 2, total: 8, preview: p }), png);
  await page.waitForFunction(() => document.querySelector('.foot .detail').textContent === 'Step 2 of 8');
  await page.waitForTimeout(200);
  const quarter = await inkRows(page);
  assert.ok(quarter[0] > 0, 'the top is hatched');
  assert.equal(quarter[2] + quarter[3], 0, 'the bottom is not yet');
  await page.screenshot({ path: `${SHOTS}/dropdown-drawing.png` });
  await page.evaluate(p => window.__ch.draw.onmessage({ kind: 'Step', done: 8, total: 8, preview: p }), png);
  await page.waitForFunction(() => document.querySelector('.foot .detail').textContent === 'Step 8 of 8');
  await page.waitForTimeout(200);
  const all = await inkRows(page);
  assert.ok(all[0] > all[3], 'dark areas get more pen than light ones');
});

test('done: the picture, saved, with Open and Again', async () => {
  const page = await drawing();
  const png = await PNG(page);
  await page.evaluate(p => window.__ch.draw.onmessage({ kind: 'Done', path: '/home/u/Pictures/Super Power Horse/fox.png', image: p }), png);
  await page.waitForSelector('.card[data-state="drawn"]');
  assert.match(await page.getAttribute('.drawing img', 'src'), /^data:image\/png;base64,/);
  assert.ok(await page.locator('.drawing img').isVisible());
  assert.equal(await page.locator('.foot .state').innerText(), 'Drawn');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Saved in Pictures');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse rest');
  await page.screenshot({ path: `${SHOTS}/dropdown-drawn.png` });
  await page.click('#open');
  assert.deepEqual((await calls(page, 'open_picture'))[0][1], { path: '/home/u/Pictures/Super Power Horse/fox.png' });
  await page.click('#again');
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'draw').length === 2);
  assert.equal((await calls(page, 'draw'))[1][1].prompt, 'a red fox asleep in the snow');
});

test('only the last 3 pictures stay pictures; older ones are a line that opens the saved file', async () => {
  const page = await drawing('picture 1');
  const png = await PNG(page);
  for (let i = 1; i <= 5; i++) {
    if (i > 1) { await page.fill('#q', `picture ${i}`); await page.press('#q', 'Enter'); }
    await page.waitForFunction(k => window.__calls.filter(c => c[0] === 'draw').length === k, i);
    await page.evaluate(([p, k]) => window.__ch.draw.onmessage({ kind: 'Done', path: `/p/${k}.png`, image: p }), [png, i]);
    await page.waitForSelector('.card[data-state="drawn"]');
  }
  // the newest is on the turn, 3 of the 4 above it are still pictures
  assert.equal(await page.locator('.past .picture img').count(), 3);
  assert.equal(await page.locator('.past img[src^="data:"]').count(), 3);
  const old = page.locator('.past .picture-line');
  assert.equal(await old.count(), 1);
  assert.match(await old.innerText(), /Picture: picture 1/);
  await old.locator('button').click();
  assert.deepEqual((await calls(page, 'open_picture'))[0][1], { path: '/p/1.png' });
});

test('a picture that fails says why, and Stop stops it', async () => {
  const page = await drawing();
  await page.click('#stop');
  assert.equal((await calls(page, 'stop_draw')).length, 1);
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Failed', text: 'Stopped.' }));
  await page.waitForSelector('.card[data-state="drawn"]');
  assert.equal(await page.locator('.foot .state').innerText(), 'Not drawn');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Stopped.');
  assert.ok(!(await page.locator('.drawing img').isVisible()));
  assert.ok(!(await page.locator('#open').isVisible()));
});

test('a damaged preview frame is skipped, the drawing goes on', async () => {
  const page = await drawing();
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Step', done: 1, total: 8, preview: 'not a picture' }));
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Step', done: 2, total: 8, preview: null }));
  await page.waitForFunction(() => document.querySelector('.foot .detail').textContent === 'Step 2 of 8');
});

/* where the card opens: under the bar, under the click, never off screen, never the whole height */
const SMALL = { width: 1280, height: 720 };   // a 1920 x 1080 laptop at 1.5
test('opens just under the bar, beneath where it was clicked', async () => {
  const page = await open({ ...READY, viewport: SMALL, replies: { panel_place: { bar: 22, x: 1210 } } });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'panel_place'));
  await page.waitForTimeout(100);
  const b = await page.locator('.card').boundingBox();
  assert.equal(Math.round(b.y), 22 + 8, 'a small gap under the bar');
  assert.ok(b.x + b.width <= 1280 - 8, 'fully on screen');
  assert.ok(b.x <= 1210 && 1210 <= b.x + b.width, 'under the click');
});

test('opened from a key it sits at the right, under the bar', async () => {
  const page = await open({ ...READY, viewport: SMALL, replies: { panel_place: { bar: 22, x: null } } });
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'panel_place'));
  await page.waitForTimeout(100);
  const b = await page.locator('.card').boundingBox();
  assert.equal(Math.round(b.y), 30);
  assert.equal(Math.round(b.x + b.width), 1280 - 8);
});

test('a question waiting for the engine is dropped when a picture is asked for instead', async () => {
  const page = await open({ status: [{ kind: 'Starting', text: 'Starting the engine' }], pieces: [] });
  await page.fill('#q', 'what is a fox?');
  await page.press('#q', 'Enter');
  await page.click('.pick:text("Draw")');
  await page.fill('#q', 'a red fox asleep in the snow');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'draw'));
  await page.evaluate(() => { window.__status = { kind: 'Ready' }; });
  await page.waitForTimeout(1500);
  assert.equal((await calls(page, 'ask')).length, 0, 'the old question is not sent over the drawing');
  assert.equal(await page.locator('.asked').innerText(), 'a red fox asleep in the snow');
});

/* never a dead end: every view has a plain way back, and Esc steps back before it closes */
test('Models has a Back at the top that returns to the box', async () => {
  const page = await open({ ...READY, replies: SHELF });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.click('button#models');
  await page.waitForSelector('.shelf .job');
  assert.ok(await page.locator('#back').isVisible(), 'a Back at the top');
  assert.ok(!(await page.locator('button#models').isVisible()), 'no second, confusing way');
  await page.click('#back');
  assert.ok(await page.locator('#q').isVisible(), 'the box is back');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'q');
  assert.ok(await page.locator('button#models').isVisible());
});

test('Esc steps back one view at a time and closes only from the box', async () => {
  const page = await open({ ...READY, replies: SHELF });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.click('button#models');
  await page.waitForSelector('.job');
  await page.locator('.job[data-role="talk"] button.job-line').click();
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('.job .options').count(), 0, 'first the chooser closes');
  assert.ok(await page.locator('.shelf').isVisible());
  await page.keyboard.press('Escape');
  assert.ok(await page.locator('#q').isVisible());
  assert.equal((await calls(page, 'hide_panel')).length, 0, 'not closed while stepping back');
  await page.keyboard.press('Escape');
  assert.equal((await calls(page, 'hide_panel')).length, 1);
});

/* Recordings: a path given in the box, or a file dropped on the panel, is written down, whatever is chosen */
async function writing(path = '/home/u/Videos/my talk.mp4', pick = null) {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  if (pick) await page.click(`.pick:text("${pick}")`);
  await page.fill('#q', path);
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'listen_file'));
  return page;
}

test('a recording whose path is pasted is written down, piece by piece, with no button for it', async () => {
  const p = await writing();
  assert.equal((await calls(p, 'listen_file'))[0][1].path, '/home/u/Videos/my talk.mp4');
  assert.equal(await p.locator('.asked').innerText(), 'my talk.mp4');
  assert.equal(await p.locator('.foot .state').innerText(), 'Writing down');
  assert.equal(await p.locator('.foot .detail').innerText(), 'my talk.mp4');
  assert.equal(await p.locator('svg.horse').getAttribute('class'), 'horse work');
  await p.evaluate(() => window.__ch.listen_file.onmessage({ kind: 'Piece', done: 2, total: 3 }));
  assert.equal(await p.locator('.foot .detail').innerText(), 'my talk.mp4, piece 2 of 3');
  await p.evaluate(() => window.__ch.listen_file.onmessage({ kind: 'Done', text: 'Hello <b>there</b>. **Not bold.** ' + 'And more words. '.repeat(200) }));
  await p.waitForSelector('.foot .state:text("Written down")');
  assert.ok((await p.locator('.answer').innerText()).startsWith('Hello <b>there</b>. **Not bold.** And'), 'the words stay plain text');
  assert.equal(await p.evaluate(() => document.querySelector('.sheet').scrollTop), 0, 'long words are shown from their start');
  assert.equal(await p.locator('.answer b').count(), 0);
  assert.equal(await p.locator('svg.horse').getAttribute('class'), 'horse rest');
  assert.ok(await p.locator('#fresh').isVisible(), 'New is the way back');
  await p.screenshot({ path: `${SHOTS}/dropdown-listened.png` });
});

test('a file:// address, or a path given in Draw, is written down too; other words stay a question', async () => {
  let p = await writing('file:///home/u/my%20talk.ogg', 'Draw');
  assert.equal((await calls(p, 'listen_file'))[0][1].path, 'file:///home/u/my%20talk.ogg');
  assert.equal(await p.locator('.asked').innerText(), 'my talk.ogg');
  assert.equal((await calls(p, 'draw')).length, 0);
  await p.close();
  p = await open({ ...READY, pieces: [...words('Yes.'), { kind: 'Done' }] });
  await p.waitForSelector('.foot .state:text("Ready")');
  for (const q of ['is 1/2 bigger than 1/3?', '/home/u/notes.txt']) {
    await p.fill('#q', q);
    await p.press('#q', 'Enter');
    await p.waitForSelector('.card[data-state="answered"]');
  }
  assert.equal((await calls(p, 'ask')).length, 2);
  assert.equal((await calls(p, 'listen_file')).length, 0);
});

test('a file dropped on the panel is written down', async () => {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.waitForFunction(() => window.__events?.['tauri://drag-drop']);
  await page.evaluate(() => window.__events['tauri://drag-drop']({ payload: { paths: ['/home/u/a.ogg'] } }));
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'listen_file'));
  assert.equal((await calls(page, 'listen_file'))[0][1].path, '/home/u/a.ogg');
  assert.equal(await page.locator('.foot .state').innerText(), 'Writing down');
  assert.equal(await page.getAttribute('.pick[data-mode="ask"]', 'aria-pressed'), 'true', 'the choice is left as it was');
});

test('a dropped file whose name cannot be read says so plainly, and nothing is written down', async () => {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.waitForFunction(() => window.__events?.['tauri://drag-drop']);
  // the desktop hands over a name that is not UTF-8 with its unreadable letters replaced
  await page.evaluate(() => window.__events['tauri://drag-drop']({ payload: { paths: ['/home/u/caf\uFFFD.wav'] } }));
  await page.waitForSelector('.foot .state:text("Not written down")');
  assert.match(await page.locator('.foot .detail').innerText(), /name.*rename it/i);
  assert.equal((await calls(page, 'listen_file')).length, 0);
});

test('Stop while writing down asks the app to stop', async () => {
  const p = await writing();
  await p.click('#stop');
  assert.equal((await calls(p, 'stop_listen')).length, 1);
  await p.evaluate(() => window.__ch.listen_file.onmessage({ kind: 'Failed', text: 'Stopped.' }));
  await p.waitForSelector('.foot .state:text("Not written down")');
  assert.equal(await p.locator('.foot .detail').innerText(), 'Stopped.');
});

test('a path that is not a file says so plainly', async () => {
  const page = await open({ ...READY, replies: { listen_file: { error: 'There is no file at /nope.mp3.' } } });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.fill('#q', '/nope.mp3');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.foot .state:text("Not written down")');
  assert.equal(await page.locator('.foot .detail').innerText(), 'There is no file at /nope.mp3.');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse rest');
});

test('a recording given while the engine starts waits for it', async () => {
  const page = await open({ status: [{ kind: 'Starting', text: 'Starting the engine' }], pieces: [] });
  await page.fill('#q', '/home/u/a.ogg');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.foot .state:text("Getting ready")');
  assert.equal((await calls(page, 'listen_file')).length, 0);
  await page.evaluate(() => { window.__status = { kind: 'Ready' }; });
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'listen_file'), null, { timeout: 5000 });
});

test('a recording waiting for the engine never takes over a picture asked for after it', async () => {
  const page = await open({ status: [{ kind: 'Starting', text: 'Starting the engine' }], pieces: [] });
  await page.fill('#q', '/home/u/a.ogg');
  await page.press('#q', 'Enter');
  await page.click('.pick:text("Draw")');
  await page.fill('#q', 'a red fox');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'draw'));
  await page.evaluate(() => { window.__status = { kind: 'Ready' }; });
  await page.waitForTimeout(1500);
  assert.equal((await calls(page, 'listen_file')).length, 0);
  assert.equal(await page.locator('.asked').innerText(), 'a red fox');
});

test('the newest request wins: a question given after a waiting recording replaces it', async () => {
  const page = await open({ status: [{ kind: 'Starting', text: 'Starting the engine' }], pieces: [] });
  await page.fill('#q', 'what is a fox?');
  await page.press('#q', 'Enter');
  await page.fill('#q', '/home/u/a.ogg');
  await page.press('#q', 'Enter');
  await page.fill('#q', 'what is a horse?');
  await page.press('#q', 'Enter');
  await page.evaluate(() => { window.__status = { kind: 'Ready' }; });
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'ask'), null, { timeout: 5000 });
  await page.waitForTimeout(500);
  assert.equal((await calls(page, 'listen_file')).length, 0);
  assert.equal((await calls(page, 'ask'))[0][1].messages.at(-1)[1], 'what is a horse?');
});

test('a page that starts again makes sure no recording is left on', async () => {
  const page = await open(READY);
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'finish_record'));
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: false });
});

/* the microphone: one, in the box; in Ask a spoken question answered aloud, in Draw a spoken picture */
const ASKED = 'What is the capital of France?';
async function talking(script = READY, pick = null) {
  const page = await open(script);
  await page.waitForSelector('.foot .state:text("Ready")');
  if (pick) await page.click(`.pick:text("${pick}")`);
  await page.click('#mic');
  await page.waitForFunction(() => window.__ch.record);
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  return page;
}
const heard = (page, text = ASKED) => page.evaluate(t => window.__ch.record.onmessage({ kind: 'Done', text: t }), text);
const voiceSays = (page, v) => page.evaluate(x => window.__ch.voice.onmessage(x), v);
const PARIS = { ...READY, pieces: [...words('Paris.'), { kind: 'Done' }] };
// a spoken question, answered, its answer being said
async function spoken(script = PARIS) {
  const page = await talking(script);
  await heard(page);
  await page.waitForSelector('.card[data-state="answered"]');
  await voiceSays(page, { kind: 'Speaking' });
  return page;
}

test('closing the panel while it listens turns the microphone off, and nothing heard then is asked', async () => {
  for (const close of ['outside', 'hotkey']) {
    const page = await talking(PARIS);
    if (close === 'outside') await page.mouse.click(5, 700);
    else {
      await page.waitForFunction(() => window.__events?.['panel-hidden']);
      await page.evaluate(() => window.__events['panel-hidden']({}));
    }
    assert.deepEqual((await calls(page, 'finish_record')).at(-1)?.[1], { keep: false }, close);
    await heard(page, 'Room talk while hidden');
    await page.waitForTimeout(200);
    assert.equal((await calls(page, 'ask')).length, 0, `${close}: nothing asked`);
    await page.close();
  }
});

test('hidden by the hotkey while the answer is said, it never listens again', async () => {
  const page = await spoken();
  await page.evaluate(() => window.__events['panel-hidden']({}));
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: false }, 'the turn under the voice goes');
  await voiceSays(page, { kind: 'Done' });
  await page.waitForTimeout(200);
  assert.equal((await calls(page, 'record')).length, 2);
});

test('a spoken answer that fails says why and does not listen again', async () => {
  const page = await talking({ ...READY, pieces: [...words('Par'), { kind: 'Failed', text: 'The engine stopped.' }] });
  await heard(page);
  await page.waitForSelector('.card[data-state="answered"]');
  await voiceSays(page, { kind: 'Done' });
  await page.waitForTimeout(200);
  assert.equal((await calls(page, 'record')).length, 1);
  assert.match(await page.locator('.foot').innerText(), /The engine stopped\./);
});
const records = page => calls(page, 'record').then(c => c.length);

test('one microphone, in Ask and in Draw, and only those two choices', async () => {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  assert.deepEqual(await page.locator('.pick').allInnerTexts(), ['Ask', 'Draw']);
  for (const gone of ['#keep', '#voice', '#record', '#cancel']) assert.equal(await page.locator(gone).count(), 0, `${gone} is gone`);
  assert.ok(await page.locator('.ask #mic').isVisible());
  assert.equal(await page.getAttribute('#mic', 'aria-label'), 'Talk');
  await page.click('.pick:text("Draw")');
  assert.ok(await page.locator('#mic').isVisible(), 'the microphone draws too');
});

test('pressing the microphone listens, shows the level, and what was said is asked aloud', async () => {
  const page = await talking(PARIS);
  assert.deepEqual((await calls(page, 'record'))[0][1].talk, true);
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
  assert.equal(await page.getAttribute('#mic', 'aria-pressed'), 'true');
  assert.equal(await page.locator('.foot .state').innerText(), 'Listening');
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Level', level: 0.7 }));
  assert.equal(await page.evaluate(() => document.querySelector('.card').style.getPropertyValue('--level')), '0.70');
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${SHOTS}/dropdown-talk-listening.png` });
  await heard(page);
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'ask'));
  const [[, args]] = await calls(page, 'ask');
  assert.deepEqual(args.messages, [['user', ASKED]]);
  assert.equal(args.speak, true);
  assert.equal(await page.locator('.asked').innerText(), ASKED);
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.locator('.answer').innerText(), 'Paris.');
});

test('the answer is said while it is written, and Stop stops the words and the voice at once', async () => {
  const many = words(...Array.from({ length: 40 }, (_, i) => `w${i} `));
  const page = await talking({ ...READY, pieces: [...many, { kind: 'Done' }] });
  await heard(page);
  await page.waitForFunction(() => window.__ch.voice);
  await voiceSays(page, { kind: 'Speaking' });
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'speaking');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse work');
  await voiceSays(page, { kind: 'Level', level: 0.8 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${SHOTS}/dropdown-talk-speaking.png` });
  await page.click('#stop');
  assert.equal((await calls(page, 'stop')).length, 1, 'one stop ends both: the app stops the voice with the words');
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
  assert.ok(!(await page.locator('#stop').isVisible()));
  await voiceSays(page, { kind: 'Failed', text: 'Stopped.' });
  assert.equal(await page.locator('.foot .state').innerText(), 'Stopped');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse rest');
});

test('the voice going on after the words are written keeps Stop, and stops on it', async () => {
  const page = await spoken({ ...READY, pieces: [...words('Paris is the capital.'), { kind: 'Done' }] });
  assert.equal(await page.locator('.foot .state').innerText(), 'Speaking');
  assert.ok(await page.locator('#stop').isVisible());
  await page.click('#stop');
  assert.ok((await calls(page, 'stop')).length >= 1);
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
});

test('pressing again, or Enter, ends the question; Esc and Stop throw it away', async () => {
  let page = await talking();
  await page.click('#mic');
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: true });
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'hearing');
  await page.close();
  page = await talking();
  await page.press('#q', 'Enter');
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: true });
  await page.close();
  page = await talking();
  await page.keyboard.press('Escape');
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: false });
  assert.equal((await calls(page, 'hide_panel')).length, 0, 'Esc cancels the question, the panel stays');
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Failed', text: 'Cancelled. The recording was thrown away.' }));
  assert.equal(await page.locator('.foot .state').innerText(), 'Ready');
  assert.equal((await calls(page, 'ask')).length, 0);
  await page.close();
  page = await talking();
  await page.click('#stop');
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: false });
});

test('Ctrl+Space talks from the keyboard, in Ask and in Draw', async () => {
  for (const pick of ['Ask', 'Draw']) {
    const page = await open(READY);
    await page.waitForSelector('.foot .state:text("Ready")');
    await page.click(`.pick:text("${pick}")`);
    await page.keyboard.press('Control+Space');
    await page.waitForFunction(() => window.__ch.record);
    assert.deepEqual((await calls(page, 'record'))[0][1].talk, true);
    assert.equal(await page.locator('.pick[aria-pressed="true"]').innerText(), pick, 'the choice stays');
    await page.close();
  }
});

test('nothing said says so, and asks nothing', async () => {
  const page = await talking();
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Failed', text: 'Nothing was heard.' }));
  await page.waitForSelector('.foot .state:text("Not heard")');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Nothing was heard.');
  assert.equal((await calls(page, 'ask')).length, 0);
});

test('a microphone that will not open says why', async () => {
  const page = await open({ ...READY, replies: { record: { error: 'Something is already being written down. Wait for it, or stop it.' } } });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.click('#mic');
  await page.waitForSelector('.foot .state:text("Not heard")');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Something is already being written down. Wait for it, or stop it.');
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
});

test('pressing the microphone while it speaks stops the voice and listens', async () => {
  const page = await spoken();
  await page.click('#mic');
  assert.ok((await calls(page, 'stop_speaking')).length + (await calls(page, 'stop')).length >= 1, 'the voice was stopped');
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
  assert.equal(await records(page), 2, 'the turn already listening under the voice');
  // the stopped voice ending later does not start a third turn or take the state back
  await voiceSays(page, { kind: 'Failed', text: 'Stopped.' });
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
});

test('Enter while it speaks stops the voice and listens, never asking what was heard under it', async () => {
  const page = await spoken();
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  const before = (await calls(page, 'finish_record')).length;
  await page.press('#q', 'Enter');
  assert.equal((await calls(page, 'finish_record')).length, before, 'the room and the voice heard under it are not the question');
  assert.ok((await calls(page, 'stop')).length >= 1, 'the voice was stopped');
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
  assert.equal(await records(page), 2);
});

test('in Draw, the words said are the picture: it draws, with no voice, and listens on while it draws', async () => {
  const page = await talking(READY, 'Draw');
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
  await heard(page, 'a lighthouse on a cliff at dusk');
  await page.waitForFunction(() => window.__ch.draw);
  assert.equal((await calls(page, 'draw'))[0][1].prompt, 'a lighthouse on a cliff at dusk');
  assert.equal((await calls(page, 'ask')).length, 0);
  assert.equal(await page.getAttribute('.card', 'data-state'), 'drawing');
  // the conversation goes on: the next question is listened for while it draws
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length === 2);
  assert.equal(await page.locator('.foot .state').innerText(), 'Listening');
  assert.equal(await page.locator('.asked').innerText(), 'a lighthouse on a cliff at dusk');
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Step', done: 3, total: 8 }));
  assert.ok(await page.locator('.asked').isVisible() && await page.evaluate(() => document.querySelector('.sheet').scrollTop) === 0, 'the description stays in sight');
  await page.screenshot({ path: `${SHOTS}/dropdown-draw-by-voice.png` });
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Failed', text: 'Stopped.' }));
  await page.waitForTimeout(300);
  assert.equal(await records(page), 2, 'one turn listening, not one more per picture');
});

/* hands-free: a spoken conversation goes on like a call until it goes quiet, or you type, stop or start anew */
test('a spoken conversation listens again by itself when the answer has been said', async () => {
  const page = await spoken();
  assert.equal(await records(page), 2, 'it listens under the voice, so the person can cut in');
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'speaking', 'out of sight while the answer is said');
  await voiceSays(page, { kind: 'Done' });
  assert.equal(await records(page), 2);
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Say the next question');
});

test('speaking over the answer cuts in: the voice is cut and the turn under it comes into view', async () => {
  const page = await spoken();
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'speaking');
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'CutIn' }));
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
  assert.equal(await page.locator('.foot .state').innerText(), 'Listening');
  // the voice ends stopped by the app, and the new turn goes on to be asked
  await voiceSays(page, { kind: 'Failed', text: 'Stopped.' });
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
  await heard(page, 'And Italy?');
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'ask').length === 2);
  assert.equal(await records(page), 2);
});

test('while it speaks and listens under the voice, the footer says you can talk over it', async () => {
  const page = await spoken();
  assert.equal(await page.locator('.foot .state').innerText(), 'Speaking');
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  assert.equal(await page.locator('.foot .state').innerText(), 'Speaking');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Talk over it to cut in');
  // a voice it cannot hear past (no echo cancelling, no headphones) never says so
  await page.close();
  const quiet = await spoken();
  assert.notEqual(await quiet.locator('.foot .detail').innerText(), 'Talk over it to cut in');
});

test('when nothing is heard again, the microphone goes off and stays off', async () => {
  const page = await spoken();
  await voiceSays(page, { kind: 'Done' });
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length === 2);
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  // the app gives up after 8 s with nothing said (horse-core talk::NOTHING)
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Failed', text: 'Nothing was heard.' }));
  assert.equal(await page.locator('.foot .state').innerText(), 'Ready');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Nothing heard, so the microphone is off');
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
  await page.waitForTimeout(300);
  assert.equal(await records(page), 2);
  assert.equal((await calls(page, 'ask')).length, 1);
});

test('typing ends the hands-free conversation, also while it listens', async () => {
  let page = await spoken();
  await page.type('#q', 'x');
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: false }, 'the turn under the voice goes');
  await voiceSays(page, { kind: 'Done' });
  await page.waitForTimeout(300);
  assert.equal(await records(page), 2, 'no listening after typing');
  await page.close();
  page = await spoken();
  await voiceSays(page, { kind: 'Done' });
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length === 2);
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  await page.type('#q', 'And');
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: false });
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
});

test('typed questions are answered in words only, even in a spoken conversation', async () => {
  const page = await spoken();
  await page.click('#stop');
  await page.fill('#q', 'And typed now?');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'ask').length === 2 && document.querySelector('.card').dataset.state === 'answered');
  assert.equal((await calls(page, 'ask'))[1][1].speak, false);
});

test('Stop, Esc or New while it speaks: it never listens again', async () => {
  for (const how of ['stop', 'esc', 'new']) {
    const page = await spoken();
    if (how === 'stop') await page.click('#stop');
    if (how === 'esc') await page.keyboard.press('Escape');
    if (how === 'new') await page.click('#fresh');
    assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: false }, `${how}: the turn under the voice goes`);
    await voiceSays(page, { kind: 'Done' });
    await page.waitForTimeout(250);
    assert.equal(await records(page), 2, how);
    await page.close();
  }
});

test('New while it listens turns the microphone off, and nothing said then is asked', async () => {
  const page = await spoken();
  await voiceSays(page, { kind: 'Done' });
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length === 2);
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  await page.click('#fresh');
  assert.deepEqual((await calls(page, 'finish_record')).at(-1)[1], { keep: false });
  await heard(page, 'Something said after New');
  await page.waitForTimeout(200);
  assert.equal((await calls(page, 'ask')).length, 1, 'only the first question');
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
});

test('it never listens again while a picture is being drawn', async () => {
  const page = await spoken();
  await page.click('.pick:text("Draw")');
  await page.fill('#q', 'a lighthouse');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__ch.draw);
  await voiceSays(page, { kind: 'Done' });
  await page.waitForTimeout(200);
  assert.equal(await records(page), 2, 'no listening during the drawing');
  assert.equal(await page.getAttribute('.card', 'data-state'), 'drawing');
});

/* Read aloud: any answer, when asked for */
async function answered(text = 'Paris is **the** capital.') {
  const page = await open({ ...READY, pieces: [...words(text), { kind: 'Done' }] });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.fill('#q', 'Capital of France?');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  return page;
}
const aloudBtn = page => page.locator('.turn:not(.was) .aloud');

test('an answer is read aloud only when asked, and pressing again stops it', async () => {
  const page = await answered();
  assert.equal((await calls(page, 'ask'))[0][1].speak, false, 'a typed question is answered in words');
  assert.ok(await aloudBtn(page).isVisible());
  assert.equal(await aloudBtn(page).innerText(), 'Read aloud');
  await aloudBtn(page).click();
  assert.deepEqual((await calls(page, 'say'))[0][1].text, 'Paris is **the** capital.');
  assert.equal((await calls(page, 'say'))[0][1].answer, true);
  assert.equal(await aloudBtn(page).innerText(), 'Stop reading');
  assert.equal(await aloudBtn(page).getAttribute('aria-pressed'), 'true');
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'speaking');
  await page.evaluate(() => window.__ch.say.onmessage({ kind: 'Speaking' }));
  await page.evaluate(() => window.__ch.say.onmessage({ kind: 'Level', level: 0.7 }));
  assert.equal(await page.locator('.foot .state').innerText(), 'Reading aloud');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse work');
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${SHOTS}/dropdown-read-aloud.png` });
  await aloudBtn(page).click();
  assert.equal((await calls(page, 'stop_speaking')).length, 1);
  await page.evaluate(() => window.__ch.say.onmessage({ kind: 'Failed', text: 'Stopped.' }));
  assert.equal(await aloudBtn(page).innerText(), 'Read aloud');
  assert.equal(await page.locator('.foot .state').innerText(), 'Stopped');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse rest');
  assert.equal(await records(page), 0, 'reading aloud never listens after');
});

test('an answer still being read moves up with its own Stop reading; the new answer reads itself', async () => {
  const page = await answered();
  await aloudBtn(page).click();
  await page.fill('#q', 'And Italy?');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => document.querySelectorAll('.turn.was').length === 1 && document.querySelector('.card').dataset.state === 'answered');
  const old = page.locator('.turn.was .aloud');
  assert.equal(await old.innerText(), 'Stop reading');
  assert.equal(await aloudBtn(page).innerText(), 'Read aloud');
  await page.evaluate(() => window.__ch.say.onmessage({ kind: 'Done' }));
  assert.equal(await old.innerText(), 'Read aloud');
  await aloudBtn(page).click();
  assert.equal((await calls(page, 'say')).length, 2, 'the new answer is read, not the old one stopped');
});

test('Esc before the microphone is open throws the turn away, and a late start is ignored', async () => {
  const page = await open(PARIS);
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.click('#mic');
  await page.waitForFunction(() => window.__ch.record);
  await page.keyboard.press('Escape');
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  await page.waitForTimeout(300);
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
  assert.notEqual(await page.locator('.foot .state').innerText(), 'Listening');
  await heard(page);
  await page.waitForTimeout(200);
  assert.equal((await calls(page, 'ask')).length, 0);
});

test('choosing Draw while the microphone listens draws what was said', async () => {
  const page = await talking(PARIS);
  await page.click('.pick:text("Draw")');
  await heard(page, 'A red fox in snow');
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'draw'));
  assert.equal((await calls(page, 'draw'))[0][1].prompt, 'A red fox in snow');
  assert.equal((await calls(page, 'ask')).length, 0);
});

test('reading aloud ends by itself; Stop and the microphone cut it', async () => {
  const page = await answered();
  await aloudBtn(page).click();
  await page.evaluate(() => window.__ch.say.onmessage({ kind: 'Done' }));
  assert.equal(await page.locator('.foot .state').innerText(), 'Read aloud');
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
  await aloudBtn(page).click();
  await page.click('#stop');
  assert.equal((await calls(page, 'stop_speaking')).length, 1);
  await page.evaluate(() => window.__ch.say.onmessage({ kind: 'Failed', text: 'Stopped.' }));
  await aloudBtn(page).click();
  await page.click('#mic');
  assert.equal((await calls(page, 'stop_speaking')).length, 2);
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'record'));
  assert.equal(await page.getAttribute('.card', 'data-talk'), 'listening');
});

test('a voice that cannot be made says why', async () => {
  const page = await answered();
  await aloudBtn(page).click();
  await page.evaluate(() => window.__ch.say.onmessage({ kind: 'Failed', text: 'Could not play the sound.' }));
  assert.equal(await page.locator('.foot .state').innerText(), 'Not said');
  assert.equal(await page.locator('.foot .detail').innerText(), 'Could not play the sound.');
});

/* scroll back: the whole conversation on the card, newest at the bottom */
async function conversation(n, text = 'Short answer.') {
  const page = await open({ ...READY, pieces: [...words(text), { kind: 'Done' }] });
  await page.waitForSelector('.foot .state:text("Ready")');
  for (let i = 1; i <= n; i++) {
    await page.fill('#q', `Question ${i}`);
    await page.press('#q', 'Enter');
    await page.waitForFunction(k => window.__calls.filter(c => c[0] === 'ask').length === k && document.querySelector('.card').dataset.state === 'answered', i);
  }
  return page;
}
const atBottom = page => page.evaluate(() => { const s = document.querySelector('.sheet'); return s.scrollHeight - s.scrollTop - s.clientHeight < 4; });

test('earlier questions and answers stay above the newest, and each can be read aloud', async () => {
  const page = await conversation(3);
  assert.deepEqual(await page.locator('.past .q').allInnerTexts(), ['Question 1', 'Question 2']);
  assert.deepEqual(await page.locator('.past .a').allInnerTexts(), ['Short answer.', 'Short answer.']);
  assert.equal(await page.locator('.asked').innerText(), 'Question 3');
  await page.locator('.past .aloud').first().click();
  assert.equal((await calls(page, 'say'))[0][1].text, 'Short answer.');
});

test('a long conversation scrolls in the card and follows the newest words', async () => {
  const page = await conversation(4, 'Line. '.repeat(60));
  const box = await page.locator('.card').boundingBox();
  assert.ok(box.y + box.height <= 800, 'the card stays on the screen');
  assert.ok(await page.evaluate(() => { const s = document.querySelector('.sheet'); return s.scrollHeight > s.clientHeight; }));
  assert.ok(await atBottom(page));
  assert.ok(!(await page.locator('#newest').isVisible()));
  await page.screenshot({ path: `${SHOTS}/dropdown-conversation.png` });
});

test('scrolled up to read, new words never pull you down; Newest goes back', async () => {
  const long = words(...Array.from({ length: 30 }, () => 'Line of words. '));
  const page = await open({ ...READY, pieces: [...long, { kind: 'Done' }] });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.fill('#q', 'First');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  await page.fill('#q', 'Second');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => document.querySelector('.answer').textContent.length > 30);
  await page.locator('.sheet').hover();
  await page.mouse.wheel(0, -2000);
  await page.waitForFunction(() => document.querySelector('.sheet').scrollTop === 0);
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.evaluate(() => document.querySelector('.sheet').scrollTop), 0, 'left where the reader is');
  assert.ok(await page.locator('#newest').isVisible());
  await page.click('#newest');
  assert.ok(await atBottom(page));
  assert.ok(!(await page.locator('#newest').isVisible()));
});

test('a picture stays in the conversation above the next question, and New clears it all', async () => {
  const page = await open({ ...READY, pieces: [...words('A lighthouse.'), { kind: 'Done' }] });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.click('.pick:text("Draw")');
  await page.fill('#q', 'a lighthouse');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__ch.draw);
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Done', path: '/p/a.png', image: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==' }));
  await page.waitForSelector('.card[data-state="drawn"]');
  await page.click('.pick:text("Ask")');
  await page.fill('#q', 'what is in it?');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.locator('.past img').count(), 1);
  assert.equal(await page.locator('.past .q').innerText(), 'a lighthouse');
  assert.equal(await page.locator('.past canvas, .past [id]').count(), 0, 'no copies of the live parts');
  await page.click('#fresh');
  assert.equal(await page.locator('.past *').count(), 0);
  assert.equal(await page.locator('.asked').innerText(), '');
});

/* the live strands: they move only while the machine listens, speaks, or thinks */
const strands = page => page.evaluate(() => document.querySelector('#live').toDataURL());
const frames = page => page.evaluate(() => window.__raf);
async function moving(page) {
  const a = await strands(page);
  await page.waitForTimeout(200);
  return a !== await strands(page);
}
async function stillAtRest(page) {
  await page.waitForTimeout(1200);  // an answer's trace finishes drawing first
  const n = await frames(page);
  await page.waitForTimeout(500);
  return (await frames(page)) === n;
}

test('the live strands move while it listens and speaks, and stop entirely at rest', async () => {
  const page = await talking(PARIS);
  assert.equal(await page.getAttribute('.card', 'data-live'), 'listen');
  assert.ok(await page.locator('#live').isVisible());
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Level', level: 0.8 }));
  assert.ok(await moving(page), 'listening moves');
  await heard(page);
  await page.waitForSelector('.card[data-state="answered"]');
  await voiceSays(page, { kind: 'Speaking' });
  assert.equal(await page.getAttribute('.card', 'data-live'), 'speak');
  assert.ok(await moving(page), 'speaking moves');
  await page.click('#stop');
  assert.equal(await page.getAttribute('.card', 'data-live'), null);
  assert.ok(!(await page.locator('#live').isVisible()));
  assert.ok(await stillAtRest(page), 'no frames at rest');
});

test('thinking and writing: one strand draws itself, gone when the answer is done', async () => {
  const many = words(...Array.from({ length: 20 }, (_, i) => `w${i} `));
  const page = await open({ ...READY, pieces: [{ kind: 'Thinking' }, ...many, { kind: 'Done' }] });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.fill('#q', 'Hard one');
  await page.press('#q', 'Enter');
  assert.equal(await page.getAttribute('.card', 'data-live'), 'think');
  assert.ok(await moving(page));
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.getAttribute('.card', 'data-live'), null);
  assert.ok(await stillAtRest(page));
});

test('with reduced motion the strands hold still', async () => {
  const page = await talking({ ...PARIS, reduce: true });
  assert.equal(await page.getAttribute('.card', 'data-live'), 'listen');
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Level', level: 0.8 }));
  assert.ok(!(await moving(page)), 'held still');
  const n = await frames(page);
  await page.waitForTimeout(300);
  assert.equal(await frames(page), n);
});


test('All sheets opens the full app, quietly, when nothing is being made', async () => {
  const many = words(...Array.from({ length: 30 }, (_, i) => `w${i} `));
  const page = await open({ ...READY, pieces: [...many, { kind: 'Done' }] });
  await page.waitForSelector('.foot .state:text("Ready")');
  assert.ok(await page.locator('button#sheets').isVisible());
  await page.fill('#q', 'Long one');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="asking"]');
  assert.ok(!(await page.locator('button#sheets').isVisible()), 'not while the answer is written');
  await page.waitForSelector('.card[data-state="answered"]');
  await page.click('button#sheets');
  assert.equal((await calls(page, 'open_sheets')).length, 1);
});

/* first run: no model to talk to yet */
const APACHE = 'Apache 2.0: free for any use, at home or at work.';
const FIRST = {
  can: 'This computer can talk, read pictures, listen, speak and draw, on its NVIDIA RTX A1000 Laptop GPU (4 GB).',
  found: [{ path: '/home/x/Downloads', label: '~/Downloads', models: ['gemma-4-E2B-it-Q4_0', 'Qwen3-4B-Q4_K_M'] }],
  starter: {
    size: 36.6 * GB, left: 36.6 * GB,
    models: [
      { name: 'MiniCPM 5', does: 'Answers, writes and explains. The everyday model.', licence: APACHE, size: 8.5 * GB },
      { name: 'LFM3 1.7B', does: 'Short answers, at once.', licence: 'LFM Open License: free, unless your company earns 10 million dollars a year or more.', size: 1.7 * GB },
      { name: 'Kokoro', does: 'Reads text aloud.', licence: APACHE, size: 0.25 * GB },
    ],
  },
  talk: { size: 1.7 * GB, left: 1.7 * GB, models: [{ name: 'LFM3 1.7B', does: 'Short answers, at once.', licence: 'LFM Open License: free, unless your company earns 10 million dollars a year or more.', size: 1.7 * GB }] },
};
const NO_MODELS = { status: [{ kind: 'Failed', text: 'No models found in /home/x/models.' }], pieces: [], replies: { first_run: FIRST } };

async function openFirst(script = NO_MODELS) {
  const page = await open(script);
  await page.waitForSelector('.card[data-view="first"]');
  return page;
}

test('with no model to talk to, the card is the first-run sheet: what it can do, sizes, time, licences', async () => {
  const page = await openFirst();
  assert.equal(await page.locator('.first .can').innerText(), FIRST.can);
  assert.ok(!(await page.locator('#q').isVisible()));
  assert.equal(await page.locator('#starter .label').innerText(), 'Get the starter pack');
  assert.match(await page.locator('#starter .cost').innerText(), /^36\.6 GB, about \d+ minutes$/);
  assert.equal(await page.locator('#talk-only .label').innerText(), 'Just talk for now');
  assert.match(await page.locator('#talk-only .cost').innerText(), /^1\.7 GB, about \d+ minutes?$/);
  const lic = await page.locator('.first .licences li').allInnerTexts();
  assert.deepEqual(lic, [
    `MiniCPM 5, Kokoro: ${APACHE}`,
    'LFM3 1.7B: LFM Open License: free, unless your company earns 10 million dollars a year or more.',
  ]);
  assert.equal(await page.locator('.foot .state').innerText(), 'No models yet');
  assert.ok(await page.evaluate(() => document.activeElement.id === 'starter'));
  await page.screenshot({ path: `${SHOTS}/dropdown-first-run.png` });
});

test('models found elsewhere are offered with no download', async () => {
  const page = await openFirst();
  const found = page.locator('.first .found li');
  assert.equal(await found.locator('.name').innerText(), '~/Downloads');
  assert.equal(await found.locator('.meta').innerText(), 'Ready to use, no download: gemma-4-E2B-it-Q4_0, Qwen3-4B-Q4_K_M');
  await found.locator('button:text("Use these")').click();
  assert.deepEqual((await calls(page, 'use_folder'))[0][1], { path: '/home/x/Downloads' });
});

test('get the starter pack: progress in the card, then the box once the models are in', async () => {
  const page = await openFirst();
  await page.click('#starter');
  assert.equal((await calls(page, 'get_pack'))[0][1].which, 'starter');
  await page.evaluate(() => window.__ch.get_pack.onmessage({ kind: 'Progress', done: 12 * 2 ** 30, total: 36.6 * 2 ** 30 }));
  assert.match(await page.locator('.first .doing').innerText(), /^12\.0 of 36\.6 GB/);
  assert.equal(await page.locator('.first .bar').evaluate(b => b.style.getPropertyValue('--done')), String(12 / 36.6));
  assert.ok(await page.locator('.first button:text("Stop")').isVisible());
  assert.ok(!(await page.locator('#starter').isVisible()));
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse work');
  assert.match(await page.locator('.foot .detail').innerText(), /^The starter pack, 12\.0 of 36\.6 GB/);
  assert.ok(!(await page.locator('.first .found').isVisible()));
  await page.waitForTimeout(400);
  await page.screenshot({ path: `${SHOTS}/dropdown-first-run-getting.png` });
  await page.evaluate(() => { window.__status = { kind: 'Starting', text: 'Adding the new model' }; window.__ch.get_pack.onmessage({ kind: 'Done' }); });
  assert.equal(await page.locator('.first .doing').innerText(), 'Downloaded and checked. Starting the models…');
  await page.evaluate(() => { window.__replies = { first_run: null }; window.__status = { kind: 'Ready' }; });
  await page.waitForSelector('.card[data-view="ask"] .foot .state:text("Ready")');
  assert.ok(await page.locator('#q').isVisible());
});

test('the models downloaded but not starting says why, and the buttons come back', async () => {
  const page = await openFirst();
  await page.click('#starter');
  await page.evaluate(() => { window.__status = { kind: 'Starting', text: 'Adding the new model' }; window.__ch.get_pack.onmessage({ kind: 'Done' }); });
  await page.evaluate(() => { window.__status = { kind: 'Failed', text: 'The graphics card is too full.' }; });
  await page.waitForSelector('.first .doing:text("Could not start the models: The graphics card is too full.")');
  assert.equal(await page.locator('.foot .state').innerText(), 'Could not start');
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse rest');
  assert.ok(await page.locator('#starter').isVisible());
});

test('Stop ends the download, and the next try carries on', async () => {
  const page = await openFirst();
  await page.click('#talk-only');
  assert.equal((await calls(page, 'get_pack'))[0][1].which, 'talk');
  await page.evaluate(() => window.__ch.get_pack.onmessage({ kind: 'Progress', done: 0.5 * 2 ** 30, total: 1.7 * 2 ** 30 }));
  await page.click('.first button:text("Stop")');
  assert.equal((await calls(page, 'stop_download')).length, 1);
  await page.evaluate(f => { window.__replies = { first_run: { ...f, talk: { ...f.talk, left: 1.2 * 2 ** 30 } } }; }, FIRST);
  await page.evaluate(() => window.__ch.get_pack.onmessage({ kind: 'Failed', text: 'Stopped.' }));
  await page.waitForSelector('#talk-only .cost:text("1.2 GB left")');
  assert.equal(await page.locator('.first .doing').innerText(), 'Stopped. It carries on from where it stopped.');
  assert.ok(await page.locator('#starter').isVisible());
});

test('a failed download says why', async () => {
  const page = await openFirst();
  await page.click('#starter');
  await page.evaluate(() => window.__ch.get_pack.onmessage({ kind: 'Failed', text: 'The download of x.gguf was damaged. Try again.' }));
  await page.waitForSelector('.first .doing:text("The download of x.gguf was damaged. Try again.")');
});

test('first run by keyboard: the starter pack has focus, Tab reaches just talk, Enter starts it, Esc closes', async () => {
  const page = await openFirst();
  await page.keyboard.press('Tab');
  assert.ok(await page.evaluate(() => document.activeElement.id === 'talk-only'));
  await page.keyboard.press('Enter');
  assert.equal((await calls(page, 'get_pack'))[0][1].which, 'talk');
  await page.keyboard.press('Escape');
  assert.equal((await calls(page, 'hide_panel')).length, 1);
});

/* states: the app's live picture of what the machine is doing */
const LINE = (state, detail, level = 'work') => ({ state, detail, level, text: `${state} ${detail}` });
const footText = async page => `${await page.locator('.foot .state').innerText()} ${await page.locator('.foot .detail').innerText()}`.trim();

test('the footer says what the machine is doing: loading, unloading, downloading, the voice starting', async () => {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.waitForFunction(() => window.__ch.now);
  for (const [line, want] of [
    [LINE('Loading', 'minicpm5 · 42%'), 'Loading minicpm5 · 42%'],
    [LINE('Unloading', 'qwen3.6'), 'Unloading qwen3.6'],
    [LINE('Voice starting', ''), 'Voice starting'],
    [LINE('Downloading', 'drawing engine 310/650 MB · 2 min'), 'Downloading drawing engine 310/650 MB · 2 min'],
    [LINE('Could not load', 'bad', 'fail'), 'Could not load bad'],
  ]) {
    await push(page, { line });
    await page.waitForFunction(w => `${document.querySelector('.foot .state').textContent} ${document.querySelector('.foot .detail').textContent}`.trim() === w, want);
  }
  assert.equal(await page.locator('svg.horse').getAttribute('class'), 'horse rest', 'a failure is not work');
  await push(page, { line: LINE('Loading', 'minicpm5 · 42%') });
  await page.waitForSelector('svg.horse.work');
  await page.screenshot({ path: `${SHOTS}/dropdown-state-loading.png` });
  // back at rest: Ready, with what is in memory
  await push(page, { line: { state: 'Ready', detail: 'minicpm5 in memory', level: 'rest', text: 'Ready, minicpm5 in memory' } });
  await page.waitForFunction(() => document.querySelector('.foot .detail').textContent === 'minicpm5 in memory');
  assert.equal(await footText(page), 'Ready minicpm5 in memory');
  await page.waitForSelector('svg.horse.rest');
});

test('a model loading while an answer is asked for says Loading, then the words come', async () => {
  const page = await open({ ...READY, pieces: [] });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.waitForFunction(() => window.__ch.now);
  await page.fill('#q', 'Hello?');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.foot .state:text("Thinking")');
  await push(page, { line: LINE('Loading', 'minicpm5 · 7%') });
  await page.waitForFunction(() => document.querySelector('.foot .detail').textContent === 'minicpm5 · 7%');
  await page.screenshot({ path: `${SHOTS}/dropdown-state-asking-loading.png` });
  await push(page, { line: { state: 'Ready', detail: 'minicpm5 in memory', level: 'rest', text: '' } });
  await page.waitForSelector('.foot .state:text("Thinking")');
  await page.evaluate(() => window.__calls.find(c => c[0] === 'ask'));
});

test('the page knows its own listening, speaking and drawing better: those lines do not cover it', async () => {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.waitForFunction(() => window.__ch.now);
  await page.fill('#q', 'Hi');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.foot .state:text("Thinking")');
  await push(page, { line: LINE('Speaking', '') });
  await page.waitForTimeout(300);
  assert.equal(await page.locator('.foot .state').innerText(), 'Thinking');
});

test('nothing is polled at rest: the page asks the app nothing while nothing changes', async () => {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.waitForFunction(() => window.__ch.now);
  await page.waitForTimeout(500);
  const before = await page.evaluate(() => window.__calls.map(c => c[0]));
  await page.waitForTimeout(4000);
  const after = await page.evaluate(() => window.__calls.map(c => c[0]));
  assert.deepEqual(after.slice(before.length), [], 'no calls at rest');
  assert.equal(after.filter(c => c === 'status').length, 1, 'the engine state is looked at once, then pushed');
});

test('a failure the machine reports waits for the page to be at rest: never over the first-run sheet or a new question', async () => {
  const page = await open({ ...NO_MODELS });
  await page.waitForSelector('.card[data-view="first"]');
  await page.waitForFunction(() => window.__ch.now);
  const fail = { state: 'Could not start', detail: 'No models found', level: 'fail', text: 'Could not start: No models found' };
  await push(page, { engine: { kind: 'Failed', text: 'No models found in /home/x/models.' }, line: fail });
  await page.waitForTimeout(300);
  assert.equal(await page.locator('.foot .state').innerText(), 'No models yet');

  const asking = await open({ ...READY, pieces: [] });
  await asking.waitForSelector('.foot .state:text("Ready")');
  await asking.waitForFunction(() => window.__ch.now);
  await push(asking, { line: LINE('Could not load', 'bad', 'fail') });
  await asking.waitForSelector('.foot .state:text("Could not load")');
  await asking.fill('#q', 'Another question, another model');
  await asking.press('#q', 'Enter');
  await asking.waitForTimeout(300);
  assert.equal(await asking.locator('.foot .state').innerText(), 'Thinking');
});

test('while an answer is written, the engine changing waits in one retry, not one per change', async () => {
  const page = await open({ ...READY, pieces: [] });
  await page.waitForSelector('.foot .state:text("Ready")');
  await page.waitForFunction(() => window.__ch.now);
  await page.fill('#q', 'Hello?');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.foot .state:text("Thinking")');
  await page.evaluate(() => {
    window.__retries = 0;
    const st = window.setTimeout;
    window.setTimeout = (f, ms, ...a) => { if (ms === 2000) window.__retries++; return st(f, ms, ...a); };
  });
  for (const t of ['a', 'b', 'c', 'd']) await push(page, { engine: { kind: 'Starting', text: t } });
  assert.equal(await page.evaluate(() => window.__retries), 1);
});

/* one conversation across Ask, Draw and the voice */
const DONE_PIC = (page, path = '/p/horse.png') => page.evaluate(([p, x]) => window.__ch.draw.onmessage({ kind: 'Done', path: x, image: p }), [ONE_PX, path]);
const ONE_PX = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
const asks = page => calls(page, 'ask');

test('the owner\'s timeline: drawn by voice, asked about it while it draws, answered after with the picture, and the next turn goes on in the same conversation', async () => {
  const page = await talking({ ...READY, model: 'gemma-4-e2b', pieces: [...words('A brown horse in a field.'), { kind: 'Done' }] }, 'Draw');
  await heard(page, 'Draw me a picture of a horse.');
  await page.waitForFunction(() => window.__ch.draw);
  const [[, d]] = await calls(page, 'draw');
  assert.equal(d.prompt, 'a horse');
  assert.equal(d.asked, 'Draw me a picture of a horse.');
  assert.equal(d.fresh, true, 'the first thing in a conversation starts it');
  assert.equal(await page.locator('.asked').innerText(), 'Draw me a picture of a horse.', 'what was heard is on the card');
  assert.equal(await page.locator('.turn:not(.was) .by').innerText(), 'Drawing: a horse', 'it says what it did');
  // the conversation goes on: it listens while it draws
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length === 2);
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Step', done: 3, total: 8 }));
  await heard(page, 'What do you think about this first picture?');
  await page.waitForTimeout(150);
  assert.equal((await asks(page)).length, 0, 'not dropped, not asked over the drawing: it waits');
  assert.equal(await page.locator('.foot .state').innerText(), 'Drawing');
  assert.equal(await page.locator('.foot .detail').innerText(), "I'll answer when the picture is done");
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Step', done: 4, total: 8 }));
  assert.equal(await page.locator('.foot .detail').innerText(), "I'll answer when the picture is done", 'the steps do not hide it');
  assert.equal(await page.locator('.turn .later').innerText(), 'What do you think about this first picture?');
  assert.equal(await records(page), 2, 'one question waiting: it stops listening until it is answered');
  await DONE_PIC(page);
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'ask'));
  const [[, a]] = await asks(page);
  assert.equal(a.picture, true, 'sent with the picture');
  assert.equal(a.speak, true);
  assert.deepEqual(a.messages, [['user', 'Draw me a picture of a horse.'], ['assistant', a.messages[1][1]], ['user', 'What do you think about this first picture?']]);
  assert.equal(await page.locator('.past .picture img').count(), 1, 'the picture stays above the answer');
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal(await page.locator('.turn:not(.was) .by').innerText(), 'Answered by gemma-4-e2b');
  await voiceSays(page, { kind: 'Speaking' });
  await voiceSays(page, { kind: 'Done' });
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length >= 3);
  await heard(page, 'Yeah.');
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'ask').length === 2);
  const second = (await asks(page))[1][1];
  assert.equal(second.messages.length, 5, 'the same conversation, with its context');
  assert.equal(second.picture, false, '"Yeah." is not about the picture');
  assert.equal(await page.locator('.pick[aria-pressed="true"]').textContent(), 'Ask', 'a question asked in Draw moved the choice to Ask');
});

test('a typed question while a picture is drawn is answered once it is done', async () => {
  const page = await drawing('a lighthouse');
  await page.click('.pick:text("Ask")');
  await page.fill('#q', 'Why are lighthouses striped?');
  await page.press('#q', 'Enter');
  await page.waitForTimeout(150);
  assert.equal((await asks(page)).length, 0);
  assert.equal(await page.inputValue('#q'), '', 'taken, not ignored');
  assert.equal(await page.locator('.foot .detail').innerText(), "I'll answer when the picture is done");
  await DONE_PIC(page);
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'ask'));
  const [[, a]] = await asks(page);
  assert.equal(a.speak, false);
  assert.equal(a.messages.at(-1)[1], 'Why are lighthouses striped?');
  assert.equal(a.messages.length, 3, 'the picture is part of the conversation');
});

test('a question after a failed picture is still answered, and the failure is on the card', async () => {
  const page = await drawing('a lighthouse');
  await page.click('.pick:text("Ask")');
  await page.fill('#q', 'Still there?');
  await page.press('#q', 'Enter');
  await page.evaluate(() => window.__ch.draw.onmessage({ kind: 'Failed', text: 'The graphics card is too full to draw right now.' }));
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'ask'));
  assert.match(await page.locator('.past .turn').last().innerText(), /The graphics card is too full/);
});

test('a question that fails says why on the card and the footer', async () => {
  const no = 'Not ready yet.';
  const page = await drawing('a horse');
  await DONE_PIC(page);
  await page.waitForSelector('.card[data-state="drawn"]');
  await page.evaluate(n => { window.__replies = { ask: { error: n } }; }, no);
  await page.click('.pick:text("Ask")');
  await page.fill('#q', 'Describe it');
  await page.press('#q', 'Enter');
  await page.waitForSelector('.card[data-state="answered"]');
  assert.equal((await asks(page))[0][1].picture, true);
  assert.equal(await page.locator('.answer').innerText(), no);
  assert.equal(await page.locator('.foot .detail').innerText(), no);
});

test('New while a picture is drawn stops the drawing, so it never joins the new conversation', async () => {
  const page = await drawing('a horse');
  // New is hidden while it draws; the handler still must not leave a drawing running
  await page.evaluate(() => document.querySelector('#fresh').click());
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'stop_draw'));
});

test('a question waiting for the picture is dropped when the panel is put away', async () => {
  const page = await drawing('a lighthouse');
  await page.click('.pick:text("Ask")');
  await page.fill('#q', 'Why are lighthouses striped?');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__events?.['panel-hidden']);
  await page.evaluate(() => window.__events['panel-hidden']({}));
  assert.ok(await page.locator('.turn .later').isHidden());
  await DONE_PIC(page);
  await page.waitForTimeout(200);
  assert.equal((await asks(page)).length, 0, 'not asked, nor said, with the panel hidden');
});

test('the guess: "draw me…" typed in Ask shows Draw it, Enter draws; Alt+Enter flips it back to Ask', async () => {
  const page = await open(READY);
  await page.waitForSelector('.foot .state:text("Ready")');
  assert.ok(!(await page.locator('#guess').isVisible()), 'nothing to say for a plain question');
  assert.equal(await page.getAttribute('#guess', 'aria-live'), 'polite', 'a screen reader hears the guess change');
  await page.fill('#q', 'Draw me a picture of a horse');
  assert.equal(await page.locator('#guess').innerText(), 'Draw it');
  await page.press('#q', 'Alt+Enter');
  assert.equal(await page.locator('#guess').innerText(), 'Ask it');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'q', 'Alt+Enter stays in the box');
  assert.equal(await calls(page, 'draw').then(c => c.length), 0, 'Alt+Enter only flips');
  await page.press('#q', 'Tab');
  assert.notEqual(await page.evaluate(() => document.activeElement.id), 'q', 'Tab moves on, as everywhere');
  await page.focus('#q');
  await page.click('#guess');
  assert.equal(await page.locator('#guess').innerText(), 'Draw it');
  await page.press('#q', 'Enter');
  await page.waitForFunction(() => window.__ch.draw);
  assert.equal((await calls(page, 'draw'))[0][1].prompt, 'a horse');
  assert.ok(!(await page.locator('#guess').isVisible()));
  await page.close();
  const p2 = await open({ ...READY, pieces: [...words('Hm.'), { kind: 'Done' }] });
  await p2.waitForSelector('.foot .state:text("Ready")');
  await p2.fill('#q', 'paint a sunset over the sea');
  await p2.press('#q', 'Alt+Enter');
  await p2.press('#q', 'Enter');
  await p2.waitForFunction(() => window.__calls.some(c => c[0] === 'ask'));
  assert.equal((await calls(p2, 'draw')).length, 0, 'flipped to Ask: asked');
  // in Draw, a question is guessed as Ask
  await p2.click('.pick:text("Draw")');
  await p2.fill('#q', 'what is in it?');
  assert.equal(await p2.locator('#guess').innerText(), 'Ask it');
});

test('the guess by voice: draw says what it did, read this aloud reads, the rest is asked', async () => {
  const page = await spoken();
  await voiceSays(page, { kind: 'Done' });
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length === 2);
  await heard(page, 'Read this aloud.');
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'say'));
  assert.deepEqual((await calls(page, 'say'))[0][1].text, 'Paris.', 'the last answer, read');
  assert.equal((await asks(page)).length, 1);
  await page.close();
  const p2 = await talking(PARIS);
  await heard(p2, 'Can you paint me a picture of a red barn?');
  await p2.waitForFunction(() => window.__ch.draw);
  assert.equal((await calls(p2, 'draw'))[0][1].prompt, 'a red barn');
  assert.equal(await p2.locator('.turn:not(.was) .by').innerText(), 'Drawing: a red barn');
});

test('noise taken for words is not asked: Didn\'t catch that, and it listens again once', async () => {
  const page = await spoken();
  await voiceSays(page, { kind: 'Done' });
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length === 2);
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Recording' }));
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Failed', text: "Didn't catch that." }));
  await page.waitForFunction(() => window.__calls.filter(c => c[0] === 'record').length === 3);
  assert.equal(await page.locator('.foot .detail').innerText(), "Didn't catch that. Say it again");
  // right after the answer, words the speech model was not sure were speech are not asked either
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Done', text: "He'd actually had the contacts I had with me on.", sure: 0.55 }));
  await page.waitForTimeout(200);
  assert.equal((await asks(page)).length, 1, 'only the first question');
  assert.equal(await page.locator('.foot .state').innerText(), "Didn't catch that");
  assert.equal(await records(page), 3, 'twice not caught: the microphone goes off');
  assert.equal(await page.getAttribute('.card', 'data-talk'), null);
});

test('a question pressed for is asked even when the speech model was unsure', async () => {
  const page = await talking(PARIS);
  await page.evaluate(() => window.__ch.record.onmessage({ kind: 'Done', text: 'What is the capital of France?', sure: 0.55 }));
  await page.waitForFunction(() => window.__calls.some(c => c[0] === 'ask'));
});

test('each answer says on the sheet which model wrote it, and keeps it when it moves up', async () => {
  const page = await open({ ...READY, model: 'lfm3-1.7b', pieces: [...words('Hi.'), { kind: 'Done' }] });
  for (const q of ['one', 'two']) {
    await page.fill('#q', q);
    await page.press('#q', 'Enter');
    await page.waitForFunction(n => window.__calls.filter(c => c[0] === 'ask').length === n && document.querySelector('.card').dataset.state === 'answered', q === 'one' ? 1 : 2);
  }
  assert.equal(await page.locator('.turn:not(.was) .by').innerText(), 'Answered by lfm3-1.7b');
  assert.equal(await page.locator('.past .by').innerText(), 'Answered by lfm3-1.7b');
});
