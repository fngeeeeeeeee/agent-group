import { test } from "node:test";
import assert from "node:assert/strict";
import { filterStorage, oldDiagnostics } from "../src/storageReview.ts";

const day = 86400000;
const now = 20000 * day;
const entry = (category, days, warning = false) => ({ category, modified: now - days * day, warning });
test("quick selection only includes old successful diagnostics in the current filter", () => {
  const rows = [entry("log", 30), entry("cache", 31), entry("server", 99),
    entry("copy", 40), entry("worktree", 100), entry("log", 29), entry("cache", 42, true),
    entry("log", 45, true), entry("server", 122, true), entry("log", 20000)];
  assert.deepEqual(oldDiagnostics(rows, now), rows.slice(0, 3));
  assert.deepEqual(oldDiagnostics(filterStorage(rows, "all", 90, now), now), [rows[2]]);
  assert.deepEqual(oldDiagnostics(filterStorage(rows, "log", 0, now), now), [rows[0]]);
});

test("filters use exact age boundaries and preserve the original inventory order", () => {
  const rows = [entry("log", 7), entry("copy", 6), entry("cache", 30), entry("cache", 29)];
  assert.deepEqual(filterStorage(rows, "all", 7, now), [rows[0], rows[2], rows[3]]);
  assert.deepEqual(filterStorage(rows, "cache", 30, now), [rows[2]]);
  assert.deepEqual(filterStorage(rows, "all", 0, now), rows);
});
