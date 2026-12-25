import type { Group } from "./types";
import { reviewPrompt } from "./review.ts";

type RecoveryActions = {
  read: () => Group | undefined;
  setSession: (session: Group["session"]) => void;
  confirm: (message: string) => Promise<boolean>;
  dispatch: (group: Group, taskId: string) => Promise<void>;
  onError: (error: unknown) => void;
};

function sameBatch(current: Group | undefined, previous: Group): current is Group {
  return current?.id === previous.id && current.stateRevision === previous.stateRevision
    && current.parallelTasks === previous.parallelTasks && current.archivedBatch === previous.archivedBatch
    && !current.canRetry;
}

function eligible(group: Group | undefined, key: string): group is Group {
  if (group?.session !== "waiting_decision" || group.canRetry || !group.parallelTasks?.length) return false;
  const tasks = group.parallelTasks;
  if (key.startsWith("review:")) return tasks.every(t => t.reply != null) && reviewPrompt(tasks, key) !== null;
  if (!key) return tasks.every(t => t.state === "succeeded" && t.reply != null
    && (!t.delivery?.conflicts.length || t.delivery.reviewed));
  return tasks.some(t => t.id === key && ["failed", "cancelled", "unconfirmed"].includes(t.state));
}

// Both the run dock and task center can offer the same recovery action.
// Claim it before opening a confirmation dialog, then revalidate its snapshot.
export async function recoverParallel(
  pending: Set<string>, gid: string, key: string, actions: RecoveryActions,
): Promise<void> {
  const initial = actions.read();
  if (pending.has(gid) || !eligible(initial, key)) return;
  pending.add(gid);
  try {
    if (key.startsWith("review:")) {
      const message = reviewPrompt(initial.parallelTasks!, key)!;
      if (!await actions.confirm(message)) return;
    }
    const latest = actions.read();
    if (!eligible(latest, key) || !sameBatch(latest, initial)) return;
    // Do not offer another dispatch while the backend running event is in transit.
    actions.setSession("running");
    try {
      await actions.dispatch(latest, key);
    } catch (error) {
      const current = actions.read();
      // Never overwrite a newer backend result/attempt with the old waiting state.
      if (!sameBatch(current, latest) || current.session !== "running") return;
      actions.setSession("waiting_decision");
      actions.onError(error);
    }
  } catch (error) {
    const current = actions.read();
    if (sameBatch(current, initial) && current.session === "waiting_decision") actions.onError(error);
  } finally {
    pending.delete(gid);
  }
}
