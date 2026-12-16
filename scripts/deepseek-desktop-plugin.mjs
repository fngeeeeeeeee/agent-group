// Explicit opt-in only. Install a snapshot so subsequent git pulls cannot
// silently change the code loaded by the user's signed-in desktop host.
import { readFileSync, writeFileSync, mkdirSync, copyFileSync, renameSync } from 'node:fs';
import { join } from 'node:path';
import { homedir } from 'node:os';
import { randomUUID } from 'node:crypto';

const action = process.argv[2];
if (!['enable','disable'].includes(action)) throw Error('Expected enable or disable');
const profile = join(homedir(), '.dsh','profiles','desktop','cordis.patch.yml');
const original = readFileSync(profile, 'utf8');
const start = '\n# BEGIN agent-group-desktop\n';
const end = '# END agent-group-desktop\n';
let updated;
if (action === 'enable') {
  if (original.includes('agent-group-desktop')) throw Error('Already present. Disable before updating.');
  const first = original.split('\n').map(line=>line.trim()).find(line=>line && !line.startsWith('#'));
  if ((first && !/^-(\s|$)/.test(first)) || /^\s*\.\.\.\s*$/m.test(original)) throw Error('Unexpected desktop patch format');
  const dir = join(process.env.LOCALAPPDATA,'agent-group','plugins',randomUUID());
  mkdirSync(dir,{recursive:true});
  for (const file of ['deepseek-desktop-dispatch.mjs','deepseek-desktop-bridge.mjs']) {
    copyFileSync(new URL(file, import.meta.url),join(dir,file));
  }
  const entry = join(dir,'deepseek-desktop-bridge.mjs').replaceAll('\\','/');
  updated = original + start + '- insert:\n    - id: agent-group-desktop\n      name: ' + JSON.stringify(entry) + '\n' + end;
} else {
  const i = original.indexOf(start);
  const j = original.indexOf(end);
  if (i < 0 || j <= i || !/^- insert:\n    - id: agent-group-desktop\n      name: "[^\r\n]+\/deepseek-desktop-bridge.mjs"\n$/.test(original.slice(i+start.length,j))) {
    throw Error('Managed block missing or changed. No changes made.');
  }
  updated = original.slice(0,i) + original.slice(j+end.length);
}
const temp = profile + '.' + randomUUID();
writeFileSync(temp, updated, {flag:'wx'});
if (readFileSync(profile,'utf8') !== original) throw Error('Profile changed. No changes applied.');
renameSync(temp,profile);
console.log('Desktop plugin configuration updated:',action);
