import type { ChatMessage, MemberConfig } from "./types";

export function senderKey(m: ChatMessage) {
  if (m.kind !== "agent") return m.kind;
  return m.instance_id ? "member:" + m.instance_id : "legacy:" + JSON.stringify([m.agent, m.from]);
}

export function senderOptions(messages: ChatMessage[], members: MemberConfig[]) {
  const labels = new Map<string, string>([["user", "你"], ["system", "系统消息"]]);
  for (const m of members) labels.set("member:" + m.instance_id, m.name);
  for (const m of messages) {
    if (m.kind !== "agent") continue;
    const key = senderKey(m);
    if (m.instance_id && labels.has(key) && members.some(v => v.instance_id === m.instance_id)) continue;
    labels.set(key, m.from + (m.instance_id ? "（已离群）" : "（旧记录）"));
  }
  return Array.from(labels, ([key, name]) => ({key, name}));
}

// Treat punctuation in code, file paths and @mentions literally.
export function literalPattern(query: string) {
  const term = query.trim();
  return term ? new RegExp(term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "iu") : null;
}

export function searchMessages(messages: ChatMessage[], query: string, sender: string) {
  const pattern = literalPattern(query);
  const hits: {message: ChatMessage; start: number; length: number}[] = [];
  for (let i = messages.length - 1; i >= 0; i--) {
    const message = messages[i];
    if (sender && senderKey(message) !== sender) continue;
    const match = pattern?.exec(message.text);
    if (pattern && !match) continue;
    hits.push({message, start: match?.index ?? 0, length: match?.[0].length ?? 0});
  }
  return hits;
}
