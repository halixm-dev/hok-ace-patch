// node --test tools/log_relay/worker.test.mjs
import assert from 'node:assert/strict';
import { afterEach, test } from 'node:test';
import relay, { MAX_BYTES, summary } from './worker.mjs';

const WEBHOOK = 'https://discord.test/api/webhooks/1/secret';
const LOG = '== Environment ==\napp: 2.2.2.2 (1)\ndevice: X / `@everyone` / Y\nandroid: 14 API 34\nother: no\n';
const realFetch = globalThis.fetch;
const realError = console.error;
afterEach(() => { globalThis.fetch = realFetch; console.error = realError; });

const limiter = (success, keys = []) => ({ limit: async ({ key }) => { keys.push(key); return { success }; } });
const environment = (changes = {}) => ({
  DISCORD_WEBHOOK_URL: WEBHOOK, PER_SENDER: limiter(true), EVERYONE: limiter(true), ...changes,
});
const post = (body = LOG, headers = {}) => new Request('https://relay.test/', {
  method: 'POST',
  body,
  headers: { 'content-type': 'text/plain; charset=utf-8', 'content-length': `${body.length}`,
    'cf-connecting-ip': '203.0.113.9', ...headers },
});
function discord(answer) {
  const calls = [];
  globalThis.fetch = async (url, init) => { calls.push({ url, init }); return answer(); };
  return calls;
}

test('a log is posted as a file, with its code and no mentions or address', async () => {
  const calls = discord(() => new Response('{}'));
  const answer = await relay.fetch(post(), environment());
  const { code } = await answer.json();
  assert.equal(answer.status, 200);
  assert.match(code, /^[A-Z2-9]{6}$/);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, WEBHOOK);
  const form = calls[0].init.body;
  const message = JSON.parse(form.get('payload_json'));
  assert.deepEqual(message.allowed_mentions, { parse: [] });
  assert.ok(message.content.includes(code) && message.content.includes('app: 2.2.2.2'));
  assert.ok(!message.content.includes('other') && !message.content.includes('203.0.113.9'));
  assert.equal(form.get('files[0]').name, `hok-ace-log-${code}.txt`);
  assert.equal(await form.get('files[0]').text(), LOG);
});

test('the summary cannot leave its code block', () => {
  assert.equal(summary('device: ```\u0007x\nandroid: 14'), 'device:     x\nandroid: 14');
  assert.equal(summary(`app: ${'x'.repeat(500)}`).length, 160);
});

test('the summary leads with the answers and fits in one Discord message', () => {
  const long = '王'.repeat(500);
  const log = `== Player report ==\nwhat went wrong: ${long}\nbefore that: ${long}\n\n`
    + ['app', 'device', 'android', 'memory', 'shell provider'].map((key) => `${key}: ${'y'.repeat(300)}\n`).join('');
  const lines = summary(log).split('\n');
  assert.equal(lines.length, 7);
  assert.ok(lines[0].startsWith('what went wrong: 王') && lines[2].startsWith('app: '));
  assert.ok(summary(log).length < 1900);
  assert.equal(summary('what went wrong: a\u202eb\u2028c'), 'what went wrong: a b c');
});

test('no answer is long enough to push the rest out of the message', async () => {
  // One character on screen can be many: a family emoji, or a letter under 70 accents.
  for (const character of ['👨‍👩‍👧‍👦', `x${'\u0301'.repeat(70)}`]) {
    const calls = discord(() => new Response('{}'));
    const long = character.repeat(500);
    const log = `== Player report ==\nwhat went wrong: ${long}\nbefore that: ${long}\n\n${LOG}`;
    await relay.fetch(post(log), environment());
    const form = calls[0].init.body;
    const { content } = JSON.parse(form.get('payload_json'));
    assert.ok(content.includes('\nbefore that: ') && content.includes('\napp: 2.2.2.2'));
    assert.ok(!content.includes('\ufffd'));
    assert.equal(await form.get('files[0]').text(), log);
  }
});

test('a request that breaks a limit never reaches Discord', async () => {
  const calls = discord(() => new Response('{}'));
  const keys = [];
  const cases = [
    [405, new Request('https://relay.test/'), environment()],
    [503, post(), environment({ DISCORD_WEBHOOK_URL: undefined })],
    [429, post(), environment({ PER_SENDER: limiter(false, keys) })],
    [429, post(), environment({ EVERYONE: limiter(false) })],
    [415, post(LOG, { 'content-type': 'application/json' }), environment()],
    [411, post(LOG, { 'content-length': '' }), environment()],
    [413, post(LOG, { 'content-length': `${MAX_BYTES + 1}` }), environment()],
    [413, post('x'.repeat(MAX_BYTES + 1), { 'content-length': '5' }), environment()],
  ];
  for (const [status, request, env] of cases) assert.equal((await relay.fetch(request, env)).status, status);
  assert.deepEqual(keys, ['203.0.113.9']);
  assert.equal(calls.length, 0);
});

test('a Discord failure is an error that never names the webhook', async () => {
  const lines = [];
  console.error = (line) => lines.push(line);
  for (const answer of [() => new Response('no', { status: 429 }), () => { throw new Error(WEBHOOK); }]) {
    discord(answer);
    const result = await relay.fetch(post(), environment());
    assert.equal(result.status, 502);
    assert.ok(!(await result.text()).includes('secret'));
  }
  assert.equal(lines.length, 2);
  assert.ok(!lines.join().includes('secret'));
});
