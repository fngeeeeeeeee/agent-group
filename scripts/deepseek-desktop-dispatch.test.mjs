import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createDesktopDispatch } from './deepseek-desktop-dispatch.mjs';
test('uses the same desktop session for create, submit and observe', async () => {
  const calls = [];
  const api = {
    create: async (r) => { calls.push(r); return {sessionId:'session-test'}; },
    rename: async (r) => { calls.push(r); return {title:r.title,seq:1}; },
    prompt: async (r) => { calls.push(r); return {accepted:true}; },
    wait: async (r) => { calls.push(r); return {reason:'input-required',state:{cursor:12},output:{records:[]}}; },
  };
  const adapter = createDesktopDispatch(api,{workspaceId:'registered'});
  const binding = await adapter.prepare('task-1','Smoke test');
  await adapter.submit(binding,'Hello');
  assert.deepEqual(await adapter.observe(binding,{afterSeq:3}),{reason:'input-required',cursor:12,records:[]});
  assert.equal(calls[0].workspaceId,'registered');
  assert.ok(calls.slice(1).every((r)=>r.sessionId===binding.sessionId));
  assert.equal(calls[2].requestId,binding.requestId);
  assert.equal(calls[3].afterSeq,3);
});
test('does not retry an unacknowledged submission', async () => {
  let attempts=0;
  const adapter=createDesktopDispatch({
    create:async()=>({sessionId:'same'}),rename:async()=>{},wait:async()=>{},
    prompt:async()=>{attempts++;throw new Error('connection lost');},
  },{workspaceId:'registered'});
  const binding=await adapter.prepare('task-2','Ambiguous');
  await assert.rejects(adapter.submit(binding,'Hello'),/connection lost/);
  assert.equal(attempts,1);
});
