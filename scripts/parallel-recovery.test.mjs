import { test } from "node:test";
import assert from "node:assert/strict";
import { recoverParallel } from "../src/parallelRecovery.ts";

function defer() {
  let resolve;
  const promise = new Promise(r => { resolve = r; });
  return {promise, resolve};
}
function fixture(gid="g", tasks=[{ id:"a", member:"A", state:"unconfirmed", attempt:1 }]) {
  let group={id:gid, session:"waiting_decision", archivedBatch:true, parallelTasks:tasks};
  const requests=[], errors=[];
  const actions={
    read:()=>group,
    setSession:session=>{group={...group,session};},
    confirm:async()=>true,
    dispatch:async(g,key)=>{requests.push([g.id,g.archivedBatch,key]);},
    onError:e=>errors.push(e)
  };
  return {actions,requests,errors,update:patch=>{group={...group,...patch};}};
}
test("double click submits only once, including before the backend state event", async()=>{
  const f=fixture(), pending=new Set(), gate=defer();
  const send=f.actions.dispatch;
  f.actions.dispatch=async(...args)=>{await send(...args);await gate.promise;};
  const first=recoverParallel(pending,"g","a",f.actions);
  await recoverParallel(pending,"g","a",f.actions);
  gate.resolve();
  await first;
  await recoverParallel(pending,"g","a",f.actions);
  assert.deepEqual(f.requests,[["g",true,"a"]]);
  assert.equal(f.actions.read().session,"running");
});
test("conflict review is claimed before confirmation and stale dialog cannot submit",async()=>{
  const tasks=[{id:"a",member:"A",state:"succeeded",reply:"ok",delivery:{conflicts:["file"],reviewed:false}}];
  const f=fixture("g",tasks), pending=new Set(), dialog=defer();
  let shown=0;
  f.actions.confirm=async()=>{shown++;return dialog.promise;};
  const first=recoverParallel(pending,"g","review:a",f.actions);
  await recoverParallel(pending,"g","review:a",f.actions);
  f.update({parallelTasks:[...tasks]});
  dialog.resolve(true);
  await first;
  assert.equal(shown,1);
  assert.deepEqual(f.requests,[]);
  assert.equal(f.actions.read().session,"waiting_decision");
});
test("rejected request restores waiting only for the same attempt and permits retry",async()=>{
  const f=fixture(), pending=new Set();
  f.actions.dispatch=async()=>{throw Error("rejected");};
  await recoverParallel(pending,"g","a",f.actions);
  assert.equal(f.errors.length,1);
  assert.equal(f.actions.read().session,"waiting_decision");
  const next=[{id:"a",member:"A",state:"running",attempt:2}];
  f.actions.dispatch=async()=>{f.update({parallelTasks:next});throw Error("late rejection");};
  await recoverParallel(pending,"g","a",f.actions);
  assert.equal(f.actions.read().session,"running");
  assert.equal(f.actions.read().parallelTasks,next);
});
test("different groups remain independent and invalid summary cannot dispatch",async()=>{
  const a=fixture("a"), b=fixture("b"), pending=new Set(), gate=defer();
  const send=a.actions.dispatch;
  a.actions.dispatch=async(...args)=>{await send(...args);await gate.promise;};
  const first=recoverParallel(pending,"a","a",a.actions);
  await recoverParallel(pending,"b","",b.actions);
  assert.deepEqual(b.requests,[]);
  await recoverParallel(pending,"b","a",b.actions);
  assert.deepEqual(b.requests,[["b",true,"a"]]);
  gate.resolve();
  await first;
});
test("cancelled dialog releases claim without dispatching",async()=>{
  const f=fixture("g",[{id:"a",member:"A",state:"succeeded",reply:"ok",delivery:{conflicts:["file"],reviewed:false}}]);
  const pending=new Set();
  f.actions.confirm=async()=>false;
  await recoverParallel(pending,"g","review:a",f.actions);
  assert.equal(pending.size,0);
  assert.deepEqual(f.requests,[]);
  assert.equal(f.actions.read().session,"waiting_decision");
  f.actions.confirm=async()=>true;
  await recoverParallel(pending,"g","review:a",f.actions);
  assert.deepEqual(f.requests,[["g",true,"review:a"]]);
});

test("a backend running event owns the session even before the next task update", async () => {
  for (const session of ["running", "waiting_decision", "stopped", "done", "paused"]) {
    const f = fixture(), pending = new Set();
    f.actions.dispatch = async () => {
      f.update({session, stateRevision:1});
      throw Error("late rejection");
    };
    await recoverParallel(pending, "g", "a", f.actions);
    assert.equal(f.actions.read().session, session);
    assert.deepEqual(f.errors, []);
    assert.equal(pending.size, 0);
  }
});

test("empty key resumes a completed batch once and leaves serial retry alone", async () => {
  for (const archivedBatch of [true, false]) {
    const f = fixture("g", [{id:"a", state:"succeeded", reply:"answer"}]);
    const pending = new Set();
    f.update({archivedBatch, canRetry:true});
    await recoverParallel(pending, "g", "", f.actions);
    assert.deepEqual(f.requests, []);
    f.update({canRetry:false});
    await recoverParallel(pending, "g", "", f.actions);
    await recoverParallel(pending, "g", "", f.actions);
    assert.deepEqual(f.requests, [["g", archivedBatch, ""]]);
  }
});

test("a new decision invalidates the previous dialog even with identical task data", async () => {
  const tasks = [{id:"a",member:"A",state:"succeeded",reply:"ok",delivery:{conflicts:["file"],reviewed:false}}];
  const f = fixture("g",tasks), pending = new Set();
  f.actions.confirm = async () => { f.update({stateRevision:2}); return true; };
  await recoverParallel(pending,"g","review:a",f.actions);
  assert.deepEqual(f.requests, []);
  f.actions.confirm = async () => { throw Error("dialog unavailable"); };
  await recoverParallel(pending,"g","review:a",f.actions);
  assert.equal(f.errors.length,1);
  assert.equal(pending.size,0);
  assert.equal(f.actions.read().session,"waiting_decision");
});

test("a failed dispatch after an unrelated draft edit can be retried", async () => {
  const f = fixture(), pending = new Set();
  const send = f.actions.dispatch;
  f.actions.dispatch = async () => { f.update({draft:"keep"}); throw Error("rejected"); };
  await recoverParallel(pending,"g","a",f.actions);
  assert.equal(f.actions.read().draft, "keep");
  assert.equal(f.actions.read().session,"waiting_decision");
  f.actions.dispatch = send;
  await recoverParallel(pending,"g","a",f.actions);
  assert.equal(f.requests.length,1);
});
