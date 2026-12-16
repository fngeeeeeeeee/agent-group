import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createConnection, createServer } from 'node:net';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { randomUUID } from 'node:crypto';
import { matchTurn, serve } from './deepseek-desktop-bridge.mjs';

function events(turn, rpcId, text, kind = 'completed') {
  return [
    {type:'turn/start',data:{turn}},
    {type:'user/message',data:{source:{kind:'user',rpcId}}},
    {type:'assistant/message',data:{turn,message:{content:[{type:'text',text}]}}},
    {type:'turn/end',data:{turn,reason:{kind}}},
  ];
}

test('only the submitted turn supplies the reply, even after a desktop follow-up', () => {
  const all = [...events(1,'previous','wrong'),...events(2,'ours','right'),...events(3,'other','wrong')];
  assert.deepEqual(matchTurn(all,'ours'), {turn:2,status:'done',text:'right'});
  assert.equal(matchTurn(all,'absent'),null);
  assert.deepEqual(matchTurn(all.slice(0,7),'ours'), {turn:2,status:'running'});
});

test('failed turn and final tool-only message never return a partial answer', () => {
  const log = events(1,'id','partial','failed');
  assert.equal(matchTurn(log,'id').status,'failed');
  const complete = events(1,'id','partial');
  complete.splice(3,0,{type:'assistant/message',data:{turn:1,message:{content:[{type:'tool'}]}}});
  assert.equal(matchTurn(complete,'id').status,'failed');
});

async function fixture(t) {
  let log = [];
  const calls = [];
  const host = {
    agents:{get:()=>({model:{select:()=>{}},session:{snapshotEvents:()=>log}})},
    llm:{resolveCallConfig:async()=>{}},
    sessionController:{
      create:async()=>{calls.push('create');return {sessionId:'sid'};},
      rename:async()=>{}, wait:async()=>{},
      prompt:async({requestId})=>{
        calls.push('prompt');
        log = events(7,requestId,'reply');
        return {accepted:true};
      },
    },
  };
  const server = createServer(socket=>void serve(host,socket,'key'));
  server.listen(0,'127.0.0.1');
  await once(server,'listening');
  const socket = createConnection(server.address().port,'127.0.0.1');
  t.after(()=>{socket.destroy();server.close();});
  const lines = createInterface({input:socket})[Symbol.asyncIterator]();
  const start = (token='key')=>socket.write(JSON.stringify({token,taskId:randomUUID(),cwd:process.cwd(),prompt:'test'})+'\n');
  return {calls,lines,socket,start};
}

test('local connection requires auth before creating a session', async t=>{
  const {start,lines,calls}=await fixture(t);
  start('wrong');
  assert.equal((await lines.next()).done,true);
  assert.deepEqual(calls,[]);
});

test('missing confirmation cannot submit',async t=>{
  const {start,socket,lines,calls}=await fixture(t);
  start();
  await lines.next();
  socket.end();
  assert.equal((await lines.next()).done,true);
  assert.deepEqual(calls,['create']);
});

test('binding is acknowledged before submit and duplicate acknowledgments cannot resubmit',async t=>{
  const {start,socket,lines,calls}=await fixture(t);
  start();
  const binding=JSON.parse((await lines.next()).value);
  assert.deepEqual(calls,['create']);
  socket.write((binding.requestId+'\n').repeat(2));
  assert.equal(JSON.parse((await lines.next()).value).status,'accepted');
  assert.deepEqual(JSON.parse((await lines.next()).value),{status:'done',turn:7,text:'reply'});
  assert.deepEqual(calls,['create','prompt']);
});
