// The dropdown page, driven in a real browser with the app's commands stubbed.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { chromium } from 'playwright-core';

const ROOT = path.resolve(import.meta.dirname, '../dropdown');
const SHOTS = path.resolve(import.meta.dirname, '../../docs/design/screens');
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
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  await page.addInitScript(s => {
    window.__calls = [];
    let n = 0;
    class Channel { constructor() { this.onmessage = () => {}; } }
    window.__TAURI__ = { core: { Channel, invoke: async (cmd, args) => {
      window.__calls.push([cmd, args]);
      if (cmd === 'status') return s.status[Math.min(n++, s.status.length - 1)];
      if (cmd === 'ask') {
        s.pieces.forEach((p, i) => setTimeout(() => args.on.onmessage(p), 60 * (i + 1)));
        return null;
      }
      return null;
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
  assert.equal(await page.locator('#q').getAttribute('placeholder'), 'What do you want?');
  assert.equal(await page.locator('.pick[aria-pressed="true"]').innerText(), 'Ask');
  assert.equal(await page.locator('.pick:disabled').count(), 3);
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
