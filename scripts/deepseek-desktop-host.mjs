import { randomUUID } from 'node:crypto';
import { createDesktopDispatch, selectDesktopDeepSeekAccount, desktopAssistantText } from './deepseek-desktop-dispatch.mjs';

export const name = 'agent-group-desktop-smoke';
export const inject = ['commands', 'sessionController', 'agents', 'llm'];

const commandName = 'agent-group-smoke';
const usage = 'Usage: /agent-group-smoke prepare | submit | status';

export function apply(ctx, config = {}) {
  const dispatch = createDesktopDispatch(ctx.sessionController, {
    workspaceId: config.workspaceId,
    cwd: config.cwd,
  });
  let binding;
  let submitted = false;
  let busy = false;
  const success = (text) => ({kind: 'success', text});
  const error = (text) => ({kind: 'error', text});
  const unregister = ctx.commands.register({
    name: commandName,
    description: 'Test a registered Desktop workspace without the headless CLI.',
    input: {hint: 'prepare, submit, or status', attachments: false},
    recordInput: false,
    async handler({rawInput, signal}) {
      const method = rawInput.trim();
      if (!['prepare', 'submit', 'status'].includes(method)) return error(usage);
      if (busy) return error('The previous smoke operation is still running.');
      if (signal.aborted) return error('Canceled before start.');
      busy = true;
      try {
        if (method === 'prepare') {
          if (binding) return error('A smoke session already exists in this host. Use status to check it.');
          const id = randomUUID();
          binding = await dispatch.prepare(id, 'Agent Group desktop smoke ' + id.slice(0, 8));
          return success('Desktop session created: ' + binding.sessionId + '. Check the sidebar, then choose submit explicitly.');
        }
        if (!binding) return error('Prepare a desktop session first.');
        if (method === 'submit') {
          if (submitted) return error('Submission already attempted. Check the existing session; it will not be sent again.');
          await selectDesktopDeepSeekAccount(ctx, binding);
          submitted = true;
          await dispatch.submit(binding, 'Do not use tools or change files. Reply with exactly: AGENT_GROUP_DESKTOP_OK', signal);
          return success('Desktop host accepted the smoke prompt: ' + binding.sessionId + '. Check the same session in the sidebar.');
        }
        const state = await dispatch.observe(binding, {timeoutMs: 1000, signal});
        return success('Session ' + binding.sessionId + ' | ' + state.reason + ' | cursor ' + state.cursor + ' | reply: ' + (desktopAssistantText(state.records) ?? '(none)'));
      } catch {
        return error('Desktop host did not confirm this operation. Check the existing sidebar session before attempting another run.');
      } finally {
        busy = false;
      }
    },
  });
  ctx.on('dispose', unregister);
}
