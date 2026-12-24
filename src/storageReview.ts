export const categories = {
  log: "运行日志", server: "服务日志", cache: "差异缓存", copy: "临时副本", worktree: "Git 工作树",
};
export type Category = keyof typeof categories;
export type Entry = {
  key: string; path: string; bytes: number; category: Category;
  member: string; warning: boolean; modified: number;
};

const day = 86400000;

export function filterStorage(entries: Entry[], category: Category | "all", days: number, now: number) {
  return entries.filter(e => (category === "all" || e.category === category) &&
    (days === 0 || e.modified <= now - days * day));
}

export function oldDiagnostics(entries: Entry[], now: number) {
  return entries.filter(e => ["log", "server", "cache"].includes(e.category) &&
    e.warning === false && e.modified > 0 && e.modified <= now - 30 * day);
}
