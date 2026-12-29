import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, LayoutGroup, motion } from "motion/react";
import {
  AppWindow,
  Bot,
  Briefcase,
  Check,
  Code2,
  Folder,
  FolderPlus,
  Gamepad2,
  LayoutGrid,
  MessageSquare,
  Pencil,
  Pin,
  PinOff,
  Play,
  Plus,
  Search,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import { createTranslator, type I18nKey } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";
import { ToolbarPrefsControls } from "./ToolbarPrefsControls";
import type { AppGroup, GroupIconKey, PinnedApp, PinnedLayout } from "../types/pinned";
import "../styles/kite-pinned.css";

export interface PinnedGridProps {
  layout: PinnedLayout;
  allApps: PinnedApp[];
  onLaunchApps: (apps: PinnedApp[]) => void;
  onSaveLayout: (next: PinnedLayout) => void;
  onUnpinApps: (apps: PinnedApp[]) => void;
  onOpenAppPicker?: () => void;
  /** 顶部左侧：页签切换与管理员模式开关 */
  header: React.ReactNode;
  onTileContextMenu: (app: PinnedApp, x: number, y: number) => void;
}

/** 固定列表（未归入任何分组的固定应用）在拖放协议里的容器 id */
const LOOSE = "__loose__";
/** 多选拖拽到底部虚拟区域创建新分组的容器 id */
const NEW_GROUP = "__new_group__";
const DRAG_THRESHOLD = 6;

type DropTarget = { container: string; index: number };
type EditScope = "all" | string;
type DragState = {
  ids: string[];
  apps: PinnedApp[];
  x: number;
  y: number;
  target: DropTarget | null;
};

const ICON_OPTIONS: {
  key: GroupIconKey;
  labelKey: I18nKey;
  Icon: React.FC<{ className?: string; style?: React.CSSProperties }>;
}[] = [
  { key: "code", labelKey: "group.icon.code", Icon: Code2 },
  { key: "bot", labelKey: "group.icon.bot", Icon: Bot },
  { key: "message", labelKey: "group.icon.message", Icon: MessageSquare },
  { key: "briefcase", labelKey: "group.icon.briefcase", Icon: Briefcase },
  { key: "folder", labelKey: "group.icon.folder", Icon: Folder },
  { key: "gamepad", labelKey: "group.icon.gamepad", Icon: Gamepad2 },
  { key: "grid", labelKey: "group.icon.grid", Icon: LayoutGrid },
];

function GroupIcon({
  iconKey,
  className,
  style,
}: {
  iconKey: GroupIconKey;
  className?: string;
  style?: React.CSSProperties;
}) {
  const found = ICON_OPTIONS.find((item) => item.key === iconKey) ?? ICON_OPTIONS[6];
  const IconComp = found.Icon;
  return <IconComp className={className} style={style} />;
}

function containerApps(layout: PinnedLayout, container: string): PinnedApp[] {
  if (container === LOOSE) return layout.loose;
  return layout.groups.find((g) => g.id === container)?.apps ?? [];
}

/** 按页面上的出现顺序取出选中的应用（顶部固定列表优先，其次各分组） */
function orderedApps(layout: PinnedLayout, ids: Set<string>): PinnedApp[] {
  const out: PinnedApp[] = [];
  for (const a of layout.loose) if (ids.has(a.id)) out.push(a);
  for (const g of layout.groups) for (const a of g.apps) if (ids.has(a.id)) out.push(a);
  return out;
}

function nextDefaultGroupName(groups: AppGroup[], baseName: string): string {
  const names = new Set(groups.map((g) => g.name.trim()));
  if (!names.has(baseName)) return baseName;
  let n = 2;
  while (names.has(`${baseName} ${n}`)) n++;
  return `${baseName} ${n}`;
}

function createGroupWithApps(
  layout: PinnedLayout,
  ids: string[],
  defaultGroupName: string,
): { next: PinnedLayout; created: AppGroup } | null {
  const set = new Set(ids);
  const moving = orderedApps(layout, set);
  if (moving.length === 0) return null;
  const created: AppGroup = {
    id: `new_${Date.now()}`,
    name: nextDefaultGroupName(layout.groups, defaultGroupName),
    icon: "grid",
    apps: moving,
  };
  const strip = (apps: PinnedApp[]) => apps.filter((a) => !set.has(a.id));
  return {
    created,
    next: {
      groups: [...layout.groups.map((g) => ({ ...g, apps: strip(g.apps) })), created],
      loose: strip(layout.loose),
    },
  };
}

function moveApps(layout: PinnedLayout, ids: string[], target: DropTarget): PinnedLayout {
  const set = new Set(ids);
  const moving = orderedApps(layout, set);
  if (moving.length === 0) return layout;
  const targetList = containerApps(layout, target.container);
  let index = target.index;
  for (let i = 0; i < Math.min(target.index, targetList.length); i++) {
    if (set.has(targetList[i].id)) index--;
  }
  const strip = (apps: PinnedApp[]) => apps.filter((a) => !set.has(a.id));
  const insert = (apps: PinnedApp[]) => {
    const out = strip(apps);
    out.splice(Math.max(0, Math.min(index, out.length)), 0, ...moving);
    return out;
  };
  return {
    groups: layout.groups.map((g) => ({
      ...g,
      apps: g.id === target.container ? insert(g.apps) : strip(g.apps),
    })),
    loose: target.container === LOOSE ? insert(layout.loose) : strip(layout.loose),
  };
}

function layoutSignature(layout: PinnedLayout): string {
  return JSON.stringify([
    layout.groups.map((g) => [g.id, g.name, g.icon, g.apps.map((a) => a.id)]),
    layout.loose.map((a) => a.id),
  ]);
}

/** 3 列均衡瀑布流：按估算高度把自定义分组卡片放进当前最矮的列 */
function distributeColumns(
  groups: AppGroup[],
  columnCount: number,
  extraSlot: (group: AppGroup) => number,
): { cols: AppGroup[][]; heights: number[] } {
  const cols: AppGroup[][] = Array.from({ length: columnCount }, () => []);
  const heights = Array.from({ length: columnCount }, () => 0);
  for (const group of groups) {
    let minIdx = 0;
    for (let i = 1; i < columnCount; i++) {
      if (heights[i] < heights[minIdx]) minIdx = i;
    }
    cols[minIdx].push(group);
    const rows = Math.max(1, Math.ceil((group.apps.length + extraSlot(group)) / 3));
    heights[minIdx] += 58 + rows * 76;
  }
  return { cols, heights };
}

export const PinnedGrid: React.FC<PinnedGridProps> = ({
  layout: propLayout,
  allApps,
  onLaunchApps,
  onSaveLayout,
  onUnpinApps,
  onOpenAppPicker,
  header,
  onTileContextMenu,
}) => {
  const { resolvedLocale, appNameMode } = usePrefsStore();
  const t = useMemo(() => createTranslator(resolvedLocale), [resolvedLocale]);

  const [layout, setLayout] = useState<PinnedLayout>(propLayout);
  const [edit, setEdit] = useState<EditScope | null>(null);
  const [rawSelected, setSelected] = useState<Set<string>>(new Set());
  const [drag, setDrag] = useState<DragState | null>(null);

  // 新建分组草稿状态
  const [creatingGroup, setCreatingGroup] = useState(false);
  const [newGroupName, setNewGroupName] = useState("");
  const [newGroupIcon, setNewGroupIcon] = useState<GroupIconKey>("grid");

  // 添加应用弹窗状态
  const [pickerGroupId, setPickerGroupId] = useState<string | null>(null);
  const [pickerQuery, setPickerQuery] = useState("");
  const [pickerChecked, setPickerChecked] = useState<Set<string>>(new Set());
  const [colCount, setColCount] = useState(3);
  const rootWrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = rootWrapRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const updateCols = () => {
      const w = el.clientWidth;
      setColCount(w >= 640 ? 3 : w >= 420 ? 2 : 1);
    };
    updateCols();
    const ro = new ResizeObserver(updateCols);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const layoutRef = useRef(layout);
  useLayoutEffect(() => {
    layoutRef.current = layout;
  }, [layout]);
  const dragRef = useRef<DragState | null>(null);
  const pressRef = useRef<{
    app: PinnedApp;
    x: number;
    y: number;
    pointerId: number;
    captureEl: HTMLElement | null;
  } | null>(null);
  const pointerRef = useRef({ x: 0, y: 0 });
  const suppressClickRef = useRef(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  const editRef = useRef(edit);
  const onSaveLayoutRef = useRef(onSaveLayout);
  const defaultNewGroupRef = useRef(t("group.defaultNew"));
  useLayoutEffect(() => {
    editRef.current = edit;
    onSaveLayoutRef.current = onSaveLayout;
    defaultNewGroupRef.current = t("group.defaultNew");
  }, [edit, onSaveLayout, t]);

  // 编辑或拖拽进行中时不让 Rust 推送覆盖本地未提交的改动
  useEffect(() => {
    if (edit === null && dragRef.current === null) setLayout(propLayout);
  }, [propLayout, edit]);

  // 只认当前布局里仍然存在的选中项
  const selected = useMemo(() => {
    if (rawSelected.size === 0) return rawSelected;
    return new Set(orderedApps(layout, rawSelected).map((a) => a.id));
  }, [layout, rawSelected]);

  const selectedRef = useRef(selected);
  useLayoutEffect(() => {
    selectedRef.current = selected;
  }, [selected]);

  const isGroupEditing = useCallback(
    (groupId: string) => edit === "all" || edit === groupId,
    [edit],
  );

  const commit = (next: PinnedLayout) => {
    setLayout(next);
    if (edit === null) onSaveLayout(next);
  };

  const normalized = (l: PinnedLayout): PinnedLayout => ({
    ...l,
    groups: l.groups.map((g) => ({ ...g, name: g.name.trim() || t("group.unnamed") })),
  });

  // ───────── 编辑模式 ─────────

  const startEdit = (scope: EditScope) => {
    if (edit !== null && edit !== scope) {
      onSaveLayout(normalized(layout));
    }
    setEdit(scope);
  };

  const finishEdit = () => {
    const next = normalized(layout);
    setLayout(next);
    setEdit(null);
    setCreatingGroup(false);
    setPickerGroupId(null);
    onSaveLayout(next);
  };

  const cancelEdit = () => {
    setEdit(null);
    setCreatingGroup(false);
    setPickerGroupId(null);
    setLayout(propLayout);
  };

  const updateGroup = (groupId: string, patch: Partial<AppGroup>) => {
    setLayout((prev) => ({
      ...prev,
      groups: prev.groups.map((g) => (g.id === groupId ? { ...g, ...patch } : g)),
    }));
  };

  /** 删除分组只拆散分组，里面的应用回到固定列表 */
  const deleteGroup = (groupId: string) => {
    const victim = layout.groups.find((g) => g.id === groupId);
    const next = {
      groups: layout.groups.filter((g) => g.id !== groupId),
      loose: [...layout.loose, ...(victim?.apps ?? [])],
    };
    if (edit === groupId) {
      setEdit(null);
      setPickerGroupId(null);
      const fixed = normalized(next);
      setLayout(fixed);
      onSaveLayout(fixed);
    } else {
      setLayout(next);
    }
  };

  const removeFromGroup = (appId: string) => {
    setLayout((prev) => moveApps(prev, [appId], { container: LOOSE, index: prev.loose.length }));
  };

  const handleConfirmCreateGroup = (openPickerAfter: boolean) => {
    const trimmed = newGroupName.trim();
    if (!trimmed) return;
    const created: AppGroup = {
      id: `new_${Date.now()}`,
      name: trimmed,
      icon: newGroupIcon,
      apps: [],
    };
    const next = { ...layout, groups: [...layout.groups, created] };
    if (edit === null) {
      commit(next);
    } else {
      setLayout(next);
    }
    setCreatingGroup(false);
    setNewGroupName("");
    if (openPickerAfter) {
      if (edit !== "all") setEdit(created.id);
      openAppPicker(created.id);
    }
  };

  // ───────── 添加应用弹窗 ─────────

  const openAppPicker = (groupId: string) => {
    setPickerGroupId(groupId);
    setPickerQuery("");
    setPickerChecked(new Set());
    onOpenAppPicker?.();
  };

  const pickerGroup = useMemo(
    () => layout.groups.find((g) => g.id === pickerGroupId) ?? null,
    [layout, pickerGroupId],
  );

  const placedIn = useMemo(() => {
    const map = new Map<string, string>();
    for (const g of layout.groups) for (const a of g.apps) map.set(a.id, g.name);
    for (const a of layout.loose) map.set(a.id, t("group.pinnedDefault"));
    return map;
  }, [layout, t]);

  const availableAppsForPicker = useMemo(() => {
    if (!pickerGroup) return [];
    const existing = new Set(pickerGroup.apps.map((a) => a.id));
    const q = pickerQuery.trim().toLowerCase();
    return allApps.filter((app) => {
      if (existing.has(app.id)) return false;
      if (!q) return true;
      return app.name.toLowerCase().includes(q);
    });
  }, [allApps, pickerGroup, pickerQuery]);

  const togglePickerApp = (appId: string) => {
    setPickerChecked((prev) => {
      const next = new Set(prev);
      if (next.has(appId)) next.delete(appId);
      else next.add(appId);
      return next;
    });
  };

  const handleConfirmAddApps = () => {
    if (!pickerGroupId || pickerChecked.size === 0) return;
    const toAdd = allApps.filter((a) => pickerChecked.has(a.id));
    setLayout((prev) => {
      const ids = new Set(toAdd.map((a) => a.id));
      const strip = (apps: PinnedApp[]) => apps.filter((a) => !ids.has(a.id));
      return {
        groups: prev.groups.map((g) =>
          g.id === pickerGroupId
            ? { ...g, apps: [...strip(g.apps), ...toAdd] }
            : { ...g, apps: strip(g.apps) },
        ),
        loose: strip(prev.loose),
      };
    });
    setPickerGroupId(null);
  };

  // ───────── 多选 ─────────

  const clearSelection = () => setSelected((prev) => (prev.size === 0 ? prev : new Set()));

  const selectedApps = useMemo(() => orderedApps(layout, selected), [layout, selected]);

  const handleLaunchSelected = () => {
    if (selectedApps.length === 0) return;
    onLaunchApps(selectedApps);
    clearSelection();
  };

  const handleUnpinSelected = () => {
    if (selectedApps.length === 0) return;
    const ids = new Set(selectedApps.map((a) => a.id));
    setLayout((prev) => ({
      groups: prev.groups.map((g) => ({ ...g, apps: g.apps.filter((a) => !ids.has(a.id)) })),
      loose: prev.loose.filter((a) => !ids.has(a.id)),
    }));
    onUnpinApps(selectedApps);
    clearSelection();
  };

  // ───────── 拖拽 ─────────

  const setDragBoth = useCallback((next: DragState | null) => {
    dragRef.current = next;
    setDrag(next);
  }, []);

  const hitTest = useCallback((x: number, y: number, prev: DropTarget | null): DropTarget | null => {
    const el = document.elementFromPoint(x, y) as HTMLElement | null;
    if (!el) return null;
    if (el.closest("[data-drop-slot]")) return prev;
    const zone = el.closest<HTMLElement>("[data-drop-zone]");
    if (!zone) return null;
    const container = zone.dataset.dropZone!;
    if (container === NEW_GROUP) return { container: NEW_GROUP, index: 0 };
    const tile = el.closest<HTMLElement>("[data-tile-index]");
    if (tile && zone.contains(tile)) {
      const idx = Number(tile.dataset.tileIndex);
      const r = tile.getBoundingClientRect();
      return { container, index: x > r.left + r.width / 2 ? idx + 1 : idx };
    }
    if (prev && prev.container === container) return prev;
    return { container, index: containerApps(layoutRef.current, container).length };
  }, []);

  const refreshTarget = useCallback(
    (x: number, y: number) => {
      const d = dragRef.current;
      if (!d) return;
      const target = hitTest(x, y, d.target);
      const same =
        target === d.target ||
        (target !== null &&
          d.target !== null &&
          target.container === d.target.container &&
          target.index === d.target.index);
      setDragBoth({ ...d, x, y, target: same ? d.target : target });
    },
    [hitTest, setDragBoth],
  );

  const finishPress = useCallback(
    (cancelled: boolean) => {
      const press = pressRef.current;
      pressRef.current = null;
      if (press?.captureEl) {
        try {
          if (press.captureEl.hasPointerCapture?.(press.pointerId)) {
            press.captureEl.releasePointerCapture(press.pointerId);
          }
        } catch {
          // 忽略已失效的指针捕获
        }
      }
      const d = dragRef.current;
      if (!d) return;
      suppressClickRef.current = true;
      window.setTimeout(() => {
        suppressClickRef.current = false;
      }, 0);
      setDragBoth(null);
      if (cancelled || !d.target) return;

      if (d.target.container === NEW_GROUP) {
        const res = createGroupWithApps(layoutRef.current, d.ids, defaultNewGroupRef.current);
        if (!res) return;
        const { next, created } = res;
        clearSelection();
        setLayout(next);
        if (editRef.current !== "all") {
          onSaveLayoutRef.current(next);
          setEdit(created.id);
        }
        requestAnimationFrame(() => {
          const sc = scrollRef.current;
          if (sc) sc.scrollTo({ top: sc.scrollHeight, behavior: "smooth" });
        });
        return;
      }

      const next = moveApps(layoutRef.current, d.ids, d.target);
      if (layoutSignature(next) !== layoutSignature(layoutRef.current)) {
        setLayout(next);
        if (editRef.current === null) onSaveLayoutRef.current(next);
      }
      if (d.ids.length > 1) clearSelection();
    },
    [setDragBoth],
  );

  const handleTilePointerDown = (e: React.PointerEvent<HTMLElement>, app: PinnedApp) => {
    if (e.button !== 0) return;
    const captureEl = e.currentTarget;
    pressRef.current = { app, x: e.clientX, y: e.clientY, pointerId: e.pointerId, captureEl };
    pointerRef.current = { x: e.clientX, y: e.clientY };
    try {
      captureEl.setPointerCapture(e.pointerId);
    } catch {
      // 指针已失效（例如合成事件）时无法捕获，仍可通过 window 事件完成拖拽
    }
  };

  // 使用 window 级监听接管移动与释放，避免 WebView2 / 失焦 / DOM 重排导致图标卡死在鼠标上
  useEffect(() => {
    const onPointerMove = (e: PointerEvent) => {
      const press = pressRef.current;
      if (!press || press.pointerId !== e.pointerId) return;
      if (e.pointerType === "mouse" && (e.buttons & 1) === 0) {
        finishPress(false);
        return;
      }
      pointerRef.current = { x: e.clientX, y: e.clientY };
      if (!dragRef.current) {
        const dx = e.clientX - press.x;
        const dy = e.clientY - press.y;
        if (dx * dx + dy * dy < DRAG_THRESHOLD * DRAG_THRESHOLD) return;
        const curSel = selectedRef.current;
        const curLayout = layoutRef.current;
        const apps = curSel.has(press.app.id) ? orderedApps(curLayout, curSel) : [press.app];
        setDragBoth({
          ids: apps.map((a) => a.id),
          apps,
          x: e.clientX,
          y: e.clientY,
          target: null,
        });
      }
      refreshTarget(e.clientX, e.clientY);
    };

    const onPointerUp = (e: PointerEvent) => {
      const press = pressRef.current;
      if (!press) return;
      if (e.pointerId === press.pointerId || e.button === 0) {
        finishPress(false);
      }
    };

    const onPointerCancel = (e: PointerEvent) => {
      const press = pressRef.current;
      if (!press) return;
      if (e.pointerId === press.pointerId) {
        finishPress(true);
      }
    };

    const onForceCancel = () => {
      if (pressRef.current || dragRef.current) finishPress(true);
    };

    const onVisibilityChange = () => {
      if (document.hidden) onForceCancel();
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerCancel);
    window.addEventListener("blur", onForceCancel);
    window.addEventListener("contextmenu", onForceCancel);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", onPointerCancel);
      window.removeEventListener("blur", onForceCancel);
      window.removeEventListener("contextmenu", onForceCancel);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [finishPress, refreshTarget, setDragBoth]);

  const handleTileClick = (e: React.MouseEvent<HTMLElement>, app: PinnedApp) => {
    if (suppressClickRef.current) return;
    if ((e.target as HTMLElement).closest("[data-tile-action]")) return;
    if (e.ctrlKey || e.metaKey) {
      setSelected(() => {
        const next = new Set(selected);
        if (next.has(app.id)) next.delete(app.id);
        else next.add(app.id);
        return next;
      });
      return;
    }
    if (selected.size > 0) {
      clearSelection();
      return;
    }
    if (edit === null) onLaunchApps([app]);
  };

  // 拖到滚动区上下边缘时自动滚动
  const dragging = drag !== null;
  useEffect(() => {
    if (!dragging) return;
    let raf = 0;
    const tick = () => {
      const sc = scrollRef.current;
      const { x, y } = pointerRef.current;
      if (sc) {
        const r = sc.getBoundingClientRect();
        const edge = 40;
        let dy = 0;
        if (y < r.top + edge) dy = -Math.min(14, Math.ceil((r.top + edge - y) / 3));
        else if (y > r.bottom - edge) dy = Math.min(14, Math.ceil((y - (r.bottom - edge)) / 3));
        if (dy !== 0) {
          const before = sc.scrollTop;
          sc.scrollTop += dy;
          if (sc.scrollTop !== before) refreshTarget(x, y);
        }
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dragging]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (dragRef.current || pressRef.current) {
        finishPress(true);
      } else if (pickerGroupId) {
        setPickerGroupId(null);
      } else {
        clearSelection();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [finishPress, pickerGroupId]);

  // ───────── 瀑布流（仅自定义分组参与） ─────────

  const { cols: columns, heights } = useMemo(
    () =>
      distributeColumns(layout.groups, colCount, (group) =>
        edit === "all" || edit === group.id ? 1 : 0,
      ),
    [layout.groups, colCount, edit],
  );
  const draftColumn = heights.indexOf(Math.min(...heights));

  const draggingIds = useMemo(() => new Set(drag?.ids ?? []), [drag]);
  const dropTarget = drag?.target ?? null;

  const renderTile = (app: PinnedApp, index: number, groupId: string | null) => {
    const isSelected = selected.has(app.id);
    const editable = groupId !== null && isGroupEditing(groupId);
    return (
      <motion.div
        key={app.id}
        layout
        layoutId={`tile-${app.id}`}
        transition={{ type: "spring", stiffness: 520, damping: 40 }}
        data-tile-id={app.id}
        data-tile-index={index}
        onPointerDown={(e) => handleTilePointerDown(e, app)}
        onDragStart={(e) => e.preventDefault()}
        onClick={(e) => handleTileClick(e, app)}
        onContextMenu={(e) => {
          e.preventDefault();
          if (edit !== null) return;
          onTileContextMenu(app, e.clientX, e.clientY);
        }}
        className={[
          "relative touch-none",
          draggingIds.has(app.id) ? "opacity-35" : "",
        ].join(" ")}
      >
        <button
          type="button"
          title={app.name}
          className={[
            "kite-app-tile w-full h-full flex flex-col items-center py-2 px-1",
            appNameMode === "wrap" ? "justify-start" : "justify-center",
            isSelected ? "kite-app-tile--selected" : "",
          ].join(" ")}
        >
          <div className="kite-app-icon-wrap flex items-center justify-center">
            {app.iconUrl ? (
              <img
                src={app.iconUrl}
                alt={app.name}
                loading="lazy"
                decoding="async"
                draggable={false}
                className="w-9 h-9 rounded-[8px] object-contain pointer-events-none"
              />
            ) : (
              <div
                className="w-9 h-9 rounded-[8px] flex items-center justify-center"
                style={{
                  background: "var(--kite-control-bg)",
                  color: "var(--kite-text-secondary)",
                }}
              >
                <AppWindow className="w-5 h-5" />
              </div>
            )}
          </div>
          <span
            className={[
              "mt-1.5 w-full text-center text-[11px] leading-tight",
              appNameMode === "wrap"
                ? "whitespace-normal break-words [overflow-wrap:anywhere]"
                : "truncate",
            ].join(" ")}
            style={{ color: "var(--kite-text-primary)" }}
          >
            {app.name}
          </span>
        </button>

        {isSelected && (
          <span
            className="absolute top-0.5 left-0.5 w-4 h-4 rounded-full text-white flex items-center justify-center pointer-events-none"
            style={{ background: "var(--kite-accent-solid)" }}
          >
            <Check className="w-2.5 h-2.5" />
          </span>
        )}

        {editable && (
          <button
            type="button"
            data-tile-action
            title={t("group.removeFromGroupTitle")}
            aria-label={app.name}
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              removeFromGroup(app.id);
            }}
            className="absolute top-0.5 right-0.5 w-4 h-4 rounded-full bg-neutral-700 hover:bg-red-500 text-white flex items-center justify-center transition-colors"
          >
            <X className="w-2.5 h-2.5" />
          </button>
        )}
      </motion.div>
    );
  };

  const renderTiles = (apps: PinnedApp[], container: string, groupId: string | null) => {
    const out: React.ReactNode[] = [];
    const isTarget = dropTarget?.container === container;
    apps.forEach((app, i) => {
      if (isTarget && dropTarget!.index === i) out.push(<DropSlot key="__slot" />);
      out.push(renderTile(app, i, groupId));
    });
    if (isTarget && dropTarget!.index >= apps.length) out.push(<DropSlot key="__slot" />);
    return out;
  };

  const renderGroupCard = (group: AppGroup) => {
    const editing = isGroupEditing(group.id);
    const soloEditing = edit === group.id;
    const isDrop = dropTarget?.container === group.id;
    return (
      <motion.div
        key={group.id}
        layout
        layoutId={`card-${group.id}`}
        transition={{ type: "spring", stiffness: 420, damping: 38 }}
        data-drop-zone={group.id}
        className={[
          "kite-group-card p-3",
          editing ? "kite-group-card--editing" : "",
          isDrop ? "kite-group-card--drop" : "",
        ].join(" ")}
      >
        {/* 分组标题栏 */}
        <motion.div layout="position" className="mb-2.5 px-0.5">
          {editing ? (
            <>
              <div className="flex items-center gap-1.5">
                <GroupIcon
                  iconKey={group.icon}
                  className="w-3.5 h-3.5 shrink-0"
                  style={{ color: "var(--kite-accent)" }}
                />
                <input
                  autoFocus={soloEditing}
                  value={group.name}
                  onFocus={(e) => {
                    if (soloEditing) e.currentTarget.select();
                  }}
                  onChange={(e) => updateGroup(group.id, { name: e.target.value })}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && soloEditing) finishEdit();
                    if (e.key === "Escape" && soloEditing) cancelEdit();
                  }}
                  placeholder={t("group.namePlaceholder")}
                  className="flex-1 min-w-0 px-2 py-1 rounded-[7px] outline-none text-[12px]"
                  style={{
                    background: "var(--kite-input-bg)",
                    border: "var(--kite-border-width) solid var(--kite-border-color)",
                    color: "var(--kite-text-primary)",
                  }}
                />
                <button
                  type="button"
                  title={t("group.deleteGroupTitle")}
                  onClick={() => deleteGroup(group.id)}
                  className="p-1 rounded-md transition-colors hover:text-red-400"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  <Trash2 className="w-3 h-3" />
                </button>
                {soloEditing && (
                  <>
                    <button
                      type="button"
                      title={t("toolbar.done")}
                      onClick={finishEdit}
                      className="p-1 rounded-md text-white"
                      style={{ background: "var(--kite-accent-solid)" }}
                    >
                      <Check className="w-3 h-3" />
                    </button>
                    <button
                      type="button"
                      title={t("toolbar.cancel")}
                      onClick={cancelEdit}
                      className="p-1 rounded-md transition-colors"
                      style={{ color: "var(--kite-text-secondary)" }}
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </>
                )}
              </div>
              <div className="flex items-center gap-1 mt-2">
                {ICON_OPTIONS.map(({ key, labelKey, Icon }) => {
                  const selectedIcon = group.icon === key;
                  return (
                    <button
                      key={key}
                      type="button"
                      title={t(labelKey)}
                      onClick={() => updateGroup(group.id, { icon: key })}
                      className="w-6 h-6 rounded-md flex items-center justify-center transition-colors"
                      style={{
                        background: selectedIcon
                          ? "var(--kite-accent-solid)"
                          : "var(--kite-control-bg)",
                        color: selectedIcon ? "#ffffff" : "var(--kite-text-secondary)",
                      }}
                    >
                      <Icon className="w-3.5 h-3.5" />
                    </button>
                  );
                })}
              </div>
            </>
          ) : (
            <div className="group/head flex items-center justify-between gap-2">
              <div
                className="flex items-center gap-1.5 min-w-0 text-[12px] font-medium"
                style={{ color: "var(--kite-text-primary)" }}
              >
                <GroupIcon
                  iconKey={group.icon}
                  className="w-3.5 h-3.5 shrink-0"
                  style={{ color: "var(--kite-text-secondary)" }}
                />
                <span className="truncate">{group.name}</span>
                <span
                  className="kite-tabular"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  ({group.apps.length})
                </span>
              </div>
              {edit !== "all" && (
                <button
                  type="button"
                  title={t("group.editGroupTitle")}
                  onClick={() => startEdit(group.id)}
                  className="p-1 rounded-md opacity-70 group-hover/head:opacity-100 transition-opacity"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  <Pencil className="w-3 h-3" />
                </button>
              )}
            </div>
          )}
        </motion.div>

        {/* 分组内紧凑 3 列应用网格 */}
        <div className="grid grid-cols-3 gap-1 min-h-[70px]">
          {renderTiles(group.apps, group.id, group.id)}
          {editing && (
            <motion.button
              layout
              type="button"
              onClick={() => openAppPicker(group.id)}
              className="flex flex-col items-center justify-center py-2 px-1 rounded-[12px] border border-dashed transition-colors min-h-[70px]"
              style={{
                borderColor: "var(--kite-border-color)",
                color: "var(--kite-text-secondary)",
              }}
            >
              <Plus className="w-5 h-5" />
              <span className="mt-1 text-[10px]">{t("group.addTile")}</span>
            </motion.button>
          )}
          {!editing && group.apps.length === 0 && !isDrop && (
            <div
              className="col-span-3 flex items-center justify-center text-[11px]"
              style={{ color: "var(--kite-text-muted)" }}
            >
              {t("group.dropHereHint")}
            </div>
          )}
        </div>
      </motion.div>
    );
  };

  const renderLooseCard = () => {
    if (layout.loose.length === 0) return null;
    const isDrop = dropTarget?.container === LOOSE;
    return (
      <motion.div
        key={LOOSE}
        layout
        layoutId="card-loose"
        transition={{ type: "spring", stiffness: 420, damping: 38 }}
        data-drop-zone={LOOSE}
        className={["kite-group-card w-full p-3 mb-3", isDrop ? "kite-group-card--drop" : ""].join(
          " ",
        )}
      >
        <motion.div
          layout="position"
          className="flex items-center gap-1.5 mb-2.5 px-0.5 text-[12px] font-medium"
          style={{ color: "var(--kite-text-primary)" }}
        >
          <Pin
            className="w-3.5 h-3.5 shrink-0"
            style={{ color: "var(--kite-text-secondary)" }}
          />
          <span className="truncate">{t("group.pinnedDefault")}</span>
          <span className="kite-tabular" style={{ color: "var(--kite-text-muted)" }}>
            ({layout.loose.length})
          </span>
        </motion.div>
        <div
          className="grid gap-1"
          style={{
            gridTemplateColumns: "repeat(auto-fill, minmax(74px, 1fr))",
          }}
        >
          {renderTiles(layout.loose, LOOSE, null)}
        </div>
      </motion.div>
    );
  };

  return (
    <div
      ref={rootWrapRef}
      className="relative flex flex-col w-full h-full select-none"
      style={{ color: "var(--kite-text-primary)" }}
    >
      {/* 顶部操作栏 */}
      <div className="flex items-center justify-between gap-2 pb-3.5 shrink-0">
        {edit === "all" ? (
          <div className="flex items-center gap-2 text-[13px] font-medium min-w-0">
            <span className="whitespace-nowrap" style={{ color: "var(--kite-accent)" }}>
              {t("toolbar.editMode")}
            </span>
            <span style={{ color: "var(--kite-text-muted)" }}>·</span>
            <span className="truncate" style={{ color: "var(--kite-text-primary)" }}>
              {t("toolbar.pinnedManager")}
            </span>
          </div>
        ) : (
          header
        )}

        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={() => {
              setCreatingGroup(true);
              setNewGroupName("");
              setNewGroupIcon("grid");
            }}
            className="kite-btn-ghost inline-flex items-center gap-1.5 px-2.5 py-1.5 text-[12px] whitespace-nowrap"
          >
            <Plus className="w-3.5 h-3.5 shrink-0" />
            <span>{t("toolbar.newGroup")}</span>
          </button>
          {edit === "all" ? (
            <>
              <button
                type="button"
                onClick={finishEdit}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-[var(--kite-radius-btn)] text-white text-[12px] font-medium transition-colors whitespace-nowrap"
                style={{ background: "var(--kite-accent-solid)" }}
              >
                <Check className="w-3.5 h-3.5" />
                {t("toolbar.saveChanges")}
              </button>
              <button
                type="button"
                onClick={cancelEdit}
                className="kite-btn-ghost px-3 py-1.5 text-[12px] whitespace-nowrap"
              >
                {t("toolbar.cancel")}
              </button>
            </>
          ) : (
            <button
              type="button"
              title={t("toolbar.editLayout")}
              aria-label={t("toolbar.editLayout")}
              onClick={() => startEdit("all")}
              className="kite-btn-ghost kite-toolbar-btn inline-flex items-center justify-center w-8 h-8"
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
            </button>
          )}
          <ToolbarPrefsControls />
        </div>
      </div>

      {/* 3 列自适应瀑布流滚动区 */}
      <motion.div
        layoutScroll
        ref={scrollRef}
        className="kite-pinned-scroll flex-1 pr-1 pb-6"
        onClick={(e) => {
          const target = e.target as HTMLElement;
          if (!target.closest("[data-tile-id]") && !e.ctrlKey && !e.metaKey) clearSelection();
        }}
      >
        <LayoutGroup>
          {/* 顶部横向占满：固定列表（不参与下方瀑布流） */}
          {renderLooseCard()}

          {/* 自定义分组自适应列数瀑布流 */}
          <div
            className="grid gap-3 items-start"
            style={{ gridTemplateColumns: `repeat(${colCount}, minmax(0, 1fr))` }}
          >
            {columns.map((colGroups, colIdx) => (
              <div key={colIdx} className="flex flex-col gap-3">
                {colGroups.map((group) => renderGroupCard(group))}

                {/* 新建分组草稿卡片（放在当前最矮的列） */}
                {creatingGroup && colIdx === draftColumn && (
                  <motion.div layout className="kite-group-card--draft p-3">
                    <div
                      className="flex items-center justify-between mb-2 text-[12px] font-medium"
                      style={{ color: "var(--kite-accent)" }}
                    >
                      <span>{t("toolbar.newGroup")}</span>
                      <button
                        type="button"
                        onClick={() => setCreatingGroup(false)}
                        style={{ color: "var(--kite-text-muted)" }}
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    </div>

                    <div className="flex items-center gap-1 mb-2">
                      {ICON_OPTIONS.map(({ key, labelKey, Icon }) => {
                        const selectedIcon = newGroupIcon === key;
                        return (
                          <button
                            key={key}
                            type="button"
                            title={t(labelKey)}
                            onClick={() => setNewGroupIcon(key)}
                            className="w-6 h-6 rounded-md flex items-center justify-center transition-colors"
                            style={{
                              background: selectedIcon
                                ? "var(--kite-accent-solid)"
                                : "var(--kite-control-bg)",
                              color: selectedIcon ? "#ffffff" : "var(--kite-text-secondary)",
                            }}
                          >
                            <Icon className="w-3.5 h-3.5" />
                          </button>
                        );
                      })}
                    </div>

                    <input
                      autoFocus
                      value={newGroupName}
                      onChange={(e) => setNewGroupName(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") handleConfirmCreateGroup(false);
                        if (e.key === "Escape") setCreatingGroup(false);
                      }}
                      placeholder={t("group.inputNamePlaceholder")}
                      className="w-full px-2.5 py-1.5 rounded-[8px] outline-none text-[12px]"
                      style={{
                        background: "var(--kite-input-bg)",
                        border: "var(--kite-border-width) solid var(--kite-border-color)",
                        color: "var(--kite-text-primary)",
                      }}
                    />

                    <div className="mt-2.5 flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={!newGroupName.trim()}
                        onClick={() => handleConfirmCreateGroup(true)}
                        className="flex-1 py-1.5 rounded-[8px] disabled:opacity-40 text-white text-[11px] font-medium"
                        style={{ background: "var(--kite-accent-solid)" }}
                      >
                        {t("group.createAndAdd")}
                      </button>
                      <button
                        type="button"
                        disabled={!newGroupName.trim()}
                        onClick={() => handleConfirmCreateGroup(false)}
                        className="px-2.5 py-1.5 rounded-[8px] disabled:opacity-40 text-[11px]"
                        style={{
                          background: "var(--kite-control-bg)",
                          color: "var(--kite-text-primary)",
                        }}
                      >
                        {t("toolbar.done")}
                      </button>
                    </div>
                  </motion.div>
                )}
              </div>
            ))}
          </div>
        </LayoutGroup>
      </motion.div>

      {/* 拖拽到底部的虚拟落点：多选组成新分组 / 固定列表为空时放回固定列表 */}
      <AnimatePresence>
        {drag && (drag.ids.length > 1 || layout.loose.length === 0) && (
          <motion.div
            initial={{ opacity: 0, y: 12 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 12 }}
            transition={{ duration: 0.14 }}
            className="absolute left-1/2 -translate-x-1/2 bottom-3 z-20 flex items-center gap-2.5"
          >
            {drag.ids.length > 1 && (
              <div
                data-drop-zone={NEW_GROUP}
                className={[
                  "kite-new-group-drop px-4 py-2 text-[12px] flex items-center gap-1.5 whitespace-nowrap",
                  dropTarget?.container === NEW_GROUP ? "kite-new-group-drop--active" : "",
                ].join(" ")}
              >
                <FolderPlus className="w-3.5 h-3.5 pointer-events-none" />
                <span className="pointer-events-none kite-tabular">
                  {dropTarget?.container === NEW_GROUP
                    ? `${t("drag.releaseNewGroup")} (${drag.ids.length})`
                    : `${t("drag.dropNewGroup")} (${drag.ids.length})`}
                </span>
              </div>
            )}

            {layout.loose.length === 0 && (
              <div
                data-drop-zone={LOOSE}
                className={[
                  "kite-new-group-drop px-4 py-2 text-[12px] flex items-center gap-1.5 whitespace-nowrap",
                  dropTarget?.container === LOOSE ? "kite-new-group-drop--active" : "",
                ].join(" ")}
              >
                <Pin className="w-3.5 h-3.5 pointer-events-none" />
                <span className="pointer-events-none">{t("drag.dropToLoose")}</span>
              </div>
            )}
          </motion.div>
        )}
      </AnimatePresence>

      {/* 多选操作条 */}
      <AnimatePresence>
        {selectedApps.length > 0 && !drag && (
          <motion.div
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 10 }}
            transition={{ duration: 0.14 }}
            className="kite-select-bar absolute left-1/2 -translate-x-1/2 bottom-3 z-20 flex items-center gap-1.5 pl-3 pr-1.5 py-1.5"
          >
            <span
              className="text-[12px] kite-tabular mr-1"
              style={{ color: "var(--kite-text-secondary)" }}
            >
              {t("select.countPrefix")}
              {selectedApps.length}
              {t("select.countSuffix")}
            </span>
            <button
              type="button"
              onClick={handleLaunchSelected}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-[8px] text-white text-[12px] font-medium transition-colors"
              style={{ background: "var(--kite-accent-solid)" }}
            >
              <Play className="w-3 h-3" />
              {t("select.launchAll")}
            </button>
            <button
              type="button"
              onClick={handleUnpinSelected}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-[8px] text-[12px] transition-colors"
              style={{
                background: "var(--kite-control-bg)",
                color: "var(--kite-text-primary)",
              }}
            >
              <PinOff className="w-3 h-3" />
              {t("select.unpin")}
            </button>
            <button
              type="button"
              title={t("select.clearTitle")}
              onClick={clearSelection}
              className="p-1 rounded-md"
              style={{ color: "var(--kite-text-muted)" }}
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </motion.div>
        )}
      </AnimatePresence>

      {/* 拖拽跟手预览 */}
      {drag && (
        <div className="kite-drag-ghost" style={{ left: drag.x + 12, top: drag.y + 12 }}>
          <div className="relative w-11 h-11">
            {drag.apps.slice(0, 3).map((app, i) => (
              <div
                key={app.id}
                className="absolute w-9 h-9 rounded-[9px] flex items-center justify-center overflow-hidden"
                style={{
                  left: i * 4,
                  top: i * 4,
                  zIndex: 3 - i,
                  background: "var(--kite-card-bg)",
                  border: "var(--kite-border-width) solid var(--kite-border-color)",
                }}
              >
                {app.iconUrl ? (
                  <img src={app.iconUrl} alt="" loading="lazy" decoding="async" className="w-7 h-7 object-contain" />
                ) : (
                  <AppWindow
                    className="w-5 h-5"
                    style={{ color: "var(--kite-text-secondary)" }}
                  />
                )}
              </div>
            ))}
            {drag.apps.length > 1 && (
              <span
                className="absolute -top-1.5 -right-1.5 min-w-[18px] h-[18px] px-1 rounded-full text-white text-[10px] font-semibold flex items-center justify-center kite-tabular"
                style={{ background: "var(--kite-accent-solid)" }}
              >
                {drag.apps.length}
              </span>
            )}
          </div>
          {drag.apps.length === 1 && (
            <span
              className="ml-1 text-[11px] max-w-[120px] truncate"
              style={{ color: "var(--kite-text-primary)" }}
            >
              {drag.apps[0].name}
            </span>
          )}
        </div>
      )}

      {/* 添加应用到分组：居中轻量多选弹窗 */}
      <AnimatePresence>
        {pickerGroup && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.14 }}
            className="absolute inset-0 z-30 flex items-center justify-center rounded-[14px]"
            style={{ background: "var(--kite-overlay-bg)" }}
            onClick={() => setPickerGroupId(null)}
          >
            <motion.div
              initial={{ opacity: 0, scale: 0.96, y: 6 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.96, y: 6 }}
              transition={{ duration: 0.15 }}
              onClick={(e) => e.stopPropagation()}
              className="kite-modal-card w-[320px] max-h-[82%] flex flex-col p-3.5"
            >
              <div className="flex items-center justify-between mb-2.5">
                <span
                  className="text-[13px] font-medium truncate"
                  style={{ color: "var(--kite-text-primary)" }}
                >
                  {t("picker.titlePrefix")}
                  {pickerGroup.name || t("group.unnamed")}
                  {t("picker.titleSuffix")}
                </span>
                <button
                  type="button"
                  onClick={() => setPickerGroupId(null)}
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  <X className="w-4 h-4" />
                </button>
              </div>

              <div
                className="flex items-center gap-2 px-2.5 py-1.5 rounded-[9px] mb-2.5"
                style={{
                  background: "var(--kite-input-bg)",
                  border: "var(--kite-border-width) solid var(--kite-border-color)",
                }}
              >
                <Search
                  className="w-3.5 h-3.5 shrink-0"
                  style={{ color: "var(--kite-text-muted)" }}
                />
                <input
                  autoFocus
                  value={pickerQuery}
                  onChange={(e) => setPickerQuery(e.target.value)}
                  placeholder={t("picker.searchPlaceholder")}
                  className="w-full bg-transparent outline-none text-[12px]"
                  style={{ color: "var(--kite-text-primary)" }}
                />
              </div>

              <div className="kite-pinned-scroll flex-1 min-h-[160px] max-h-[240px] pr-1 pb-2">
                {availableAppsForPicker.length === 0 ? (
                  <div
                    className="py-10 text-center text-[12px]"
                    style={{ color: "var(--kite-text-muted)" }}
                  >
                    {t("picker.empty")}
                  </div>
                ) : (
                  <div className="flex flex-col gap-0.5">
                    {availableAppsForPicker.map((app) => {
                      const checked = pickerChecked.has(app.id);
                      const where = placedIn.get(app.id);
                      return (
                        <button
                          key={app.id}
                          type="button"
                          onClick={() => togglePickerApp(app.id)}
                          className="w-full flex items-center gap-2.5 px-2 py-1.5 rounded-[8px] text-left transition-colors"
                          style={{
                            background: checked ? "var(--kite-accent-soft)" : "transparent",
                          }}
                        >
                          <span
                            className="w-4 h-4 rounded-[4px] border flex items-center justify-center shrink-0"
                            style={{
                              background: checked ? "var(--kite-accent-solid)" : "transparent",
                              borderColor: checked
                                ? "var(--kite-accent-solid)"
                                : "var(--kite-border-color)",
                              color: checked ? "#ffffff" : "transparent",
                            }}
                          >
                            {checked && <Check className="w-3 h-3" />}
                          </span>
                          {app.iconUrl ? (
                            <img
                              src={app.iconUrl}
                              alt=""
                              loading="lazy"
                              decoding="async"
                              className="w-5 h-5 rounded-[4px] object-contain"
                            />
                          ) : (
                            <AppWindow
                              className="w-4 h-4 shrink-0"
                              style={{ color: "var(--kite-text-secondary)" }}
                            />
                          )}
                          <span
                            className={[
                              "flex-1 min-w-0 text-[12px]",
                              appNameMode === "wrap"
                                ? "whitespace-normal break-words leading-snug [overflow-wrap:anywhere]"
                                : "truncate",
                            ].join(" ")}
                            style={{ color: "var(--kite-text-primary)" }}
                          >
                            {app.name}
                          </span>
                          {where && (
                            <span
                              className="shrink-0 text-[10px] truncate max-w-[90px]"
                              style={{ color: "var(--kite-text-muted)" }}
                            >
                              {t("picker.placedPrefix")}
                              {where}
                              {t("picker.placedSuffix")}
                            </span>
                          )}
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>

              <div
                className="mt-3 pt-2.5 flex items-center justify-end gap-2"
                style={{ borderTop: "var(--kite-border-width) solid var(--kite-border-soft)" }}
              >
                <button
                  type="button"
                  onClick={() => setPickerGroupId(null)}
                  className="kite-btn-ghost px-3 py-1.5 text-[12px]"
                >
                  {t("toolbar.cancel")}
                </button>
                <button
                  type="button"
                  disabled={pickerChecked.size === 0}
                  onClick={handleConfirmAddApps}
                  className="px-3 py-1.5 rounded-[var(--kite-radius-btn)] disabled:opacity-40 text-white text-[12px] font-medium kite-tabular"
                  style={{ background: "var(--kite-accent-solid)" }}
                >
                  {t("picker.confirmAdd")} ({pickerChecked.size})
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
};

function DropSlot() {
  return (
    <motion.div
      layout
      data-drop-slot
      initial={{ opacity: 0, scale: 0.85 }}
      animate={{ opacity: 1, scale: 1 }}
      transition={{ duration: 0.12 }}
      className="kite-drop-slot min-h-[70px]"
    />
  );
}
