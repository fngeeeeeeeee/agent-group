import { test } from 'node:test';
import assert from 'node:assert/strict';
import { apply, inject } from './deepseek-desktop-host.mjs';

function fixture({failPrompt = false} = {}) {
  let definition;
  let disposer;
  const calls = [];
  const controller = {
    async create(r) {calls.push(['create', r]); return {sessionId:'desktop-1'};},
    async rename(r) {calls.push(['rename', r]);},
    async prompt(r) {calls.push(['prompt', r]); if(failPrompt) throw Error('uncertain'); return {accepted:true};},
    async wait(r) {calls.push(['wait', r]); return {reason:'idle', state:{cursor:9},output:{records:[{}]}};},
  };
  apply({sessionController:controller, agents:{get:()=>({model:{select:()=>{}}})}, llm:{resolveCallConfig:async()=>{}}, commands:{register(d){definition=d;return ()=>calls.push(['dispose']);}},
    on(event, callback){assert.equal(event,'dispose');disposer=callback;}},{workspaceId:'test-workspace'});
  return {calls,disposer,run:(rawInput)=>definition.handler({rawInput,signal:new AbortController().signal})};
}

test('registers a host command without submitting at load or prepare', async () => {
  assert.deepEqual(inject, ['commands', 'sessionController', 'agents', 'llm']);
  const f=fixture();
  assert.equal(f.calls.length,0);
  assert.equal((await f.run('submit')).kind,'error');
  assert.equal((await f.run('prepare')).kind,'success');
  assert.deepEqual(f.calls.map(c=>c[0]),['create','rename']);
  assert.equal((await f.run('submit')).kind,'success');
  assert.equal((await f.run('status')).kind,'success');
  assert.equal(f.calls.find(c=>c[0]==='wait')[1].sessionId,'desktop-1');
  f.disposer();
  assert.equal(f.calls.at(-1)[0],'dispose');
});

test('an uncertain submission cannot be repeated in the same host', async () => {
  const f=fixture({failPrompt:true});
  await f.run('prepare');
  assert.equal((await f.run('submit')).kind,'error');
  assert.equal((await f.run('submit')).kind,'error');
  assert.equal(f.calls.filter(c=>c[0]==='prompt').length,1);
});
