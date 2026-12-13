#!/usr/bin/env node
/**
 * Checks the bridge host's ready processes (docs/CLAUDE-API.md "Ready
 * processes") with the Claude Code the Agent SDK bundles, against a local
 * fake Messages API: no tokens, no sign-in, a throwaway config folder that is
 * deleted afterwards. Run it after an Agent SDK update, and on each computer
 * before a release:
 *
 *   npm run sidecar:build
 *   node scripts/spare-check.mjs [path/to/bridge-host.js]
 *
 * It times five cold starts against five ready ones (from the message to the
 * conversation's first API request), then checks that a ready process takes
 * a new conversation, that one it cannot take (a missing folder, not asked
 * for, died, closed while it starts) is let go and the conversation starts as
 * before, and that nothing is left running when the host's input closes.
 * Exits non-zero on the first failure.
 */
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { spawn, execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const HOST = path.resolve(
  process.argv[2] ?? path.join(here, '..', 'sidecar', 'dist', 'bridge-host.js'),
);
const scratch = mkdtempSync(path.join(os.tmpdir(), 'mc-spare-check-'));
const cfg = path.join(scratch, 'config');
const work = path.join(scratch, 'work');
const park = path.join(scratch, 'park');
for (const d of [cfg, work, park]) mkdirSync(d, { recursive: true });

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let host;
let server;
function finish(code) {
  try {
    host?.stdin.end();
  } catch {
    // going away regardless
  }
  server?.close();
  setTimeout(() => {
    try {
      rmSync(scratch, { recursive: true, force: true });
    } catch (e) {
      console.log(`left ${scratch}: ${e.message}`);
    }
    process.exit(code);
  }, 1500);
}
function check(ok, what, detail) {
  if (ok) return;
  console.log(`FAILED: ${what}${detail === undefined ? '' : ` — ${JSON.stringify(detail)}`}`);
  finish(1);
  throw new Error('stopped');
}

// The fake Messages API: every message is answered "OK".
let posts = [];
const sse = (res, event, data) => res.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`);
server = http.createServer((req, res) => {
  const chunks = [];
  req.on('data', (c) => chunks.push(c));
  req.on('end', () => {
    if (req.method !== 'POST' || !req.url.split('?')[0].endsWith('/v1/messages')) {
      res.writeHead(404);
      return res.end('{}');
    }
    posts.push(performance.now());
    let body = {};
    try {
      body = JSON.parse(Buffer.concat(chunks).toString() || '{}');
    } catch {
      // answered all the same
    }
    const message = {
      id: `msg_${randomUUID().slice(0, 8)}`,
      type: 'message',
      role: 'assistant',
      model: body.model ?? 'm',
      content: [],
      stop_reason: null,
      stop_sequence: null,
      usage: { input_tokens: 10, output_tokens: 1 },
    };
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    sse(res, 'message_start', { type: 'message_start', message });
    sse(res, 'content_block_start', {
      type: 'content_block_start',
      index: 0,
      content_block: { type: 'text', text: '' },
    });
    sse(res, 'content_block_delta', {
      type: 'content_block_delta',
      index: 0,
      delta: { type: 'text_delta', text: 'OK' },
    });
    sse(res, 'content_block_stop', { type: 'content_block_stop', index: 0 });
    sse(res, 'message_delta', {
      type: 'message_delta',
      delta: { stop_reason: 'end_turn', stop_sequence: null },
      usage: { output_tokens: 2 },
    });
    sse(res, 'message_stop', { type: 'message_stop' });
    res.end();
  });
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));

// The host, with nothing of this computer's Claude sign-in or settings.
const env = {};
for (const [k, v] of Object.entries(process.env)) {
  if (!/^(CLAUDE|ANTHROPIC|MOTHER_CLAUDE|MCP_)/i.test(k)) env[k] = v;
}
Object.assign(env, {
  ANTHROPIC_BASE_URL: `http://127.0.0.1:${server.address().port}`,
  ANTHROPIC_API_KEY: 'sk-ant-local-check',
  CLAUDE_CONFIG_DIR: cfg,
});
host = spawn(process.execPath, [HOST], { env, stdio: ['pipe', 'pipe', 'inherit'] });
host.stdin.on('error', () => {
  // a host that went away is checked below
});
const replies = new Map();
const turns = new Map();
const frames = [];
readline.createInterface({ input: host.stdout }).on('line', (line) => {
  let f;
  try {
    f = JSON.parse(line);
  } catch {
    return;
  }
  if (f.t === 'reply') {
    replies.get(f.id)?.(f);
    replies.delete(f.id);
  } else if (f.t === 'turn') {
    turns.get(f.turnId)?.(f);
  } else if (f.t === 'spare' || f.t === 'log') {
    frames.push(f);
  }
});
let seq = 0;
const call = (op, params) =>
  new Promise((resolve) => {
    const id = `c${seq++}`;
    replies.set(id, resolve);
    host.stdin.write(`${JSON.stringify({ id, op, ...params })}\n`);
  });
const options = {
  bare: true,
  permissionMode: 'default',
  includePartialMessages: true,
  model: 'claude-opus-5-5',
  systemPrompt: 'You read boards from photos.',
  maxOutputTokens: 1024,
  thinkingConfig: { type: 'adaptive' },
  effort: 'high',
};
async function turn(sessionId) {
  const turnId = randomUUID();
  const done = new Promise((r) => turns.set(turnId, r));
  posts = [];
  const t0 = performance.now();
  await call('session.input', {
    sessionId,
    turnId,
    content: [{ type: 'text', text: 'Read this board.' }],
  });
  const f = await Promise.race([done, wait(30000).then(() => ({ status: 'no answer in 30 s' }))]);
  check(f.status === 'completed', 'a turn completes', f);
  return Math.round(posts[0] - t0);
}
const childrenOf = (pid) => {
  try {
    const out =
      process.platform === 'win32'
        ? execFileSync('powershell.exe', [
            '-NoProfile',
            '-Command',
            `(Get-CimInstance Win32_Process -Filter 'ParentProcessId=${pid}').ProcessId`,
          ])
        : execFileSync('pgrep', ['-P', String(pid)]);
    return out
      .toString()
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean);
  } catch {
    return [];
  }
};
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];

try {
  // Timing: cold and ready starts, alternating.
  const times = { cold: { create: [], first: [] }, ready: { create: [], first: [] } };
  for (let i = 0; i < 5; i++) {
    for (const kind of ['cold', 'ready']) {
      const id = randomUUID();
      if (kind === 'ready') {
        const p = await call('spare.prewarm', { sessionId: id, options, parkDir: park });
        check(p.ok, 'a ready process starts', p.error);
        await wait(1000);
      }
      const t0 = performance.now();
      const c = await call('session.create', {
        sessionId: id,
        options: { ...options, cwd: work, title: kind },
        spare: kind === 'ready',
      });
      const created = Math.round(performance.now() - t0);
      check(c.ok && c.result.warm === (kind === 'ready'), `a ${kind} conversation opens`, c);
      times[kind].create.push(created);
      times[kind].first.push(await turn(id));
      await call('session.close', { sessionId: id });
      await wait(300);
    }
  }
  for (const kind of ['cold', 'ready']) {
    const t = times[kind];
    console.log(
      `${kind}: open ${median(t.create)} ms ${JSON.stringify(t.create)}, ` +
        `message to API request ${median(t.first)} ms ${JSON.stringify(t.first)}`,
    );
  }

  // A folder Claude Code refuses: let go, and the conversation starts as
  // before (here it fails too, as the folder is missing).
  const refused = randomUUID();
  await call('spare.prewarm', { sessionId: refused, options, parkDir: park });
  const r = await call('session.create', {
    sessionId: refused,
    options: { ...options, cwd: path.join(work, 'missing') },
    spare: true,
  });
  check(!r.ok, 'a missing folder fails', r);
  check(
    frames.some((f) => f.t === 'log' && String(f.message).includes('refused it (cwd_not_found')),
    'the refusal is logged',
  );

  // Not asked for: let go, started as before.
  const unasked = randomUUID();
  await call('spare.prewarm', { sessionId: unasked, options, parkDir: park });
  const u = await call('session.create', {
    sessionId: unasked,
    options: { ...options, cwd: work },
  });
  check(u.ok && u.result.warm === false, 'one not asked for is not used', u);
  await turn(unasked);
  await call('session.close', { sessionId: unasked });

  // Closed, twice.
  const closed = randomUUID();
  await call('spare.prewarm', { sessionId: closed, options, parkDir: park });
  check((await call('spare.close', { sessionId: closed })).result?.ok === true, 'close');
  check(
    (await call('spare.close', { sessionId: closed })).result?.alreadyClosed === true,
    'close again',
  );

  // One that dies is reported, and not used.
  const dies = randomUUID();
  await call('spare.prewarm', { sessionId: dies, options, parkDir: park });
  await wait(500);
  for (const pid of childrenOf(host.pid)) {
    try {
      process.kill(Number(pid), 'SIGKILL');
    } catch {
      // already gone
    }
  }
  for (let i = 0; i < 50 && !frames.some((f) => f.t === 'spare' && f.sessionId === dies); i++) {
    await wait(100);
  }
  check(
    frames.some((f) => f.t === 'spare' && f.sessionId === dies && f.state === 'exited'),
    'its death is reported',
  );
  const d = await call('session.create', {
    sessionId: dies,
    options: { ...options, cwd: work },
    spare: true,
  });
  check(d.ok && d.result.warm === false, 'a dead one is not used', d);
  await turn(dies);
  await call('session.close', { sessionId: dies });

  // Closed while it starts.
  const early = randomUUID();
  const starting = call('spare.prewarm', { sessionId: early, options, parkDir: park });
  await wait(20);
  await call('spare.close', { sessionId: early });
  const e = await starting;
  check(!e.ok && e.error?.code === 'interrupted', 'one closed while it starts is let go', e);

  // Nothing left once the host's input closes: not a parked one either.
  const last = randomUUID();
  await call('spare.prewarm', { sessionId: last, options, parkDir: park });
  const running = childrenOf(host.pid).map(Number);
  check(running.length > 0, 'the ready process runs', running);
  host.stdin.end();
  await new Promise((r) => host.once('exit', r));
  const alive = (pid) => {
    try {
      process.kill(pid, 0);
      return true;
    } catch {
      return false;
    }
  };
  let left = running.filter(alive);
  for (let i = 0; i < 50 && left.length; i++) {
    await wait(100);
    left = running.filter(alive);
  }
  check(left.length === 0, 'nothing left running', left);
  console.log('ok');
  finish(0);
} catch (err) {
  if (err.message !== 'stopped') {
    console.log(`FAILED: ${err.stack ?? err}`);
    finish(1);
  }
}
