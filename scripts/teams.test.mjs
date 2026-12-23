import assert from "node:assert/strict";
import test from "node:test";
import { developmentTeam, instantiateTeam, snapshotTeam } from "../src/teams.ts";

test("templates preserve the exact leader and roles without carrying runtime settings", () => {
  const original = instantiateTeam(developmentTeam, { dsh: "private/path" });
  original[0].is_leader = false;
  original[2].is_leader = true;
  original[2].name = "服务端";
  original[2].model = "local-only";
  const team = snapshotTeam(" 接口组 ", original);
  assert.equal(team.name, "接口组");
  const copy = instantiateTeam(JSON.parse(JSON.stringify(team)));
  const ids = [...original, ...copy].map(m => m.instance_id);
  assert.equal(new Set(ids).size, 8);
  assert.deepEqual(copy.filter(m => m.is_leader).map(m => m.name), ["服务端"]);
  assert.equal(copy[2].cli_path, null);
  assert.equal(copy[2].model, undefined);
  assert.equal(copy[2].instructions, original[2].instructions);
  assert.doesNotMatch(JSON.stringify(team), /instance_id|cli_path|local-only/);
  copy[2].duty = "新职责";
  assert.equal(team.members[2].duty, "后端工程师");
  assert.equal(original[2].duty, "后端工程师");
});
