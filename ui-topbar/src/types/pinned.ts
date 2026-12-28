export interface PinnedApp {
  /** Rust 侧开始菜单固定存档键（`lnk:...` / `pkg:...`），提交布局时原样回传 */
  id: string;
  name: string;
  path: string;
  /** Rust 提取的无快捷方式箭头图标 URL（DataURL 或本地协议） */
  iconUrl?: string;
  /** 以下字段只有开始菜单扫描到的快捷方式才有，供「全部应用」列表使用 */
  section?: string;
  sortKey?: string;
  recent?: boolean;
  system?: boolean;
  pinned?: boolean;
}

export type RightView = "pinned" | "all";

/** 右键菜单里的单个应用及其固定状态 */
export interface AppMenuTarget {
  app: PinnedApp;
  pinned: boolean;
  x: number;
  y: number;
}

export type GroupIconKey =
  | "code"
  | "bot"
  | "message"
  | "briefcase"
  | "folder"
  | "gamepad"
  | "grid";

export interface AppGroup {
  id: string;
  name: string;
  icon: GroupIconKey;
  apps: PinnedApp[];
}

/** 首页固定分区：自定义分组 + 未归入任何分组的固定列表 */
export interface PinnedLayout {
  groups: AppGroup[];
  loose: PinnedApp[];
}
