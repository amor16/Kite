export type WidgetId =
  | "countdown"
  | "music"
  | "clipboard"
  | "sysmon"
  | "scratchpad";

export type WidgetDock = "hidden" | "island" | "left" | "right";

export interface WidgetInstanceState {
  id: WidgetId;
  /** 是否在组件库中开启（开启后显示在左侧组件启动器中） */
  enabled: boolean;
  /** 当前展示位置：hidden 仅留在启动器，island 顶栏灵动岛，left/right 侧边大窗口 */
  dock: WidgetDock;
  /** 记住最近一次非 hidden 的停靠位置，便于从启动器一键恢复 */
  lastDock?: "island" | "left" | "right";
  /** 同一区域内的排列顺序 */
  order: number;
}

export interface WidgetMeta {
  id: WidgetId;
  name: string;
  nameEn: string;
  shortLabel: string;
  shortLabelEn: string;
  description: string;
  descriptionEn: string;
  badge: string;
  badgeEn: string;
  /** CSS 变量名，例如 var(--kite-w-countdown) */
  accentVar: string;
  /** 渐变起止背景（仅用于启动器方块装饰，包豪斯下走纯色/描边） */
  gradientVar: string;
  defaultDock: WidgetDock;
  tier: 1 | 2 | 3;
}

export const MAX_ISLAND_CAPSULES = 6;

export const ALL_WIDGET_IDS: WidgetId[] = [
  "countdown",
  "music",
  "clipboard",
  "sysmon",
  "scratchpad",
];

export const WIDGET_REGISTRY: Record<WidgetId, WidgetMeta> = {
  countdown: {
    id: "countdown",
    name: "倒计时与纪念日",
    nameEn: "Countdown",
    shortLabel: "倒计时",
    shortLabelEn: "Timer",
    description: "距离下班倒计时及自定义纪念日、生日倒数",
    descriptionEn: "End-of-day countdown and custom milestone badges",
    badge: "顶栏",
    badgeEn: "Island",
    accentVar: "var(--kite-w-countdown)",
    gradientVar: "var(--kite-w-countdown-grad)",
    defaultDock: "island",
    tier: 1,
  },
  music: {
    id: "music",
    name: "音乐播放器",
    nameEn: "Music",
    shortLabel: "音乐",
    shortLabelEn: "Music",
    description: "基于系统 SMTC 的多音源媒体播控与切换",
    descriptionEn: "Multi-source media control via Windows SMTC",
    badge: "顶栏 · 多音源",
    badgeEn: "Island · SMTC",
    accentVar: "var(--kite-w-music)",
    gradientVar: "var(--kite-w-music-grad)",
    defaultDock: "island",
    tier: 2,
  },
  clipboard: {
    id: "clipboard",
    name: "剪贴板历史",
    nameEn: "Clipboard",
    shortLabel: "剪贴板",
    shortLabelEn: "Clip",
    description: "系统剪贴板文本记录、色值预览与置顶收藏",
    descriptionEn: "System clipboard history, hex color preview & pins",
    badge: "左侧",
    badgeEn: "Left",
    accentVar: "var(--kite-w-clipboard)",
    gradientVar: "var(--kite-w-clipboard-grad)",
    defaultDock: "left",
    tier: 1,
  },
  sysmon: {
    id: "sysmon",
    name: "系统监控",
    nameEn: "System Monitor",
    shortLabel: "监控",
    shortLabelEn: "SysMon",
    description: "实时监控 CPU 占用率与物理内存使用量",
    descriptionEn: "Real-time CPU and physical memory usage monitor",
    badge: "CPU/内存",
    badgeEn: "CPU/RAM",
    accentVar: "var(--kite-w-sysmon)",
    gradientVar: "var(--kite-w-sysmon-grad)",
    defaultDock: "island",
    tier: 2,
  },
  scratchpad: {
    id: "scratchpad",
    name: "速记便签",
    nameEn: "Scratchpad",
    shortLabel: "速记",
    shortLabelEn: "Notes",
    description: "临时便笺、代码片段随手草稿与字数统计",
    descriptionEn: "Quick scratchpad for snippets and drafts",
    badge: "右侧",
    badgeEn: "Right",
    accentVar: "var(--kite-w-scratchpad)",
    gradientVar: "var(--kite-w-scratchpad-grad)",
    defaultDock: "right",
    tier: 1,
  },
};
