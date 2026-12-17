import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createConnection, createServer } from 'node:net';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { randomUUID } from 'node:crypto';
import { inspectTurn, matchTurn, serve } from './deepseek-desktop-bridge.mjs';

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

function inspect(log, command, state = {}, cancel = assert.fail) {
  const controller = {state:async()=>state,cancel};
  return inspectTurn(controller, {snapshotEvents:()=>log},
    {sessionId:'sid',requestId:'ours'}, command, new AbortController().signal);
}

test('reports approval and question without making a permission decision', async () => {
  const log = events(1,'ours','partial').slice(0,2);
  for (const status of ['approval','question']) {
    const result = await inspect(log,{action:'poll'}, {pendingInput:[status],running:true});
    assert.deepEqual(result,{turn:1,status});
  }
  assert.equal((await inspect(log,{}, {pendingInput:[]})).status,'running');
});

test('in-turn steering requires takeover and replaces the earlier text', async () => {
  const log = events(3,'ours','partial').slice(0,3);
  log.push(...events(3,'steering','updated').slice(1));
  assert.throws(()=>matchTurn(log,'ours'),/mixed/);
  assert.deepEqual(await inspect(log,{taken:true}), {turn:3,status:'ready',text:'updated'});
  log.splice(-2,1);
  assert.equal((await inspect(log,{taken:true})).status,'failed');
});

test('queued desktop input blocks release and a stale handback cannot skip a turn',async()=>{
  const log = events(1,'ours','first');
  const command = {action:'release',turn:1,taken:true};
  assert.equal((await inspect(log,command,{queue:[{placement:'queued'}]})).status,'running');
  assert.equal((await inspect(log,command,{pendingInput:['approval']})).status,'approval');
  log.push(...events(2,'follow','second'));
  assert.deepEqual(await inspect(log,command),{turn:2,status:'ready',text:'second'});
  assert.deepEqual(await inspect(log,{...command,turn:2}),{turn:2,status:'done',text:'second'});
});

test('stop cannot affect a later turn or finished session',async()=>{
  const log = events(1,'ours','first');
  const stop = {action:'stop',turn:1,taken:true};
  assert.equal((await inspect(log,stop)).status,'unconfirmed');
  log.push(...events(2,'follow','second').slice(0,2));
  assert.equal((await inspect(log,stop,{running:true})).status,'unconfirmed');
  assert.equal((await inspect(log,{...stop,taken:false},{running:true})).status,'unconfirmed');
});

test('stopped desktop turn returns no partial response',async()=>{
  const log=events(1,'ours','partial','cancelled');
  const result=await inspect(log,{taken:true});
  assert.equal(result.status,'failed');
  assert.equal(result.text,undefined);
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
      state:async()=>({running:false,queue:[],pendingInput:[]}), cancel:async()=>({accepted:false}),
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
  function reconnect() {
    const peer=createConnection(server.address().port,'127.0.0.1');
    t.after(()=>peer.destroy());
    return {socket:peer,lines:createInterface({input:peer})[Symbol.asyncIterator]()};
  }
  return {calls,lines,socket,start,reconnect};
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

test('resuming an accepted turn rejects stale identities and cannot replay the prompt', async t=>{
  const {socket,lines,calls,reconnect}=await fixture(t);
  const request={protocol:2,token:'key',taskId:randomUUID(),cwd:process.cwd()};
  const send=(peer,obj)=>peer.write(JSON.stringify(obj)+'\n');
  send(socket,{...request,prompt:'test'});
  const {sessionId,requestId}=JSON.parse((await lines.next()).value);
  socket.write(requestId+'\n');
  assert.equal(JSON.parse((await lines.next()).value).status,'accepted');
  const resume={...request,resume:true,sessionId,requestId};
  const attempt=async override=>{
    const next=reconnect();
    send(next.socket,{...resume,...override});
    return JSON.parse((await next.lines.next()).value);
  };
  assert.equal((await attempt({})).status,'error');
  socket.end();
  await once(socket,'close');
  for (const wrong of [{taskId:randomUUID()},{sessionId:'other'},{requestId:randomUUID()},{cwd:process.cwd()+'/other'}]) {
    assert.equal((await attempt(wrong)).status,'error');
  }
  const next=reconnect();
  send(next.socket,resume);
  assert.equal(JSON.parse((await next.lines.next()).value).status,'resumed');
  send(next.socket,{action:'poll',taken:false});
  assert.equal(JSON.parse((await next.lines.next()).value).text,'reply');
  assert.deepEqual(calls,['create','prompt']);
});
