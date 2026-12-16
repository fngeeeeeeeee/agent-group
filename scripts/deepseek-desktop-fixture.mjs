// Local integration fixture for native::dsh. No desktop profile or account.
import { createServer } from 'node:net';
import { randomUUID } from 'node:crypto';
import { serve } from './deepseek-desktop-bridge.mjs';

const mode = process.argv[2];
const greeting = randomUUID(), token = randomUUID();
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
      events = turn(1,rpcId,'first');
      const running = mode === 'stop' || (mode === 'takeover' && count === 1);
      if (running) events = events.slice(0,2);
      if (mode === 'takeover' && count >= 4) events.push(...turn(2,'follow-up','updated'));
      return {running,pendingInput:running ? ['approval'] : [],queue:[]};
    },
    cancel:({sessionId})=>({accepted:sessionId === 'test-session' && mode === 'stop'}),
  },
};

const server = createServer(socket=>{
  server.close();
  socket.write(greeting+'\n');
  void serve(host,socket,token);
});
server.listen(0,'127.0.0.1',()=>{
  console.log(JSON.stringify({protocol:2,port:server.address().port,greeting,token}));
});
