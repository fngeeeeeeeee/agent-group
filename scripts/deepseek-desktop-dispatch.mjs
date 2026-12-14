import { randomUUID } from 'node:crypto';

const requiredText = (value, name) => {
  if (typeof value !== 'string' || !value.trim()) throw new TypeError(name + ' is required');
  return value;
};

// Call only with the Session Controller provided by the already running desktop host.
// This adapter opens no listener and never falls back to the headless CLI.
export function createDesktopDispatch(controller, target) {
  const workspaceId = target?.workspaceId;
  const cwd = target?.cwd;
  if (Boolean(workspaceId) === Boolean(cwd)) throw new TypeError('Set exactly one registered workspaceId or scratch cwd');
  const location = workspaceId
    ? { workspaceId: requiredText(workspaceId, 'Registered workspaceId') }
    : { cwd: requiredText(cwd, 'Scratch directory') };
  for (const name of ['create', 'rename', 'prompt', 'wait']) {
    if (typeof controller?.[name] !== 'function') throw new TypeError('Session Controller missing ' + name);
  }
  return Object.freeze({
    async prepare(id, label) {
      const taskId = requiredText(id, 'Task ID');
      const title = requiredText(label, 'Session title');
      const created = await controller.create(location);
      const sessionId = requiredText(created?.sessionId, 'Host session ID');
      await controller.rename({ sessionId, title });
      return Object.freeze({ taskId, sessionId, requestId: randomUUID() });
    },
    async submit(binding, text, signal = new AbortController().signal) {
      const sessionId = requiredText(binding?.sessionId, 'Host session ID');
      const requestId = requiredText(binding?.requestId, 'Request ID');
      const promptText = requiredText(text, 'Task prompt');
      signal.throwIfAborted();
      // Persist binding before calling submit; never automatically retry an uncertain submission.
      const receipt = await controller.prompt({
        sessionId, requestId, mode: 'queue', content: [{ type: 'text', text: promptText }],
      }, signal);
      if (receipt?.accepted !== true) throw new Error('Desktop host did not acknowledge submission');
    },
    async observe(binding, { afterSeq, timeoutMs = 30000, signal = new AbortController().signal } = {}) {
      const sessionId = requiredText(binding?.sessionId, 'Host session ID');
      if (afterSeq != null && (!Number.isSafeInteger(afterSeq) || afterSeq < 0)) throw new TypeError('Invalid cursor');
      if (!Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 30000) throw new TypeError('Invalid timeout');
      signal.throwIfAborted();
      const result = await controller.wait({ sessionId, timeoutMs, ...(afterSeq == null ? {} : { afterSeq }) }, signal);
      if (!['idle','input-required','timeout'].includes(result?.reason) || !Number.isSafeInteger(result?.state?.cursor) || !Array.isArray(result?.output?.records)) {
        throw new Error('Unexpected desktop host response');
      }
      // Retain whole output records: the caller must correlate the accepted request and final turn.
      return { reason: result.reason, cursor: result.state.cursor, records: result.output.records };
    }
  });
}


// Apply a model only to the new test session. SessionController.selectModel also saves a
// global default, so use the session agent selector here after validating the route.
export async function selectDesktopDeepSeekAccount(host, binding) {
  const sessionId = requiredText(binding?.sessionId, 'Host session ID');
  const agent = host?.agents?.get(sessionId);
  const selection = {provider:'deepseek-account',model:'deepseek-flash'};
  if (typeof agent?.model?.select !== 'function' || typeof host?.llm?.resolveCallConfig !== 'function') {
    throw new Error('DeepSeek account model selection is unavailable on this Desktop host');
  }
  await host.llm.resolveCallConfig(selection);
  agent.model.select(selection);
  return selection;
}

// session.wait returns newest-first assistant records. Never include thoughts, tools,
// or failed attempts in a reply presented by the smoke harness.
export function desktopAssistantText(records) {
  for (const record of records) {
    const event = record?.type === 'event' ? record.event : record;
    if (event?.type !== 'assistant/message') continue;
    const parts = event.data?.message?.content;
    if (!Array.isArray(parts)) continue;
    const text = parts.filter((part)=>part?.type==='text' && typeof part.text==='string').map((part)=>part.text).join('');
    if (text.trim()) return text.trim();
  }
  return null;
}
