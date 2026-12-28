import { useSyncExternalStore } from "react";
import {
  ALL_WIDGET_IDS,
  MAX_ISLAND_CAPSULES,
  WIDGET_REGISTRY,
  type WidgetDock,
  type WidgetId,
  type WidgetInstanceState,
} from "../types/widgets";

const STORAGE_KEY = "kite.widgets.layout.v1";

const DEFAULT_LAYOUT: Partial<Record<WidgetId, WidgetDock>> = {
  music: "island",
  countdown: "island",
  clipboard: "left",
};

export interface WidgetDragState {
  active: boolean;
  widgetId: WidgetId | null;
  sourceDock: WidgetDock | null;
  label: string;
  accentVar: string;
  overZone: "island" | "left" | "right" | null;
  pointerX: number;
  pointerY: number;
}

export interface WidgetLayoutSnapshot {
  items: Record<WidgetId, WidgetInstanceState>;
  libraryOpen: boolean;
  launcherOpen: boolean;
  activePopover: WidgetId | null;
  drag: WidgetDragState;
}

function buildDefaultItems(): Record<WidgetId, WidgetInstanceState> {
  const result = {} as Record<WidgetId, WidgetInstanceState>;
  const dockCounters: Record<WidgetDock, number> = {
    hidden: 0,
    island: 0,
    left: 0,
    right: 0,
  };
  const defaultOrder = Object.keys(DEFAULT_LAYOUT) as WidgetId[];
  const ordered = [
    ...defaultOrder,
    ...ALL_WIDGET_IDS.filter((id) => !defaultOrder.includes(id)),
  ];
  ordered.forEach((id) => {
    const targetDock = DEFAULT_LAYOUT[id];
    const dock: WidgetDock = targetDock ?? "hidden";
    result[id] = {
      id,
      enabled: targetDock !== undefined,
      dock,
      lastDock: dock !== "hidden" ? dock : undefined,
      order: dockCounters[dock]++,
    };
  });
  return result;
}

function sanitizeItems(rawItems: unknown): Record<WidgetId, WidgetInstanceState> | null {
  if (!rawItems || typeof rawItems !== "object") return null;
  const src = rawItems as Record<string, Partial<WidgetInstanceState>>;
  const fallback = buildDefaultItems();
  const validDocks: WidgetDock[] = ["hidden", "island", "left", "right"];
  const validLastDocks = ["island", "left", "right"] as const;
  const out = {} as Record<WidgetId, WidgetInstanceState>;
  ALL_WIDGET_IDS.forEach((id, idx) => {
    const item = src[id];
    if (!item) {
      out[id] = { ...fallback[id], enabled: false, dock: "hidden", order: idx };
      return;
    }
    const dock = validDocks.includes(item.dock as WidgetDock)
      ? (item.dock as WidgetDock)
      : "hidden";
    const lastDock = validLastDocks.includes(item.lastDock as "island" | "left" | "right")
      ? (item.lastDock as "island" | "left" | "right")
      : dock !== "hidden"
        ? dock
        : undefined;
    out[id] = {
      id,
      enabled: Boolean(item.enabled),
      dock,
      lastDock,
      order: typeof item.order === "number" ? item.order : idx,
    };
  });
  return rebalanceIslandOverflow(out);
}

function pickSideDock(
  items: Record<WidgetId, WidgetInstanceState>,
  excludeId?: WidgetId,
): "left" | "right" {
  let leftCount = 0;
  let rightCount = 0;
  for (const it of Object.values(items)) {
    if (!it.enabled || it.id === excludeId) continue;
    if (it.dock === "left") leftCount++;
    else if (it.dock === "right") rightCount++;
  }
  return leftCount <= rightCount ? "left" : "right";
}

function rebalanceIslandOverflow(
  items: Record<WidgetId, WidgetInstanceState>,
): Record<WidgetId, WidgetInstanceState> {
  const islandList = Object.values(items)
    .filter((i) => i.enabled && i.dock === "island")
    .sort((a, b) => a.order - b.order);
  if (islandList.length <= MAX_ISLAND_CAPSULES) return items;

  const next = { ...items };
  const extras = islandList.slice(MAX_ISLAND_CAPSULES);
  for (const extra of extras) {
    const side = pickSideDock(next, extra.id);
    const sideOrder = Object.values(next).filter((i) => i.enabled && i.dock === side).length;
    next[extra.id] = {
      ...next[extra.id],
      dock: side,
      lastDock: side,
      order: sideOrder,
    };
  }
  return next;
}

function loadSaved(): Record<WidgetId, WidgetInstanceState> {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return buildDefaultItems();
    }
    const parsed = JSON.parse(raw) as { items?: unknown };
    return sanitizeItems(parsed.items) ?? buildDefaultItems();
  } catch {
    return buildDefaultItems();
  }
}

const EMPTY_DRAG: WidgetDragState = {
  active: false,
  widgetId: null,
  sourceDock: null,
  label: "",
  accentVar: "var(--kite-accent)",
  overZone: null,
  pointerX: 0,
  pointerY: 0,
};

let state: WidgetLayoutSnapshot = {
  items: loadSaved(),
  libraryOpen: false,
  launcherOpen: false,
  activePopover: null,
  drag: EMPTY_DRAG,
};

const listeners = new Set<() => void>();

function emit() {
  for (const fn of listeners) fn();
}

function saveAndSync(items: Record<WidgetId, WidgetInstanceState>) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ items }));
  } catch {
    // 忽略存储写入受限
  }
  window.chrome?.webview?.postMessage({
    type: "widget_sync",
    channel: "layout",
    items,
  });
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function getSnapshot(): WidgetLayoutSnapshot {
  return state;
}

function syncLauncherStateToHost(open: boolean) {
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "launcher_state",
    value: open ? 1 : 0,
  });
}

export function setLauncherOpen(open: boolean) {
  if (state.launcherOpen === open) return;
  state = { ...state, launcherOpen: open };
  syncLauncherStateToHost(open);
  emit();
}

export function toggleLauncherOpen() {
  setLauncherOpen(!state.launcherOpen);
}

export function setLibraryOpen(open: boolean) {
  if (state.libraryOpen === open) return;
  const nextLauncher = open ? false : state.launcherOpen;
  state = {
    ...state,
    libraryOpen: open,
    launcherOpen: nextLauncher,
    activePopover: open ? null : state.activePopover,
  };
  if (open) syncLauncherStateToHost(false);
  emit();
}

export function setActivePopover(id: WidgetId | null) {
  if (state.activePopover === id) return;
  state = { ...state, activePopover: id };
  emit();
}

export function togglePopover(id: WidgetId) {
  setActivePopover(state.activePopover === id ? null : id);
}

export function toggleWidgetEnabled(id: WidgetId) {
  const prev = state.items[id];
  const nextEnabled = !prev.enabled;
  if (!nextEnabled) {
    const items: Record<WidgetId, WidgetInstanceState> = {
      ...state.items,
      [id]: {
        ...prev,
        enabled: false,
        dock: "hidden",
        lastDock: prev.dock !== "hidden" ? prev.dock : prev.lastDock,
      },
    };
    state = {
      ...state,
      items,
      activePopover: state.activePopover === id ? null : state.activePopover,
    };
    saveAndSync(items);
    emit();
    return;
  }

  const preferred = WIDGET_REGISTRY[id].defaultDock;
  let target: "island" | "left" | "right" =
    prev.lastDock ?? (preferred === "hidden" ? "island" : preferred);
  if (target === "island") {
    const islandCount = Object.values(state.items).filter(
      (i) => i.enabled && i.dock === "island" && i.id !== id,
    ).length;
    if (islandCount >= MAX_ISLAND_CAPSULES) {
      target = pickSideDock(state.items, id);
    }
  }
  moveWidgetToDock(id, target);
}

export function canDropToIsland(
  items: Record<WidgetId, WidgetInstanceState>,
  widgetId: WidgetId | null,
): boolean {
  if (!widgetId) return false;
  const cur = items[widgetId];
  if (cur?.enabled && cur.dock === "island") return true;
  const islandCount = Object.values(items).filter(
    (i) => i.enabled && i.dock === "island" && i.id !== widgetId,
  ).length;
  return islandCount < MAX_ISLAND_CAPSULES;
}

export function moveWidgetToDock(id: WidgetId, dock: WidgetDock) {
  const prev = state.items[id];
  if (!prev) return;
  if (dock === "island" && !canDropToIsland(state.items, id)) {
    return;
  }
  const nextItems: Record<WidgetId, WidgetInstanceState> = { ...state.items };

  const siblings = Object.values(nextItems).filter(
    (item) => item.enabled && item.dock === dock && item.id !== id,
  );
  const maxOrder = siblings.reduce((m, s) => Math.max(m, s.order), -1);
  const nextLastDock = dock !== "hidden" ? dock : prev.lastDock;
  nextItems[id] = {
    ...prev,
    enabled: true,
    dock,
    lastDock: nextLastDock,
    order: prev.dock === dock ? prev.order : maxOrder + 1,
  };

  state = {
    ...state,
    items: nextItems,
    activePopover:
      dock === "island"
        ? state.activePopover
        : state.activePopover === id
          ? null
          : state.activePopover,
  };
  saveAndSync(nextItems);
  emit();
}

export function hideWidget(id: WidgetId) {
  const prev = state.items[id];
  if (!prev || prev.dock === "hidden") return;
  const items: Record<WidgetId, WidgetInstanceState> = {
    ...state.items,
    [id]: {
      ...prev,
      enabled: true,
      dock: "hidden",
      lastDock: prev.dock,
    },
  };
  state = {
    ...state,
    items,
    activePopover: state.activePopover === id ? null : state.activePopover,
  };
  saveAndSync(items);
  emit();
}

export function removeWidget(id: WidgetId) {
  const prev = state.items[id];
  if (!prev) return;
  const items: Record<WidgetId, WidgetInstanceState> = {
    ...state.items,
    [id]: {
      ...prev,
      enabled: false,
      dock: "hidden",
      lastDock: prev.dock !== "hidden" ? prev.dock : prev.lastDock,
    },
  };
  state = {
    ...state,
    items,
    activePopover: state.activePopover === id ? null : state.activePopover,
  };
  saveAndSync(items);
  emit();
}

export function onLauncherWidgetClick(id: WidgetId): WidgetDock {
  const cur = state.items[id];
  if (!cur.enabled || cur.dock === "hidden") {
    const preferred = WIDGET_REGISTRY[id].defaultDock;
    let target: "island" | "left" | "right" =
      cur.lastDock ?? (preferred === "hidden" ? "island" : preferred);
    if (target === "island") {
      const islandCount = Object.values(state.items).filter(
        (i) => i.enabled && i.dock === "island" && i.id !== id,
      ).length;
      if (islandCount >= MAX_ISLAND_CAPSULES) {
        target = pickSideDock(state.items, id);
      }
    }
    moveWidgetToDock(id, target);
    return target;
  }
  hideWidget(id);
  return "hidden";
}

export function startWidgetDrag(
  widgetId: WidgetId,
  pointerX: number,
  pointerY: number,
  locale: "zh-CN" | "en" = "zh-CN",
) {
  const meta = WIDGET_REGISTRY[widgetId];
  const cur = state.items[widgetId];
  const drag: WidgetDragState = {
    active: true,
    widgetId,
    sourceDock: cur?.dock ?? "hidden",
    label: locale === "en" ? meta.shortLabelEn : meta.shortLabel,
    accentVar: meta.accentVar,
    overZone: null,
    pointerX,
    pointerY,
  };
  state = { ...state, drag, launcherOpen: false, activePopover: null };
  syncLauncherStateToHost(false);
  window.chrome?.webview?.postMessage({
    type: "widget_drag",
    active: true,
    widgetId,
    label: drag.label,
    accentVar: drag.accentVar,
    overZone: null,
  });
  emit();
}

export function updateWidgetDrag(
  pointerX: number,
  pointerY: number,
  overZone: "island" | "left" | "right" | null,
) {
  if (!state.drag.active) return;
  const changedZone = state.drag.overZone !== overZone;
  state = {
    ...state,
    drag: { ...state.drag, pointerX, pointerY, overZone },
  };
  if (changedZone) {
    window.chrome?.webview?.postMessage({
      type: "widget_drag",
      active: true,
      widgetId: state.drag.widgetId,
      label: state.drag.label,
      accentVar: state.drag.accentVar,
      overZone,
    });
  }
  emit();
}

export function endWidgetDrag(commitZone?: "island" | "left" | "right" | null) {
  const { widgetId, overZone } = state.drag;
  const target = commitZone !== undefined ? commitZone : overZone;
  state = { ...state, drag: EMPTY_DRAG };
  window.chrome?.webview?.postMessage({
    type: "widget_drag",
    active: false,
    widgetId: null,
    overZone: null,
  });
  if (widgetId && target) {
    moveWidgetToDock(widgetId, target);
  } else {
    emit();
  }
}

export function handleWidgetLayoutHostMessage(msg: Record<string, unknown>) {
  if (msg.type === "widget_sync" && msg.channel === "layout") {
    const items = sanitizeItems(msg.items);
    if (!items) return;
    state = { ...state, items };
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify({ items }));
    } catch {
      // 忽略
    }
    emit();
  } else if (msg.type === "widget_drag") {
    const active = Boolean(msg.active);
    if (!active) {
      if (state.drag.active) {
        state = { ...state, drag: EMPTY_DRAG };
        emit();
      }
      return;
    }
    const widgetId = typeof msg.widgetId === "string" ? (msg.widgetId as WidgetId) : null;
    const overZone =
      msg.overZone === "island" || msg.overZone === "left" || msg.overZone === "right"
        ? msg.overZone
        : null;
    state = {
      ...state,
      drag: {
        ...state.drag,
        active: true,
        widgetId,
        label: typeof msg.label === "string" ? msg.label : "",
        accentVar: typeof msg.accentVar === "string" ? msg.accentVar : "var(--kite-accent)",
        overZone,
      },
    };
    emit();
  }
}

export function initWidgetLayoutStorageSync(): () => void {
  if (typeof window === "undefined") return () => {};
  const onStorage = (e: StorageEvent) => {
    if (e.key !== STORAGE_KEY || !e.newValue) return;
    try {
      const parsed = JSON.parse(e.newValue) as { items?: unknown };
      const items = sanitizeItems(parsed.items);
      if (!items) return;
      state = { ...state, items };
      emit();
    } catch {
      // 忽略无效存储
    }
  };
  window.addEventListener("storage", onStorage);
  return () => window.removeEventListener("storage", onStorage);
}

export function getDockedWidgets(
  items: Record<WidgetId, WidgetInstanceState>,
  dock: WidgetDock,
): WidgetInstanceState[] {
  return Object.values(items)
    .filter((i) => i.enabled && i.dock === dock)
    .sort((a, b) => a.order - b.order);
}

export function getEnabledWidgets(
  items: Record<WidgetId, WidgetInstanceState>,
): WidgetInstanceState[] {
  return ALL_WIDGET_IDS.map((id) => items[id]).filter((i) => i && i.enabled);
}

export function useWidgetLayoutStore() {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
