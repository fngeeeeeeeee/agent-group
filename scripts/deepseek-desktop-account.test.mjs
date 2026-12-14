import {test} from 'node:test';
import assert from 'node:assert/strict';
import { selectDesktopDeepSeekAccount, desktopAssistantText } from './deepseek-desktop-dispatch.mjs';
test('uses DeepSeek account for only the selected session, without persisting defaults', async () => {
  const calls=[];
  const host={agents:{get:(id)=>{calls.push(id);return {model:{select:(s)=>calls.push(s)}}}},llm:{resolveCallConfig:async(s)=>calls.push(s)}};
  const selected=await selectDesktopDeepSeekAccount(host,{sessionId:'fixture-session'});
  assert.deepEqual(selected,{provider:'deepseek-account',model:'deepseek-flash'});
  assert.deepEqual(calls,['fixture-session',selected,selected]);
});
test('model not available does not fall back to the default', async () => {
  const host={agents:{get:()=>({model:{select:()=>assert.fail('must not select an unavailable route')}})},llm:{resolveCallConfig:async()=>{throw new Error('unavailable')}}};
  await assert.rejects(selectDesktopDeepSeekAccount(host,{sessionId:'fixture-session'}), /unavailable/);
});
test('returns durable assistant text and ignores failed attempts and non-text blocks', () => {
  const r=[{type:'event',event:{type:'assistant/attempt',data:{message:{content:[{type:'text',text:'wrong'}]}}}},
    {type:'event',event:{type:'assistant/message',data:{message:{content:[{type:'thinking',text:'not a reply'},{type:'text',text:' OK '}]}}}}];
  assert.equal(desktopAssistantText(r),'OK');
  assert.equal(desktopAssistantText(r.slice(0,1)),null);
});
