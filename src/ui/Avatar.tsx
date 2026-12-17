import { AGENTS, KINDS, type AgentKind } from "../types";

const initials = { claude: "C", codex: "X", agy: "A", dsh: "D", you: "我" };

export function agentKey(name: string) {
  return KINDS.find(k => [k, AGENTS[k].name, AGENTS[k].cli].some(alias => alias.toLowerCase() === name.replace(/-\d+$/, "").toLowerCase()));
}

export function Avatar({ kind, name }: { kind?: AgentKind | "you"; name?: string }) {
  const label = kind === "you" ? "我" : kind ? AGENTS[kind].name : name;
  return <span className={`av ${kind ?? ""}`} aria-hidden="true" title={label}>
    {kind ? initials[kind] : name?.slice(0, 1)}
  </span>;
}

export function Stack({ kinds }: { kinds: AgentKind[] }) {
  return <span className="stack">{kinds.map((kind,i) => <Avatar key={i} kind={kind} />)}</span>;
}
