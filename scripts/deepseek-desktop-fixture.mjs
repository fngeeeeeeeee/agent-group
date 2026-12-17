// Local integration fixture for native::dsh. No desktop profile or account.
import { createServer } from 'node:net';
import { randomUUID } from 'node:crypto';
import { serve } from './deepseek-desktop-bridge.mjs';

const mode = process.argv[2];
const greeting = randomUUID(), token = randomUUID();
let current;
let rpcId, events = [], count = 0;
function turn(n, id, text) {
  return [
    {type:'turn/start',data:{turn:n}},
    {type:'user/message',data:{source:{kind:'user',rpcId:id}}},
    {type:'assistant/message',data:{turn:n,message:{content:[{type:'text',text}]}}},
    {type:'turn/end',data:{turn:n,reason:{kind:'completed'}}},
  ];
}
const host = {
  agents:{get:()=>({model:{select(){}},session:{snapshotEvents:()=>events}})},
  llm:{resolveCallConfig:async()=>{}},
  sessionController:{
    create:async()=>({sessionId:'test-session'}), rename:async()=>{}, wait:async()=>{},
    prompt:async({requestId})=>{
      if (rpcId) throw Error('duplicate');
      rpcId = requestId;
      return {accepted:true};
    },
    state:async()=>{
      count++;
      if (mode === 'disconnect' && count === 1) current.destroy();
      events = turn(1,rpcId,'first');
      const running = mode === 'stop' || (mode === 'takeover' && count === 1);
      if (running) events = events.slice(0,2);
      if (mode === 'takeover' && count >= 4) events.push(...turn(2,'follow-up','updated'));
      return {running,pendingInput:running ? ['approval'] : [],queue:[]};
    },
    cancel:({sessionId})=>({accepted:sessionId === 'test-session' && mode === 'stop'}),
  },
};

if (mode === 'multi') {
  const rows = new Map();
  const api = host.sessionController;
  api.create = async ({cwd}) => {
    const sessionId = randomUUID();
    rows.set(sessionId,{cwd,events:[],ticks:0});
    return {sessionId};
  };
  host.agents.get = id=>({model:{select(){}},session:{snapshotEvents:()=>rows.get(id).events}});
  api.prompt = async ({sessionId, requestId, content}) => {
    const row = rows.get(sessionId);
    if (row.requestId) throw Error('duplicate');
    row.requestId = requestId;
    row.text = content[0].text.match(/unique-[123]/)[0];
    return {accepted:true};
  };
  api.state = async ({sessionId}) => {
    const row=rows.get(sessionId);
    const running = rows.size<3 || ++row.ticks<4;
    row.events = turn(1,row.requestId,row.text).slice(0,running?2:4);
    return {running,pendingInput:running?['approval']:[],queue:[]};
  };
}

const server = createServer(socket=>{
  current = socket;
  if (mode !== "multi" && (mode !== "disconnect" || count > 0)) server.close();
  socket.write(greeting+'\n');
  void serve(host,socket,token);
});
server.listen(0,'127.0.0.1',()=>{
  console.log(JSON.stringify({protocol:2,port:server.address().port,greeting,token}));
});
