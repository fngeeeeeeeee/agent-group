import type { CliStatus } from "./types";

export type Tool = "codex" | "dsh";
export type Check = { action: "inspect" | "verify"; ok: boolean; message: string };

const labels = {
  pending: "待检测", missing: "未检测到", path: "路径异常", login: "未登录",
  stored: "已识别本地登录", expired: "登录需确认", ready: "已检测", verified: "已验证", failed: "连接失败", scan: "检测失败",
};
type State = keyof typeof labels;

const fixes = {
  "模型权限": "检查成员设置的模型，改用账号支持的模型后再验证。",
  "额度或限流": "检查账号剩余额度，等待限流解除后再试。",
  "访问权限": "检查账号权限、工作目录和客户端审批。",
  "客户端连接": "打开客户端并检查插件连接。",
  "调用超时": "检查网络和代理，稍后再试。",
  "网络或服务": "检查网络、代理和服务状态。",
  "磁盘空间": "清理磁盘空间后重试。",
  "临时目录": "检查系统临时目录是否可写。",
  "登录状态未知": "在终端运行 codex login status 核对登录方式。",
  "API Key": "当前使用 API Key。验证 ChatGPT 账号前请先切换登录方式。",
};

export function diagnose(kind: Tool, info: CliStatus | undefined, manual: boolean,
                         account?: string | null, check?: Check) {
  const result = (state: State, reason: string, hint: string) =>
    ({ state, label: labels[state], reason, hint });
  const login = () => result("login", "账号登录", kind === "codex"
    ? "在终端运行 codex login，选择 ChatGPT 登录，再检测能力。"
    : "当前 dsh 未找到登录。若 Harness 已登录，请选该客户端的 DeepSeek Harness.exe，核对 Windows 用户和 DSH_HOME 后重新检测。");
  const path = () => result("path", "启动或版本检查失败", manual
    ? "检查所选文件是否仍可运行，或点「用自动」恢复自动查找。"
    : "检查安装是否完整，重新检测或在成员设置里选择程序。");
  if (check?.ok && check.action === "verify") {
    return result("verified", "测试回复匹配", "当前账号和模型已收到测试回复，仅代表本次验证。");
  }
  if (check && !check.ok) {
    const msg = check.message;
    if (kind === "dsh" && /账号登录|登录失效|登录过期/.test(msg)) {
      return result("expired", "账号登录", "本次账号验证未通过。请在 Harness 确认当前账号仍可用，并核对所选客户端。");
    }
    if (/未登录|账号登录|登录失效/.test(msg)) return login();
    if (/CLI 路径|CLI 版本检测失败|无法启动 CLI|程序或文件路径/.test(msg)) return path();
    if (/无效的模型名称/.test(msg)) return result("failed", "模型权限", fixes["模型权限"]);
    for (const [reason, hint] of Object.entries(fixes)) {
      if (msg.includes(reason) || (reason === "调用超时" && msg.includes("超时"))) {
        return result("failed", reason, hint);
      }
    }
    return result("failed", "检查未通过", "核对登录、模型和网络，更新 CLI 后重试。");
  }
  if (!check && !manual) {
    if (!info) return result("pending", "没有检测结果", "点击「重新检测」获取本机状态。");
    if (info.scanFailed) return result("scan", "检测服务无响应", "请重新检测，若问题持续请重启应用。");
    if (!info.ok) {
      if (info.detail.includes("超时")) return result("scan", "检测超时", "请重新检测，或手动选择程序。");
      if (info.program) return path();
      return result("missing", "未找到程序", kind === "codex"
        ? "安装 Codex CLI 后重新检测。已安装桌面版可在群聊中选择 Codex.exe。"
        : "安装 DeepSeek Harness，在菜单中启用「管理 dsh 命令」后重新检测。");
    }
  }
  const auth = check?.message.split(" · ")[1] ?? (manual ? account : info?.account);
  if (!auth && manual) return result("pending", "手动路径待检查", "点「检测能力」检查已保存的程序。");
  if (auth?.includes("未登录")) return login();
  if (kind === "codex") {
    if (auth?.includes("API Key")) return result("ready", "API Key", fixes["API Key"]);
    if (auth?.includes("已使用 ChatGPT")) return result("ready", "ChatGPT 已登录", "已使用 ChatGPT 登录，模型权限待验证。");
    return result("ready", "登录状态未知", fixes["登录状态未知"]);
  }
  if (auth?.startsWith("已识别 Harness 本地登录")) {
    return result("stored", "本地登录已保存", "可直接发消息。模型权限和额度尚未验证。");
  }
  return result("ready", "登录状态未知", "暂时无法确认 Harness 登录状态。可直接发消息，或手动验证账号和模型。");
}

// Only emit fixed categories. CLI output, paths, model names and account text stay local.
export function connectionReport(kind: Tool, status: ReturnType<typeof diagnose>, manual: boolean,
                                 check?: Check) {
  const action = !check ? (manual ? "手动路径" : "自动检测") :
    check.action === "verify" ? "验证账号和模型" : "检测能力";
  return ["agent-group · 连接诊断", kind === "codex" ? "Codex" : "DeepSeek Harness",
    manual ? "路径来源 · 手动" : "路径来源 · 自动", "检查步骤 · " + action,
    "状态 · " + status.label, "原因 · " + status.reason].join("\n");
}
