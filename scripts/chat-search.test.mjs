import assert from "node:assert/strict";
import test from "node:test";
import { searchMessages, senderKey, senderOptions } from "../src/chatSearch.ts";

const messages = [
  {kind: "user", text: "查 [a].*"},
  {kind: "agent", agent: "dsh", instance_id: "1", from: "旧名", text: "你好 [A].*"},
  {kind: "agent", agent: "dsh", instance_id: "2", from: "DeepSeek-2", text: "你好"},
  {kind: "agent", agent: "dsh", instance_id: "1", from: "前端", text: "hello 你好"},
  {kind: "agent", agent: "dsh", from: "前端", text: "未编号"},
  {kind: "system", text: "已完成"},
];

test("literal matches ignore case, return correct offsets and keep latest first", () => {
  const hits = searchMessages(messages, " [a].* ", "");
  assert.deepEqual(hits.map(h => h.message), [messages[1], messages[0]]);
  assert.equal(hits[0].message.text.slice(hits[0].start, hits[0].start + hits[0].length), "[A].*");
  assert.equal(searchMessages(messages, "a.*", "").length, 0);
  assert.equal(searchMessages(messages, "", "system").length, 1);
  assert.equal(searchMessages(messages, "查", "user").length, 1);
});

test("same CLI instances, renames and legacy names are kept distinct", () => {
  const people = senderOptions(messages, [{instance_id: "1", name: "前端"}]);
  assert.deepEqual(people.map(o => o.name), ["你","系统消息","前端","DeepSeek-2（已离群）","前端（旧记录）"]);
  const hits = searchMessages(messages, "你好", senderKey(messages[1]));
  assert.deepEqual(hits.map(h => h.message), [messages[3], messages[1]]);
  assert.equal(searchMessages(messages, "", senderKey(messages[4])).length, 1);
});
