import type { ParallelTask } from "./types";

// A path can appear in several deliveries. Count member changes, not distinct files.
export function reviewPrompt(tasks: ParallelTask[], key: string): string | null {
  if (tasks.some(t => t.state !== "succeeded")) return null;
  const pending = tasks.filter(t => t.delivery?.conflicts.length && !t.delivery.reviewed);
  if (!pending.length || key !== "review:" + pending[0].id) return null;
  const lines = pending.map(t => t.member + " · " + t.delivery!.conflicts.length + " 项");
  return "已核对以下成员的冲突改动吗？\n\n" + lines.join("\n") +
    "\n\n汇总将使用主目录当前内容，未采用的成员版本会留在独立目录。结束后不能再从本批次选择版本。";
}
