import { randomUUID } from 'node:crypto';
import { createServer } from 'node:net';
import { mkdirSync, writeFileSync, readFileSync, renameSync, unlinkSync } from 'node:fs';
import { dirname, join, isAbsolute } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { createInterface } from 'node:readline';
import { createDesktopDispatch, selectDesktopDeepSeekAccount, desktopAssistantText } from './deepseek-desktop-dispatch.mjs';

export const name = 'agent-group-desktop';
export const inject = ['sessionController', 'agents', 'llm'];

// Scan in journal order. A queued request need not be the first turn.
// Only explicit takeover extends the binding to subsequent desktop turns.
export function matchTurn(events, requestId, takeover = false) {
  let turn, matched = false, last, bound = false, result = null;
  for (const {type, data} of events) {
    if (type === 'turn/start') {
      turn = data.turn;
      matched = takeover && bound;
      if (matched) result = null;
      last = undefined;
    } else if (type === 'user/message' && data.source?.kind === 'user') {
      if (data.source.rpcId === requestId && Number.isSafeInteger(turn)) {
        matched = true;
        bound = true;
      } else if (matched && !takeover) {
        throw Error('mixed inputs');
      }
      if (matched) last = undefined;
    } else if (matched && data.turn === turn) {
      if (type === 'assistant/message') last = desktopAssistantText([{type, data}]);
      if (type === 'turn/end') {
        result = {turn, status: data.reason?.kind === 'completed' && last ? 'done' : 'failed',
          text: data.reason?.kind === 'completed' ? last : undefined};
        if (!takeover || result.status === 'failed') return result;
      }
    }
  }
  return result ?? (matched ? {turn, status: 'running'} : null);
}

// The only command that affects execution is stop. Approval decisions and
// additional instructions stay in the official client, under its own policy.
export async function inspectTurn(controller, session, binding, command, signal) {
  const target = {sessionId: binding.sessionId};
  const state = await controller.state(target, signal);
  signal.throwIfAborted();
  const events = Array.from(session.snapshotEvents());
  const result = matchTurn(events, binding.requestId, command.taken);
  const pending = state.pendingInput ?? [];
  if (command.action === 'stop') {
    // cancel is session-scoped. Never interrupt a later, unobserved turn.
    if (result?.status !== 'running' || (!state.running && !pending.length) ||
        (command.turn == null && matchTurn(events, binding.requestId)?.turn !== result.turn) ||
        (command.turn != null && command.turn !== result.turn) ||
        matchTurn(events, binding.requestId, true)?.turn !== result.turn) {
      return {status:'unconfirmed'};
    }
    const receipt = await controller.cancel(target);
    return {status:receipt?.accepted ? 'cancel_requested' : 'unconfirmed', turn:result.turn};
  }
  if (!result) return {status:'pending'};
  if (result.status === 'failed') return result;
  if (result.status === 'done' && (!command.taken || (!state.running && !state.queue?.length && !pending.length))) {
    if (command.action === 'release' && command.taken && command.turn === result.turn) return result;
    return {...result, status:'ready'};
  }
  const status = pending.includes('approval') ? 'approval' : pending.length ? 'question' : 'running';
  return {status, turn:result.turn};
}

export async function serve(host, socket, token) {
  const abort = new AbortController();
  const {signal} = abort;
  const lines = createInterface({input: socket, crlfDelay: Infinity});
  const iterator = lines[Symbol.asyncIterator]();
  let bytes = 0;
  socket.on('data', chunk => { if ((bytes += chunk.length) > 4 * 1024 * 1024) socket.destroy(); });
  socket.once('close', () => { abort.abort(); lines.close(); });
  socket.on('error', () => socket.destroy());
  socket.setTimeout(15000, () => socket.destroy());
  const send = data => socket.write(JSON.stringify(data) + '\n');
  let phase = 'auth';
  try {
    const request = JSON.parse((await iterator.next()).value);
    if (request.token !== token || !isAbsolute(request.cwd) ||
        !/^[a-f0-9-]{36}$/.test(request.taskId) || !request.prompt?.trim()) return;
    phase = 'prepare';
    const dispatch = createDesktopDispatch(host.sessionController, {cwd:request.cwd});
    const binding = await dispatch.prepare(request.taskId, 'Agent Group · ' + request.taskId.slice(0,8));
    phase = 'account';
    await selectDesktopDeepSeekAccount(host, binding);
    const session = host.agents.get(binding.sessionId)?.session;
    if (typeof session?.snapshotEvents !== 'function') throw Error('events unavailable');
    if (request.protocol === 2 && (typeof host.sessionController.state !== 'function' ||
        typeof host.sessionController.cancel !== 'function')) throw Error('control unavailable');
    send({status:'prepared', protocol:2, ...binding});
    // Rust must have flushed the binding to disk before confirming.
    if ((await iterator.next()).value !== binding.requestId) return;
    socket.setTimeout(0);
    phase = 'submit';
    await dispatch.submit(binding, request.prompt, signal);
    send({status:'accepted'});
    phase = 'observe';
    if (request.protocol === 2) {
      let taken = false;
      let ready;
      while (!signal.aborted) {
        const line = await iterator.next();
        if (line.done) return;
        const command = JSON.parse(line.value);
        if (!['poll','release','stop'].includes(command.action)) throw Error('invalid control');
        taken ||= command.taken === true;
        const event = await inspectTurn(host.sessionController, session, binding, {...command,taken}, signal);
        if (event.status === 'ready' && ready === event.turn) send({status:'held',turn:ready});
        else send(event);
        ready = event.status === 'ready' ? event.turn : undefined;
        if (['failed','done','cancel_requested','unconfirmed'].includes(event.status)) return;
      }
      return;
    }
    let seen;
    while (!signal.aborted) {
      const result = matchTurn(session.snapshotEvents(), binding.requestId);
      if (result && (result.status !== 'running' || seen !== result.turn)) {
        send(result);
        seen = result.turn;
        if (result.status !== 'running') return;
      }
      await sleep(350, undefined, {signal});
    }
  } catch {
    if (!socket.destroyed && phase !== 'auth') send({status:'error', phase});
  } finally {
    lines.close();
    socket.end();
  }
}

// Only the local user receives the random client credential. The separate
// greeting prevents a stale port from receiving a prompt after a host crash.
export function apply(ctx) {
  const path = join(process.env.LOCALAPPDATA, 'agent-group', 'harness.json');
  const greeting = randomUUID(), token = randomUUID();
  const server = createServer(socket => {
    socket.write(greeting + '\n');
    void serve(ctx, socket, token);
  });
  server.maxConnections = 16;
  server.on('error', () => console.error('Agent Group desktop bridge unavailable'));
  ctx.on('dispose', () => {
    server.close();
    for (const s of sockets) s.destroy();
    try { if (JSON.parse(readFileSync(path,'utf8')).token === token) unlinkSync(path); } catch {}
  });
  const sockets = new Set();
  server.on('connection', socket => {
    sockets.add(socket);
    socket.once('close', () => sockets.delete(socket));
  });
  server.listen(0, '127.0.0.1', () => {
    try {
      mkdirSync(dirname(path), {recursive:true});
      const temp = path + '.' + randomUUID();
      writeFileSync(temp, JSON.stringify({port:server.address().port, greeting, token, protocol:2}), {flag:'wx', mode:0o600});
      renameSync(temp, path);
    } catch { server.close(); console.error('Agent Group discovery file unavailable'); }
  });
}
