// Receives a log from the patcher's "Send log" and posts it to one Discord channel.
// The webhook URL is the Worker secret DISCORD_WEBHOOK_URL. It never ships in the app, because anyone
// who holds it can post to the channel or delete the webhook. This address is public, so every request
// is untrusted: it is counted, bounded and posted as a plain file that can mention nobody.

export const MAX_BYTES = 8 * 1024 * 1024; // The app's largest log is about 4 MiB.
const DISCORD_TIMEOUT_MS = 20_000;
const ANSWER_KEYS = ['what went wrong', 'before that']; // The app puts these first.
const SUMMARY_KEYS = [...ANSWER_KEYS, 'app', 'device', 'android', 'memory', 'shell provider'];
const HEAD_LINES = 40; // The answers and the Environment section.
const LINE_BYTES = 2048; // More than the summary shows of one line, in any script.
const CODE_LETTERS = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789'; // 32 letters, none easily misread.

const reply = (status, body) => Response.json(body, { status, headers: { 'cache-control': 'no-store' } });

function newCode() {
  return Array.from(crypto.getRandomValues(new Uint8Array(6)), (byte) => CODE_LETTERS[byte & 31]).join('');
}

/** The start of each of the first lines, so that no answer, however long, can push out the lines after it. */
function head(log) {
  const bytes = new Uint8Array(log);
  const lines = [];
  for (let start = 0; start < bytes.length && lines.length < HEAD_LINES;) {
    const newline = bytes.indexOf(10, start);
    const end = newline < 0 ? bytes.length : newline;
    lines.push(new TextDecoder().decode(bytes.subarray(start, Math.min(end, start + LINE_BYTES))));
    start = end + 1;
  }
  return lines.join('\n');
}

/** The player's answers and the few Environment lines that sort a report, made safe for a code block. */
export function summary(head) {
  return head
    .split('\n')
    .filter((line) => SUMMARY_KEYS.some((key) => line.startsWith(`${key}: `)))
    .slice(0, SUMMARY_KEYS.length)
    // Discord takes 2000 characters: two answers and five short lines stay below it.
    .map((line) => [...line.replace(/[\p{C}\p{Zl}\p{Zp}`]/gu, ' ')]
      .slice(0, /^(what went wrong|before that): /.test(line) ? 320 : 160).join(''))
    .join('\n');
}

export default {
  async fetch(request, env) {
    if (request.method !== 'POST') return reply(405, { error: 'method' });
    if (!env.DISCORD_WEBHOOK_URL) return reply(503, { error: 'closed' });

    // The sender's address is only the counter's key. It is not logged or passed on.
    const sender = request.headers.get('cf-connecting-ip') ?? 'unknown';
    if (!(await env.PER_SENDER.limit({ key: sender })).success) return reply(429, { error: 'busy' });
    if (!(await env.EVERYONE.limit({ key: 'all' })).success) return reply(429, { error: 'busy' });

    if (!request.headers.get('content-type')?.startsWith('text/plain')) return reply(415, { error: 'type' });
    const length = Number(request.headers.get('content-length'));
    if (!(length > 0)) return reply(411, { error: 'length' });
    if (length > MAX_BYTES) return reply(413, { error: 'size' });
    const log = await request.arrayBuffer();
    if (log.byteLength === 0 || log.byteLength > MAX_BYTES) return reply(413, { error: 'size' });

    const code = newCode();
    const about = summary(head(log));
    const form = new FormData();
    form.set('payload_json', JSON.stringify({
      content: `Log **${code}**${about ? `\n\`\`\`\n${about}\n\`\`\`` : ''}`,
      allowed_mentions: { parse: [] },
    }));
    form.set('files[0]', new Blob([log], { type: 'text/plain' }), `hok-ace-log-${code}.txt`);
    try {
      const posted = await fetch(env.DISCORD_WEBHOOK_URL, {
        method: 'POST',
        body: form,
        signal: AbortSignal.timeout(DISCORD_TIMEOUT_MS),
      });
      if (posted.ok) return reply(200, { code });
      console.error(`Discord answered ${posted.status}`);
    } catch (error) {
      console.error(`Discord not reached: ${error.name}`); // The message could quote the webhook URL.
    }
    return reply(502, { error: 'discord' });
  },
};
