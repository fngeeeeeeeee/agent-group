// Loaded only in the short-lived dsh probe. No task, profile request or token access.
export const name = "agent-group-account-status";
export const inject = ["deepseekAccount"];
export async function apply(ctx) {
  let status = "unknown";
  try {
    const state = await ctx.deepseekAccount.getState();
    if (state.status === "credential-stored" || state.status === "signed-out") status = state.status;
  } catch {}
  process.stdout.write("AG_DSH_STATUS=" + status + "\n", () => process.exit(0));
}
