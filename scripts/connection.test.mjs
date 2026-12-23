import { test } from "node:test";
import assert from "node:assert/strict";
import { diagnose, connectionReport } from "../src/connection.ts";

const info = { ok: true, program: "C:/Users/private-name/codex.exe", detail: "fixture", account: "已使用 ChatGPT 登录，模型权限待首次调用确认" };
const failed = message => ({ action: "verify", ok: false, message });

test("an available launcher and a logged-in user are not a model verification", () => {
  assert.equal(diagnose("codex", info, false).state, "ready");
  const inspect = { action: "inspect", ok: true, message: "CLI 版本检测通过 · 已使用 ChatGPT 登录 · 未登录模型" };
  assert.equal(diagnose("codex", info, false, null, inspect).state, "ready");
  const success = { action: "verify", ok: true, message: "账号调用成功" };
  assert.equal(diagnose("codex", info, false, null, success).state, "verified");
  assert.equal(diagnose("dsh", { ...info, account: "请先登录 Harness" }, false).state, "ready");
});

test("Harness distinguishes stored login, signed out, unsupported status and verification", () => {
  const stored = "已识别 Harness 本地登录，模型权限待验证";
  const dsh = { ...info, account: stored };
  assert.equal(diagnose("dsh", dsh, false).state, "stored");
  assert.equal(diagnose("dsh", dsh, true).state, "pending");
  assert.equal(diagnose("dsh", dsh, true, "当前 dsh 环境未登录").state, "login");
  assert.equal(diagnose("dsh", dsh, true, null, {action:"inspect",ok:true,message:"CLI 版本检测通过 · "+stored}).state,"stored");
  assert.equal(diagnose("dsh", dsh, false, null, failed("网络或服务")).state, "failed");
  assert.doesNotMatch(diagnose("dsh", {...info, account:null}, false).hint, /请先登录|重新登录/);
});

test("missing, stale, timeout and unavailable detection are distinguished", () => {
  const bad = { ...info, ok: false };
  assert.equal(diagnose("codex", undefined, false).state, "pending");
  assert.equal(diagnose("codex", bad, false).state, "path");
  assert.equal(diagnose("dsh", { ...bad, program: null }, false).state, "missing");
  assert.equal(diagnose("dsh", { ...bad, program: null, detail: "自动检测超时" }, false).state, "scan");
  assert.equal(diagnose("codex", { ...bad, scanFailed: true }, false).state, "scan");
});

test("manual paths never inherit automatic login state", () => {
  const loggedOut = { ...info, account: "未登录。请运行 codex login" };
  assert.equal(diagnose("codex", loggedOut, false).state, "login");
  assert.equal(diagnose("codex", loggedOut, true).state, "pending");
  assert.equal(diagnose("codex", loggedOut, true, info.account).state, "ready");
  assert.equal(diagnose("codex", info, true, null, failed("所选 CLI 路径不可用")).state, "path");
});

test("provider errors have specific recovery guidance", () => {
  for (const reason of ["模型权限", "额度或限流", "网络或服务", "访问权限", "调用超时", "磁盘空间"]) {
    const result = diagnose("dsh", info, false, null, failed(reason + " · 详细信息"));
    assert.equal(result.state, "failed");
    assert.equal(result.reason, reason);
    assert.ok(result.hint.length > 5);
  }
  assert.equal(diagnose("dsh", info, false, null, failed("账号登录 · 重新登录")).state, "expired");
});

test("reports never interpolate path, model, account, provider output or log contents", () => {
  const sensitive = "private-name user@example.org sk-secret 私有模型 日志：C:/private.log";
  const data = { ...info, account: sensitive, version: sensitive, detail: sensitive };
  for (const check of [undefined, failed(sensitive), failed("网络或服务 " + sensitive),
    { action: "verify", ok: true, message: sensitive }, { action: "inspect", ok: true, message: sensitive }]) {
    const report = connectionReport("codex", diagnose("codex", data, false, null, check), false, check);
    assert.doesNotMatch(report, /private|@|sk-secret|私有模型|日志|C:/);
    assert.match(report, /Codex/);
  }
});
