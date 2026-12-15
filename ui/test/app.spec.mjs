// The full app's page, driven in a real browser with the app's commands stubbed.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { chromium } from 'playwright-core';

// served the way the app serves it: the dropdown's folder, with the full app at app/
const ROOT = path.resolve(import.meta.dirname, '../dropdown');
// screenshots go to a scratch folder; SHOTS_TO_DOCS=1 refreshes the committed ones in docs/design/screens
const SHOTS = path.resolve(import.meta.dirname, process.env.SHOTS_TO_DOCS === '1' ? '../../docs/design/screens' : 'shots');
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' };
let server, browser, url;

before(async () => {
  server = http.createServer((req, res) => {
    const f = path.join(ROOT, decodeURIComponent(new URL(req.url, 'http://x').pathname));
    if (!f.startsWith(ROOT) || !fs.existsSync(f) || fs.statSync(f).isDirectory()) { res.writeHead(404); return res.end(); }
    res.writeHead(200, { 'Content-Type': TYPES[path.extname(f)] || 'application/octet-stream' });
    fs.createReadStream(f).pipe(res);
  }).listen(0, '127.0.0.1');
  await new Promise(r => server.once('listening', r));
  url = `http://127.0.0.1:${server.address().port}/app/index.html`;
  browser = await chromium.launch();
  fs.mkdirSync(SHOTS, { recursive: true });
});
after(async () => { await browser?.close(); server?.close(); });

// a small grey PNG standing in for a picture
const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAMAAACdt4HsAAAAIGNIUk0AAHomAACAhAAA+gAAAIDoAAB1MAAA6mAAADqYAAAXcJy6UTwAAADAUExURdnc4dfa39bZ3tTX3NLV2tDT2c/S183Q1cvO1MnN0sjL0MbJz8THzcLGy8HEyr/CyL3Bxru/xbq9w7i7wba6wLS4vrO2vLG1u6+zua2xt6yvtqqutKissqaqsaWpr6OnraGlrJ+jqp6iqJygp5qepZido5ebopWZoJOXnpGWnZCUm46SmYyRmIqPlomNlIeLk4WKkYOIj4KGjoCFjH6DinyBiXt/h3l+hXd8hHV6gnR5gHJ3f3B1fW5ze21yemtweDZY1/8AAAAHdElNRQfqDA4WGxz7uEBhAAAAJXRFWHRkYXRlOmNyZWF0ZQAyMDI2LTEyLTE0VDIyOjI3OjI4KzAwOjAwdmEcRQAAACV0RVh0ZGF0ZTptb2RpZnkAMjAyNi0xMi0xNFQyMjoyNzoyOCswMDowMAc8pPkAAAAodEVYdGRhdGU6dGltZXN0YW1wADIwMjYtMTItMTRUMjI6Mjc6MjgrMDA6MDBQKYUmAAAAkklEQVRYw6XBgwEDAADAsM62bdve/v9qRzQBKyARlAhJhCUiElGJmERcIiGRlEhJpCUyElmJnEReoiBRlChJlCUqElWJmkRdoiHRlGhJtCU6El2JnkRfYiAxlBhJjCUmElOJmcRcYiGxlFhJrCU2EluJncRe4iBxlDhJnCUuEleJm8Rd4iHxlHhJvCU+El+Jn/QHWvv4EDQtrq4AAAAASUVORK5CYII=';
const now = Math.floor(Date.now() / 1000);
const SHEETS = [
  { id: 'a', kind: 'ask', title: 'Why is the sky orange at sunset?', created: now - 60, prompt: 'Why is the sky orange at sunset?', seed: 3, model: 'MiniCPM5-15B-A2.5B-Q4_K_M', took_ms: 4200,
    turns: [['user', 'Why is the sky orange at sunset?'], ['assistant', 'At sunset the light crosses **far more air**.\n\n- blue is spent\n- orange arrives'], ['user', 'And at noon?'], ['assistant', 'Less air, so it stays blue.']], text: '', files: [] },
  { id: 'b', kind: 'draw', title: 'A lighthouse on a cliff at dusk', created: now - 3600, prompt: 'A lighthouse on a cliff at dusk', seed: 7, took_ms: 41000, turns: [], text: '', files: ['picture.png'] },
  { id: 'c', kind: 'listen', title: 'monday-call.mp3', created: now - 86400 * 2, prompt: 'monday-call.mp3', seed: 11, took_ms: 3800, model: 'cohere-transcribe', turns: [], text: 'We agreed to ship on Friday.\nAnna takes the notes.', files: [] },
  { id: 'd', kind: 'speak', title: 'Good morning, the kettle is on.', created: now - 86400 * 9, prompt: 'Good morning, the kettle is on.', seed: 19, took_ms: 2900, turns: [], text: '', files: [] },
];
const COMPUTER = { cards: [{ name: 'NVIDIA RTX A1000 Laptop GPU', vram: 4 * 2 ** 30 }], ram: 31 * 2 ** 30, cpu: '12th Gen Intel(R) Core(TM) i7-12700H', threads: 20 };
const MODELS = [
  { id: 'LFM3-1.7B-Q8_0', size: 1.8 * 2 ** 30, roles: ['quick'], state: { kind: 'Unloaded' }, inputs: [], context: 32768 },
  { id: 'MiniCPM5-15B-A2.5B-Q4_K_M', size: 9.1 * 2 ** 30, roles: ['talk'], state: { kind: 'Loaded' }, inputs: [], context: 32768 },
  { id: 'Huge-400B', size: 200 * 2 ** 30, roles: [], state: { kind: 'Unloaded' }, inputs: [], context: 0 },
];

const ROLES = {
  roles: [
    { role: 'talk', current: 'MiniCPM5-15B-A2.5B-Q4_K_M', speaker: null, choices: [
      { id: 'LFM3-1.7B-Q8_0', size: 1.8 * 2 ** 30, fit: 'Fits on the graphics card, fast', folder: '', speakers: [], default_speaker: null },
      { id: 'MiniCPM5-15B-A2.5B-Q4_K_M', size: 9.1 * 2 ** 30, fit: 'Part on the graphics card, slower', folder: '', speakers: [], default_speaker: null }] },
    { role: 'listen', current: 'cohere-transcribe-2.0-nano-Q8_0', speaker: null, choices: [] },
    { role: 'voice', current: 'pocket-tts-en', speaker: 'alba', choices: [
      { id: 'pocket-tts-en', size: 203 * 2 ** 20, fit: 'Runs on the processor', folder: 'pocket-tts', speakers: ['alba', 'jean'], default_speaker: null }] },
    { role: 'voice-to-voice', current: null, speaker: null, choices: [
      { id: 'LFM3-Omni-2B-Q4_K_M', size: 1.5 * 2 ** 30, fit: 'Fits on the graphics card, fast', folder: '', speakers: [], default_speaker: null }] },
  ],
  tried: [],
};

async function open(over = {}) {
  const page = await browser.newPage({ viewport: { width: 1200, height: 760 } });
  page.on('dialog', d => { page.__dialog = true; d.dismiss(); });
  await page.addInitScript(s => {
    window.__calls = [];
    let sheets = s.sheets;
    class Channel { constructor() { this.onmessage = () => {}; } }
    window.__TAURI__ = { core: { Channel, invoke: async (cmd, args) => {
      window.__calls.push([cmd, args]);
      if (cmd === 'roles') return window.__roles ?? s.roles;
      if (cmd === 'hear_voice') { window.__hear = args.on; return null; }
      if (cmd === 'list_sheets') return window.__more ? [...window.__more, ...sheets] : sheets;
      if (cmd === 'sheet_file') return s.png;
      if (cmd === 'delete_sheet') { sheets = sheets.filter(x => x.id !== args.id); return null; }
      if (cmd === 'this_computer') return s.computer;
      if (cmd === 'models') return s.models;
      if (cmd === 'watch_now') { window.__now = args.on; return null; }
      return null;
    } } };
  }, { sheets: SHEETS, computer: COMPUTER, models: MODELS, png: PNG, roles: ROLES, ...over });
  await page.goto(url);
  await page.waitForSelector('.stack [role="option"], .empty:not([hidden])');
  return page;
}
const calls = (page, cmd) => page.evaluate(c => window.__calls.filter(x => x[0] === c), cmd);

test('the stack lists every sheet newest first and opens the newest', async () => {
  const page = await open();
  const titles = await page.locator('.stack [role="option"] b').allInnerTexts();
  assert.deepEqual(titles, SHEETS.map(s => s.title));
  assert.equal(await page.locator('.stack [aria-selected="true"] b').innerText(), SHEETS[0].title);
  assert.equal(await page.locator('.stack [role="option"]').nth(1).locator('img').getAttribute('src'), `data:image/png;base64,${PNG}`);
  assert.equal(await page.locator('.sheet .q').first().innerText(), 'Why is the sky orange at sunset?');
  assert.equal(await page.locator('.sheet .a strong').innerText(), 'far more air');
  assert.equal(await page.locator('.sheet .a li').count(), 2);
  assert.equal(await page.locator('.sheet .q').count(), 2, 'the whole conversation');
  const facts = await page.locator('.facts').innerText();
  assert.match(facts, /MiniCPM5-15B-A2.5B-Q4_K_M/);
  assert.match(facts, /4 seconds/);
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${SHOTS}/app-ask.png` });
});

test('coming back to the window shows what the panel made meanwhile, and keeps the open sheet', async () => {
  const page = await open();
  await page.locator('.stack [role="option"]').nth(1).click();
  const was = await page.locator('.stack [aria-selected="true"] b').innerText();
  await page.evaluate(s => { window.__more = [{ ...s, id: 'new-one', title: 'Made in the panel just now' }]; window.dispatchEvent(new Event('focus')); }, SHEETS[0]);
  await page.waitForSelector('.stack [role="option"] b:text("Made in the panel just now")');
  assert.equal(await page.locator('.stack [aria-selected="true"] b').innerText(), was);
  assert.ok(await page.evaluate(() => document.activeElement.getAttribute('aria-selected') === 'true'), 'the keys stay on the open sheet');
});

test('coming back to the window while on This computer stays there', async () => {
  const page = await open();
  await page.click('#computer');
  await page.waitForSelector('body[data-view="computer"]');
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await page.waitForTimeout(300);
  assert.equal(await page.evaluate(() => document.body.dataset.view), 'computer');
});

test('a refresh while the window first loads never moves the reader back to the newest sheet', async () => {
  const page = await open();
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await page.keyboard.press('End');
  await page.waitForTimeout(300);
  assert.equal(await page.locator('.stack [aria-selected="true"] b').innerText(), SHEETS.at(-1).title);
  assert.ok(await page.evaluate(() => document.activeElement.getAttribute('aria-selected') === 'true'));
});

test('a picture, a recording and spoken words open as what they are', async () => {
  const page = await open();
  await page.locator('.stack [role="option"]').nth(1).click();
  assert.equal(await page.locator('.sheet img').getAttribute('src'), `data:image/png;base64,${PNG}`);
  assert.equal(await page.locator('.sheet img').getAttribute('alt'), 'A lighthouse on a cliff at dusk');
  await page.screenshot({ path: `${SHOTS}/app-draw.png` });
  await page.locator('.stack [role="option"]').nth(2).click();
  assert.equal(await page.locator('.sheet .a').innerText(), 'We agreed to ship on Friday.\nAnna takes the notes.');
  assert.match(await page.locator('.facts').innerText(), /recording/);
  await page.locator('.stack [role="option"]').nth(3).click();
  assert.equal(await page.locator('.sheet .a').innerText(), 'Good morning, the kettle is on.');
});

test('markdown-shaped untrusted text stays text', async () => {
  const evil = '<img src=x onerror="window.pwned=1"> **<b>bold</b>** `<script>window.pwned=2</script>`';
  const sheets = [
    { ...SHEETS[0], title: evil, turns: [['user', evil], ['assistant', evil]] },
    { ...SHEETS[2], id: 'l', title: evil, text: evil },
  ];
  const page = await open({ sheets });
  assert.equal(await page.locator('.win img[src="x"], .win script, .sheet b').count(), 0);
  assert.equal(await page.locator('.stack [role="option"] b').first().innerText(), evil);
  assert.equal(await page.locator('.sheet .q').innerText(), evil);
  assert.match(await page.locator('.sheet .a').innerText(), /<img src=x onerror="window.pwned=1">/);
  await page.locator('.stack [role="option"]').nth(1).click();
  assert.equal(await page.locator('.sheet .a').innerText(), evil);
  assert.equal(await page.evaluate(() => window.pwned), undefined);
});

test('the stack has the keys first; arrows move in it, and Tab goes on to This computer, then Delete', async () => {
  const page = await open();
  assert.equal(await page.evaluate(() => document.activeElement.getAttribute('aria-selected')), 'true');
  await page.keyboard.press('ArrowDown');
  assert.equal(await page.evaluate(() => document.activeElement.querySelector('b').textContent), SHEETS[1].title);
  assert.equal(await page.locator('.stack [aria-selected="true"] b').innerText(), SHEETS[1].title);
  await page.keyboard.press('End');
  assert.equal(await page.locator('.stack [aria-selected="true"] b').innerText(), SHEETS[3].title);
  await page.keyboard.press('ArrowUp');
  assert.equal(await page.locator('.stack [aria-selected="true"] b').innerText(), SHEETS[2].title);
  await page.keyboard.press('Tab');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'computer');
  await page.keyboard.press('Tab');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'delete');
});

test('delete asks first inside the page; Esc keeps the sheet, Delete removes it', async () => {
  const page = await open();
  await page.click('#delete');
  assert.ok(await page.locator('.confirm').isVisible());
  assert.equal(await page.evaluate(() => document.activeElement.id), 'keep');
  await page.screenshot({ path: `${SHOTS}/app-delete.png` });
  await page.keyboard.press('Escape');
  assert.ok(!(await page.locator('.confirm').isVisible()));
  assert.equal(await page.evaluate(() => document.activeElement.id), 'delete');
  assert.equal((await calls(page, 'delete_sheet')).length, 0);
  await page.click('#delete');
  await page.click('#yes');
  await page.waitForFunction(() => document.querySelectorAll('.stack [role="option"]').length === 3);
  assert.deepEqual((await calls(page, 'delete_sheet')).map(c => c[1].id), ['a']);
  assert.equal(await page.locator('.stack [aria-selected="true"] b').innerText(), SHEETS[1].title);
  assert.equal(page.__dialog, undefined, 'no browser dialog');
});

test('with no sheets it says where they come from', async () => {
  const page = await open({ sheets: [] });
  assert.match(await page.locator('.empty').innerText(), /dropdown/);
  assert.ok(!(await page.locator('#delete').isVisible()));
});

test('This computer: the card, memory, processor and how each model fits', async () => {
  const page = await open();
  await page.click('#computer');
  await page.waitForSelector('.models tbody tr');
  const hw = await page.locator('.hw').innerText();
  assert.match(hw, /4\s*GB\s+NVIDIA RTX A1000 Laptop GPU/);
  assert.match(hw, /31\s*GB/);
  assert.match(hw, /i7-12700H/);
  assert.doesNotMatch(hw, /\(R\)|\(TM\)/);
  const rows = await page.locator('.models tbody tr').allInnerTexts();
  assert.equal(rows.length, 3);
  assert.match(rows[0], /LFM3-1.7B-Q8_0[\s\S]*1.8 GB[\s\S]*Fits on the graphics card/);
  assert.match(rows[1], /Part on the graphics card/);
  assert.match(rows[2], /Too big for this computer/);
  assert.equal(await page.locator('.models canvas').count(), 3);
  await page.waitForTimeout(200);
  await page.screenshot({ path: `${SHOTS}/app-computer.png` });
  await page.locator('.stack [role="option"]').first().click();
  assert.ok(await page.locator('.sheet').isVisible());
});

test('This computer has the same roles: change one, hear a voice', async () => {
  const page = await open();
  await page.click('#computer');
  await page.waitForSelector('#roles-app .task');
  assert.deepEqual(await page.locator('#roles-app .task .top .name').allInnerTexts(),
    ['Answers what you type', 'Writes down speech', 'Reads aloud', 'Hears and answers aloud']);
  assert.equal(await page.locator('.task[data-role="voice"] .now').innerText(), 'pocket-tts, Alba');
  assert.match(await page.locator('.task[data-role="voice-to-voice"]').innerText(), /When one is chosen, Talk sends what you say to it as sound, and it answers aloud./);
  await page.locator('.task[data-role="talk"] button:text("Change")').click();
  await page.evaluate(r => { r.roles[0].current = 'LFM3-1.7B-Q8_0'; window.__roles = r; }, structuredClone(ROLES));
  await page.locator('.task[data-role="talk"] .option[data-id="LFM3-1.7B-Q8_0"]').click();
  assert.deepEqual((await calls(page, 'use_for'))[0][1], { role: 'talk', id: 'LFM3-1.7B-Q8_0' });
  await page.waitForSelector('.task[data-role="talk"] .now:text("LFM3-1.7B-Q8_0")');
  await page.locator('.task[data-role="voice"] button:text("Change")').click();
  await page.locator('.task[data-role="voice"] button:text("Hear it")').click();
  assert.deepEqual((await calls(page, 'hear_voice'))[0][1].speaker, 'alba');
  await page.evaluate(() => window.__hear.onmessage({ kind: 'Speaking' }));
  await page.waitForSelector('.said:text("Speaking a short sample")');
  await page.screenshot({ path: `${SHOTS}/app-computer-roles.png`, fullPage: true });
});

/* This computer: what is running now, what is missing, and the memory used and free */
const NOW = {
  engine: { kind: 'Ready' },
  line: { state: 'Loading', detail: 'minicpm5 · 42%', level: 'work', text: 'Loading minicpm5 · 42%' },
  running: [
    { kind: 'model', id: 'MiniCPM5-15B-A2.5B-Q4_K_M', name: 'MiniCPM5-15B-A2.5B-Q4_K_M, answers what you type', state: 'Loading', progress: 0.42, text: 'Loading, 42%', gpu: 0, ram: 0, act: { label: 'Unload', cmd: 'unload', id: 'MiniCPM5-15B-A2.5B-Q4_K_M' } },
    { kind: 'model', id: 'cohere-transcribe', name: 'cohere-transcribe, writes down speech', state: 'Ready', progress: null, text: 'Ready, 620 MB in memory', gpu: 0, ram: 620 * 2 ** 20, act: { label: 'Unload', cmd: 'unload', id: 'cohere-transcribe' } },
  ],
  missing: [{ job: 'Draws pictures', text: 'No drawing model.', fix: { label: 'Get FLUX 3 Klein, 5.9 GB', cmd: 'get_model', id: 'flux3-image-klein' } }],
  memory: { ram_used: 12.4 * 2 ** 30, ram_total: 31 * 2 ** 30, gpu_used: 1.2 * 2 ** 30, gpu_total: 4 * 2 ** 30 },
};

test('This computer shows Running now, Missing, and the memory used and free, live', async () => {
  const page = await open();
  await page.click('#computer');
  await page.waitForFunction(() => window.__now);
  await page.evaluate(n => window.__now.onmessage(n), NOW);
  await page.waitForSelector('#running-app .run[data-state="Loading"]');
  assert.deepEqual(await page.locator('#running-app .run .name').allInnerTexts(), NOW.running.map(t => t.name));
  assert.equal(await page.locator('#running-app .run').nth(1).locator('.meta').innerText(), 'Ready, 620 MB in memory');
  assert.equal(await page.locator('#missing-app .gap .name').innerText(), 'Draws pictures');
  const mem = await page.locator('.mem').innerText();
  assert.match(mem, /1\.2\s*of 4 GB used/);
  assert.match(mem, /2\.8 GB free/);
  assert.match(mem, /12\s*of 31 GB used/);
  await page.waitForTimeout(200);
  await page.screenshot({ path: `${SHOTS}/app-running-now.png` });
  await page.locator('#running-app .run').first().locator('button.act').click();
  assert.deepEqual((await calls(page, 'unload')).map(c => c[1]), [{ id: 'MiniCPM5-15B-A2.5B-Q4_K_M' }]);
  await page.locator('#missing-app button.act').click();
  assert.equal((await calls(page, 'get_model'))[0][1].id, 'flux3-image-klein');
  // a change comes in: it is shown with nothing asked
  const n = (await page.evaluate(() => window.__calls.length));
  await page.evaluate(n => window.__now.onmessage({ ...n, running: [], missing: [], memory: { ...n.memory, gpu_used: null, gpu_total: null } }), NOW);
  await page.waitForSelector('#running-app .run.quiet');
  assert.ok(await page.locator('#missing-h').isHidden());
  assert.doesNotMatch(await page.locator('.mem').innerText(), /graphics card/i);
  assert.equal(await page.evaluate(() => window.__calls.length), n);
});

test('every screen of the full app says what the machine is doing, and the horse works while it does', async () => {
  const page = await open();
  await page.waitForFunction(() => window.__now);
  await page.evaluate(n => window.__now.onmessage(n), NOW);
  await page.waitForFunction(() => document.querySelector('.doing-now').textContent === 'Loading minicpm5 · 42%');
  assert.equal(await page.locator('.mark svg').getAttribute('class'), 'horse work');
  await page.screenshot({ path: `${SHOTS}/app-doing-now.png` });
  await page.evaluate(n => window.__now.onmessage({ ...n, line: { state: 'Ready', detail: 'minicpm5 in memory', level: 'rest', text: 'Ready, minicpm5 in memory' } }), NOW);
  await page.waitForFunction(() => document.querySelector('.doing-now').textContent === 'Ready, minicpm5 in memory');
  assert.equal(await page.locator('.mark svg').getAttribute('class'), 'horse rest');
});

test('a conversation with pictures in it shows every turn, each picture where it was drawn', async () => {
  const talk = { id: 'p', kind: 'draw', title: 'Draw me a picture of a horse.', created: now, prompt: 'Draw me a picture of a horse.', seed: 5, model: 'gemma-4-e2b', took_ms: 3000,
    turns: [['user', 'Draw me a picture of a horse.'], ['picture', 'picture.png'], ['user', 'What do you think about it?'], ['assistant', 'A calm brown horse.'], ['user', 'And a cat.'], ['picture', 'picture-2.png']],
    text: '', files: ['picture.png', 'picture-2.png'] };
  const page = await open({ sheets: [talk, ...SHEETS] });
  await page.waitForFunction(() => document.querySelectorAll('.sheet figure.picture img[src^="data:"]').length === 2);
  assert.deepEqual(await page.locator('.sheet .q').allInnerTexts(), ['Draw me a picture of a horse.', 'What do you think about it?', 'And a cat.']);
  assert.equal(await page.locator('.sheet .a').innerText(), 'A calm brown horse.');
  const asked = (await calls(page, 'sheet_file')).map(c => c[1].name);
  assert.ok(asked.includes('picture.png') && asked.includes('picture-2.png'), asked.join());
  assert.match(await page.locator('.facts').innerText(), /gemma-4-e2b/);
});
