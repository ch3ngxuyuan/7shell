/**
 * 会话列表右键菜单的个人运维快捷扩展：
 * 为支持监控/SSH 的会话追加「查看进程、网络连接、安全运维、常用命令、终端实时 IP 提取」入口。
 *
 * 独立文件以最小化对上游 `sessions.ts` 的侵入，且不修改上游 i18n JSON 文件。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { Cpu, FileSearch, FileText, Network, Radar, Shield, TerminalSquare, X, XCircle } from "@lucide/vue";
import { ref } from "vue";

import type { MenuEntry } from "@/lib/menu/types";
import type { InspectView } from "@/stores/terminals";
import { protocolSupports } from "@/types/generated/protocols";
import type { Session } from "@/types/session";

/**
 * 跨组件传递的“文件搜索预填路径”状态（由文件浏览器右键触发，FileSearchPage 监听消费）。
 * @author Silence
 * @created 2026-12-07
 */
export interface PendingFileSearchTarget {
  readonly sessionId: string;
  readonly path: string;
  readonly seq: number;
}

let fileSearchSeq = 0;

/** 当前待消费的文件内容搜索预填目标。 */
export const pendingFileSearchTarget = ref<PendingFileSearchTarget | null>(null);

/**
 * 设置待跳转到「文件内容搜索」页面后自动填入的路径。
 * @author Silence
 * @created 2026-12-07
 */
export function setPendingFileSearchTarget(sessionId: string, path: string): void {
  const normalized = path.trim();
  if (!normalized) {
    return;
  }
  fileSearchSeq += 1;
  pendingFileSearchTarget.value = {
    sessionId,
    path: normalized,
    seq: fileSearchSeq,
  };
}

/**
 * 为文件浏览器右键菜单构建「搜索内容」扩展菜单项（独立封装以最小化侵入上游 `files.ts`）。
 * @author Silence
 * @created 2026-12-07
 */
export function fileContentSearchMenuEntries(path: string, onSearch: (targetPath: string) => void): MenuEntry[] {
  const normalized = path.trim();
  if (!normalized) {
    return [];
  }
  return [
    { kind: "separator", id: "custom-file-search-sep" },
    {
      kind: "action",
      id: "custom-file-search-content",
      labelKey: "",
      labelText: "搜索内容",
      icon: FileSearch,
      run: () => onSearch(normalized),
    },
  ];
}

export interface SessionOpsMenuActions {
  /** 打开指定会话的运维检视页（进程 / 网络 / 安全运维 / 常用命令 / 网站日志 / 文件搜索）。 */
  readonly openInspect: (session: Session, view: InspectView) => void | Promise<void>;
  /** 打开终端实时 IP 提取悬浮窗（自动关联该会话终端）。 */
  readonly openIpExtractor: (session: Session) => void | Promise<void>;
  /** 关闭该会话除 SSH 终端以外的其他所有标签页。 */
  readonly closeOtherWindows: (session: Session) => void;
  /** 关闭该会话的所有标签页（含 SSH 终端）。 */
  readonly closeAllWindows: (session: Session) => void;
  /** 该会话当前已打开的标签总数。 */
  readonly openTabCount: number;
  /** 该会话除 SSH 终端以外的非终端标签数量。 */
  readonly openNonTerminalCount: number;
}

/**
 * 构建会话右键菜单的运维扩展条目与批量关闭窗口操作。
 * @author Silence
 * @created 2026-12-07
 */
export function sessionOpsMenu(session: Session, actions: SessionOpsMenuActions): MenuEntry[] {
  const entries: MenuEntry[] = [];

  if (protocolSupports(session.protocol, "hostMetrics")) {
    entries.push(
      { kind: "separator", id: "custom-ops-sep" },
      {
        kind: "action",
        id: "custom-ops-processes",
        labelKey: "",
        labelText: "查看进程",
        icon: Cpu,
        run: () => actions.openInspect(session, "processes"),
      },
      {
        kind: "action",
        id: "custom-ops-network",
        labelKey: "",
        labelText: "网络连接",
        icon: Network,
        run: () => actions.openInspect(session, "network"),
      },
      {
        kind: "action",
        id: "custom-ops-security",
        labelKey: "",
        labelText: "安全运维",
        icon: Shield,
        run: () => actions.openInspect(session, "security"),
      },
      {
        kind: "action",
        id: "custom-ops-commands",
        labelKey: "",
        labelText: "常用命令",
        icon: TerminalSquare,
        run: () => actions.openInspect(session, "commands"),
      },
      {
        kind: "action",
        id: "custom-ops-weblogs",
        labelKey: "",
        labelText: "查看网站日志",
        icon: FileText,
        run: () => actions.openInspect(session, "weblogs"),
      },
      {
        kind: "action",
        id: "custom-ops-filesearch",
        labelKey: "",
        labelText: "文件内容搜索",
        icon: FileSearch,
        run: () => actions.openInspect(session, "filesearch"),
      },
      {
        kind: "action",
        id: "custom-ops-ip-extractor",
        labelKey: "",
        labelText: "终端实时 IP 提取",
        icon: Radar,
        run: () => actions.openIpExtractor(session),
      },
    );
  }

  if (actions.openTabCount > 0) {
    entries.push(
      { kind: "separator", id: "custom-close-sep" },
      {
        kind: "action",
        id: "custom-close-non-terminal",
        labelKey: "",
        labelText: `关闭除 SSH 终端外的其他窗口 (${actions.openNonTerminalCount})`,
        icon: X,
        disabled: actions.openNonTerminalCount === 0,
        run: () => actions.closeOtherWindows(session),
      },
      {
        kind: "action",
        id: "custom-close-all-session",
        labelKey: "",
        labelText: `关闭该会话所有窗口 (${actions.openTabCount})`,
        icon: XCircle,
        danger: true,
        run: () => actions.closeAllWindows(session),
      },
    );
  }

  return entries;
}
