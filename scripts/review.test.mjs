import { test } from "node:test";
import assert from "node:assert/strict";
import { reviewPrompt } from "../src/review.ts";

const member = (id, reviewed = false) => ({
  id, member: "DeepSeek " + id, state: "succeeded", delivery: { reviewed, conflicts: ["shared"] },
});

test("review lists all pending members without counting a shared file as two files", () => {
  const text = reviewPrompt([member(1), member(2), member(3, true)], "review:1");
  assert.match(text, /DeepSeek 1 · 1 项\nDeepSeek 2 · 1 项/);
  assert.doesNotMatch(text, /DeepSeek 3/);
});

test("stale, unfinished and completed batches cannot request review", () => {
  assert.equal(reviewPrompt([member(1)], "review:2"), null);
  assert.equal(reviewPrompt([member(1), {state:"running"}], "review:1"), null);
  assert.equal(reviewPrompt([member(1, true)], "review:1"), null);
});
