import type { AgentKind, MemberConfig, TeamTemplate } from "./types";

export const developmentTeam: TeamTemplate = {
  name: "软件开发团队",
  members: [
    { cli: "codex", name: "Codex", is_leader: true, duty: "项目经理", instructions: "根据成员职责拆分任务，独立工作优先并行，明确验收条件，收齐结果后汇总并指出风险。" },
    { cli: "dsh", name: "DeepSeek-1", is_leader: false, duty: "前端工程师", instructions: "负责界面、交互和无障碍体验，说明如何验证。" },
    { cli: "dsh", name: "DeepSeek-2", is_leader: false, duty: "后端工程师", instructions: "负责接口、数据存储和错误处理，补充必要的测试。" },
    { cli: "dsh", name: "DeepSeek-3", is_leader: false, duty: "代码审查工程师", instructions: "默认只读审查，按严重程度报告问题、文件位置和复现条件。说明未看到的改动。" },
  ],
};

export function snapshotTeam(name: string, members: MemberConfig[]): TeamTemplate {
  return {
    name: name.trim(),
    members: members.map(({ cli, name, is_leader, duty, instructions }) =>
      ({ cli, name, is_leader, duty, instructions })),
  };
}

export function instantiateTeam(team: TeamTemplate, paths?: Partial<Record<AgentKind, string | null>>): MemberConfig[] {
  return team.members.map(({ cli, name, is_leader, duty, instructions }) => ({
    cli, name, is_leader, duty, instructions,
    instance_id: crypto.randomUUID(),
    cli_path: paths?.[cli] ?? null,
  }));
}
