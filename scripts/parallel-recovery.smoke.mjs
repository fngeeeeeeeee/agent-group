// Optional Windows smoke test. Build first, then provide playwright-core locally or via NODE_PATH.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { preview } from "vite";

const { chromium } = createRequire(import.meta.url)("playwright-core");
const host = "127.0.0.1";
const server = await preview({ preview: {host, port: 4388, open: false} });
let browser;
try {
  browser = await chromium.launch({channel: "msedge", headless: true});
  const page = await browser.newPage({viewport: {width: 940, height: 640}, reducedMotion: "reduce"});
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.addInitScript(() => {
    const mode = location.search.slice(1);
    const members = ["Codex", "A", "B"].map((name, i) => ({
      name, instance_id: name, cli: i ? "dsh" : "codex", is_leader: !i,
    }));
    const tasks = ["A","B"].map(id => ({
      id, member: id, task: "edit", attempt: 1, state: "succeeded", reply: "saved",
    }));
    if (mode === "review") {
      tasks[0].delivery = {directory: "copy", conflicts:["shared"], changes:[], applied:[], reviewed:false};
    } else if (mode === "retry") {
      Object.assign(tasks[0], {state:"failed", reply:null});
    }
    window.requests = [];
    window.dialogs = 0;
    const callbacks = new Map();
    let seq = 0;
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(){}};
    window.__TAURI_INTERNALS__ = {
      metadata:{currentWindow:{label:"main"}, currentWebview:{label:"main"}},
      transformCallback(cb) { callbacks.set(++seq, cb); return seq; },
      unregisterCallback(id) { callbacks.delete(id); },
      async invoke(cmd, p) {
        switch (cmd) {
          case "plugin:event|listen":
            if (p.event === "agent-group:event") {
              window.state = state => callbacks.get(p.handler)({payload:{
                group_id:"g", kind:"state", state, can_retry:false,
              }});
            }
            return p.handler;
          case "load_config": return {active_group_id:"g",groups:[{id:"g",name:"Smoke",workspace:"mock",members}]};
          case "load_group_history": return {
            state:"waiting_decision", archived_batch:mode !== "review", can_retry:false,
            parallel_tasks:tasks, messages:[], usage:{rounds:1,calls:3,elapsed_secs:2},
          };
          case "detect_clis": return [];
          case "read_board": return {goal:"test",doing:[],todo:[],done:[],blocked:[]};
          case "task_center": return [];
          case "plugin:dialog|message":
            window.dialogs++;
            return new Promise(resolve => {window.accept = () => resolve("按现状汇总");});
          case "start_chat":
          case "retry_chat":
          case "resume_batch":
          case "retry_parallel_task":
            window.requests.push([cmd, p.taskId]);
            if (mode === "retry") return new Promise((_, reject) => {window.fail = () => reject("mock failure");});
        }
      },
    };
  });
  const button = (name, scope = page) => scope.getByRole("button", {name, exact:true});
  const open = async mode => {
    await page.goto(`http://${host}:${server.httpServer.address().port}/?${mode}`);
    await page.waitForFunction(() => !!window.state);
    await button("任务中心").waitFor();
    assert.deepEqual(await page.evaluate(() => window.requests), []);
  };
  const requests = () => page.evaluate(() => window.requests);
  const paint = () => page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));

  await open("review");
  await button("采用主目录现状并汇总").click();
  await button("任务中心").click();
  await button("按主目录现状汇总").click();
  assert.equal(await page.evaluate(() => window.dialogs), 1);
  await page.evaluate(() => window.state("waiting_decision"));
  await paint();
  await page.evaluate(() => window.accept());
  await paint();
  assert.deepEqual(await requests(), []);
  await button("按主目录现状汇总").click();
  await page.evaluate(() => window.accept());
  await paint();
  assert.deepEqual(await requests(), [["retry_parallel_task","review:A"]]);

  await open("retry");
  const retry = button("重试 A");
  await retry.click();
  await page.evaluate(() => window.fail());
  await retry.waitFor();
  await retry.click();
  await page.evaluate(() => window.state("running"));
  await paint();
  await page.evaluate(() => window.fail());
  await paint();
  assert.equal(await retry.count(), 0);
  assert.deepEqual(await requests(), [["resume_batch","A"], ["resume_batch","A"]]);

  await open("summary");
  await button("任务中心").click();
  await button("继续 Leader 汇总", page.getByRole("dialog")).evaluate(el => {el.click(); el.click();});
  await paint();
  assert.deepEqual(await requests(), [["resume_batch",""]]);
  assert.deepEqual(errors, []);
  console.log("PASS: shared confirmation, stale state, retry rollback, empty-key summary");
} finally {
  await browser?.close();
  await server.close();
}
