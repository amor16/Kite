import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowUpFromLine,
  CalendarDays,
  CornerDownLeft,
  Folder,
  PanelLeft,
  PanelRight,
  Search,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { kiteSpring } from "../lib/motion";
import { createTranslator, formatHeaderDate } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";
import {
  canDropToIsland,
  endWidgetDrag,
  getDockedWidgets,
  hideWidget,
  moveWidgetToDock,
  setActivePopover,
  startWidgetDrag,
  togglePopover,
  updateWidgetDrag,
  useWidgetLayoutStore,
} from "../stores/useWidgetLayoutStore";
import {
  doesEventOccurOnDate,
  isEventDoneOnDate,
  useWidgetDataStore,
} from "../stores/useWidgetDataStore";
import {
  MAX_ISLAND_CAPSULES,
  WIDGET_REGISTRY,
  type WidgetId,
} from "../types/widgets";
import { KiteLogo } from "./KiteLogo";
import { CalendarBody, formatDateKey } from "./widgets/CalendarWidget";
import { SystemControlsPanel, SystemStatusTrigger } from "./widgets/ControlsWidget";
import { WidgetBodyView, WidgetCapsuleView } from "./widgets/WidgetRenderer";
import { WidgetGlyph } from "./widgets/WidgetGlyph";
import "../styles/kite-bar.css";

export interface LocalAppItem {
  id: string;
  name: string;
  path: string;
  iconUrl?: string | null;
}

export interface TopCapsuleBarProps {
  onWebSearch?: (query: string) => void;
  onLaunchApp?: (app: LocalAppItem) => void;
  onLogoClick?: () => void;
  localApps?: LocalAppItem[];
  appVersion?: string;
}

const DRAG_THRESHOLD = 8;

export const TopCapsuleBar: React.FC<TopCapsuleBarProps> = ({
  onWebSearch,
  onLaunchApp,
  onLogoClick,
  localApps = [],
  appVersion = "",
}) => {
  const { resolvedLocale } = usePrefsStore();
  const t = useMemo(() => createTranslator(resolvedLocale), [resolvedLocale]);
  const isEn = resolvedLocale === "en";

  const { items, activePopover, drag } = useWidgetLayoutStore();
  const { calendar, todos } = useWidgetDataStore();
  const islandWidgets = useMemo(
    () => getDockedWidgets(items, "island"),
    [items],
  );
  const visibleCapsules = islandWidgets.slice(0, MAX_ISLAND_CAPSULES);
  const overflowCapsules = islandWidgets.slice(MAX_ISLAND_CAPSULES);
  const showTopDropZone = drag.active && canDropToIsland(items, drag.widgetId);

  const [now, setNow] = useState<Date>(() => new Date());
  const [query, setQuery] = useState("");
  const [searchFocused, setSearchFocused] = useState(false);
  const [activeIndex, setActiveIndex] = useState(0);
  const [popoverLeft, setPopoverLeft] = useState<number | null>(null);
  const [overflowOpen, setOverflowOpen] = useState(false);
  const [systemPopover, setSystemPopover] = useState<"controls" | "calendar" | null>(null);

  const rootRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const capsuleRefs = useRef<Partial<Record<WidgetId, HTMLDivElement | null>>>({});

  useEffect(() => {
    window.chrome?.webview?.postMessage({
      type: "topbar_mounted",
      component: "TopCapsuleBar",
    });
  }, []);

  useEffect(() => {
    let timer: number | null = null;
    const stopClock = () => {
      if (timer !== null) {
        window.clearInterval(timer);
        timer = null;
      }
    };
    const startClock = () => {
      if (timer !== null) return;
      setNow(new Date());
      timer = window.setInterval(() => setNow(new Date()), 1000);
    };
    if (!document.hidden) {
      startClock();
    }
    const onVisChange = () => {
      if (document.hidden) stopClock();
      else startClock();
    };
    const onPanelVis = (ev: Event) => {
      const visible = (ev as CustomEvent<{ visible?: boolean }>).detail?.visible;
      if (visible === false) stopClock();
      else if (visible === true) startClock();
    };
    document.addEventListener("visibilitychange", onVisChange);
    window.addEventListener("kite:panel-visibility", onPanelVis);
    return () => {
      stopClock();
      document.removeEventListener("visibilitychange", onVisChange);
      window.removeEventListener("kite:panel-visibility", onPanelVis);
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setSearchFocused(false);
        setActivePopover(null);
        setOverflowOpen(false);
        setSystemPopover(null);
        inputRef.current?.blur();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    const dismissAll = () => {
      setSearchFocused(false);
      setActivePopover(null);
      setOverflowOpen(false);
      setSystemPopover(null);
      inputRef.current?.blur();
    };
    const onPointerDown = (e: MouseEvent) => {
      // 点击顶栏任何位置时，先收起主面板侧可能打开的浮层/菜单
      window.chrome?.webview?.postMessage({ type: "dismiss_other_popovers" });
      const target = e.target as HTMLElement | null;
      if (!target) {
        dismissAll();
        return;
      }
      // 点在打开的浮层内或触发按钮/搜索槽内，交由各自点击逻辑处理；点在顶栏空白处直接关闭所有子窗体
      const inPopover = Boolean(target.closest(".kite-popover"));
      const inTrigger = Boolean(
        target.closest("[data-popover-trigger], .kite-search-slot, .kite-island-pill"),
      );
      if (!inPopover && !inTrigger) {
        dismissAll();
      }
    };
    const onBlur = () => dismissAll();
    document.addEventListener("mousedown", onPointerDown);
    window.addEventListener("blur", onBlur);
    window.addEventListener("kite:dismiss-topbar-popovers", dismissAll);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("kite:dismiss-topbar-popovers", dismissAll);
    };
  }, []);

  const matchedApps = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const prefix: LocalAppItem[] = [];
    const contains: LocalAppItem[] = [];
    for (const app of localApps) {
      const name = app.name.toLowerCase();
      if (name.startsWith(q)) {
        prefix.push(app);
      } else if (name.includes(q)) {
        contains.push(app);
      }
    }
    return [...prefix, ...contains].slice(0, 5);
  }, [query, localApps]);

  const showSearchDropdown = searchFocused && query.trim().length > 0;

  const computePopoverLeft = useCallback((id: WidgetId): number | null => {
    const root = rootRef.current;
    if (!root) return null;
    const rootRect = root.getBoundingClientRect();
    const el = capsuleRefs.current[id];
    if (el) {
      const r = el.getBoundingClientRect();
      const center = r.left - rootRect.left + r.width / 2;
      return Math.max(12, Math.min(rootRect.width - 320, center - 154));
    }
    return Math.max(12, rootRect.width - 380);
  }, []);

  const publishHitRegions = useCallback(() => {
    const root = rootRef.current;
    if (!root) return;
    const rootRect = root.getBoundingClientRect();
    const regions = Array.from(
      root.querySelectorAll<HTMLElement>(".kite-capsule, .kite-popover"),
      (node) => {
        // 浮窗存在 Framer Motion 入场缩放/位移动画（scale/translateY），
        // 用 offset 布局坐标而非 getBoundingClientRect()，保证首帧 SetWindowRgn 就是完整最终尺寸与位置。
        if (node.classList.contains("kite-popover")) {
          let x = 0;
          let y = 0;
          let cur: HTMLElement | null = node;
          while (cur && cur !== root) {
            x += cur.offsetLeft;
            y += cur.offsetTop;
            const parent = cur.offsetParent as HTMLElement | null;
            if (parent && parent !== root) {
              x += parent.clientLeft;
              y += parent.clientTop;
            }
            cur = parent;
          }
          if (cur === root) {
            return {
              x: rootRect.left + x,
              y: rootRect.top + y,
              w: node.offsetWidth,
              h: node.offsetHeight,
            };
          }
        }
        const rect = node.getBoundingClientRect();
        return { x: rect.x, y: rect.y, w: rect.width, h: rect.height };
      },
    );
    window.chrome?.webview?.postMessage({
      type: "hit_regions",
      dpr: window.devicePixelRatio || 1,
      regions,
    });
  }, []);

  useLayoutEffect(() => {
    if (!activePopover) {
      setPopoverLeft(null);
      return;
    }
    setPopoverLeft(computePopoverLeft(activePopover));
  }, [activePopover, islandWidgets.length, computePopoverLeft]);

  useLayoutEffect(() => {
    publishHitRegions();
  }, [
    publishHitRegions,
    showSearchDropdown,
    activePopover,
    popoverLeft,
    overflowOpen,
    systemPopover,
    calendar.monthExpanded,
    calendar.secondaryCalendar,
    calendar.activeTab,
    calendar.events.length,
    todos.length,
    query,
    islandWidgets.length,
  ]);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;

    let rafId: number | null = null;
    const schedulePublish = () => {
      if (rafId !== null) return;
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        publishHitRegions();
      });
    };

    const observed = new Set<Element>();
    const ro = new ResizeObserver(schedulePublish);
    const syncObserved = () => {
      const nextNodes = new Set<Element>(
        Array.from(root.querySelectorAll(".kite-capsule, .kite-popover")),
      );
      nextNodes.add(root);
      for (const el of observed) {
        if (!nextNodes.has(el)) {
          ro.unobserve(el);
          observed.delete(el);
        }
      }
      for (const el of nextNodes) {
        if (!observed.has(el)) {
          ro.observe(el);
          observed.add(el);
        }
      }
    };

    syncObserved();
    const mo = new MutationObserver(() => {
      syncObserved();
      schedulePublish();
    });
    mo.observe(root, { childList: true, subtree: true });

    const frame = window.requestAnimationFrame(publishHitRegions);
    const timer = window.setTimeout(publishHitRegions, 360);
    window.addEventListener("resize", publishHitRegions);
    return () => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      window.cancelAnimationFrame(frame);
      window.clearTimeout(timer);
      mo.disconnect();
      ro.disconnect();
      window.removeEventListener("resize", publishHitRegions);
    };
  }, [publishHitRegions]);

  const hh = String(now.getHours()).padStart(2, "0");
  const mm = String(now.getMinutes()).padStart(2, "0");
  const hm = `${hh}:${mm}`;
  const dateLabel = formatHeaderDate(now, resolvedLocale);

  const triggerWebSearch = () => {
    const q = query.trim();
    if (!q) return;
    if (onWebSearch) {
      onWebSearch(q);
    } else {
      window.open(
        `https://www.google.com/search?q=${encodeURIComponent(q)}`,
        "_blank",
        "noopener,noreferrer",
      );
    }
    setSearchFocused(false);
    inputRef.current?.blur();
  };

  const triggerLaunchApp = (app: LocalAppItem) => {
    if (onLaunchApp) {
      onLaunchApp(app);
    } else {
      console.info("[Kite Demo] Launch app:", app);
    }
    setSearchFocused(false);
    inputRef.current?.blur();
  };

  const handleInputKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    const itemCount = 1 + matchedApps.length;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActiveIndex((prev) => (prev + 1) % itemCount);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActiveIndex((prev) => (prev - 1 + itemCount) % itemCount);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (activeIndex > 0 && matchedApps[activeIndex - 1]) {
        triggerLaunchApp(matchedApps[activeIndex - 1]);
      } else {
        triggerWebSearch();
      }
    }
  };

  const handleLogoClick = () => {
    setSearchFocused(false);
    setActivePopover(null);
    setOverflowOpen(false);
    setSystemPopover(null);
    inputRef.current?.blur();
    onLogoClick?.();
  };

  const handleCapsuleMouseDown = (id: WidgetId, e: React.MouseEvent) => {
    if (e.button !== 0) return;
    const startX = e.clientX;
    const startY = e.clientY;
    let dragging = false;

    const resolveZoneFromTopbar = (ev: MouseEvent): "island" | "left" | "right" | null => {
      if (ev.clientY <= 86) return "island";
      const w = window.innerWidth || 1060;
      return ev.clientX < w / 2 ? "left" : "right";
    };

    const onMove = (ev: MouseEvent) => {
      if (!dragging && Math.hypot(ev.clientX - startX, ev.clientY - startY) >= DRAG_THRESHOLD) {
        dragging = true;
        startWidgetDrag(id, ev.clientX, ev.clientY, resolvedLocale);
      }
      if (dragging) {
        updateWidgetDrag(ev.clientX, ev.clientY, resolveZoneFromTopbar(ev));
      }
    };

    const onUp = (ev: MouseEvent) => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      if (dragging) {
        const zone = resolveZoneFromTopbar(ev);
        endWidgetDrag(zone);
      }
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const activeMeta = activePopover ? WIDGET_REGISTRY[activePopover] : null;
  const capsuleCount = visibleCapsules.length;
  const searchWidthClass = showTopDropZone
    ? "w-[122px] shrink-0"
    : capsuleCount === 0
      ? "flex-1 min-w-[200px] max-w-[480px]"
      : capsuleCount === 1
        ? "flex-1 min-w-[164px] max-w-[360px]"
        : capsuleCount === 2
          ? "flex-1 min-w-[136px] max-w-[280px]"
          : searchFocused
            ? "flex-1 min-w-[168px] max-w-[240px]"
            : "flex-1 min-w-[104px] max-w-[200px]";

  return (
    <div ref={rootRef} className="relative w-full select-none">
      {/* 顶部独立胶囊条 (68px) */}
      <div className="kite-capsule flex items-center justify-between gap-2.5 px-3">
        {/* 左侧：Logo + 分割线 + 随胶囊数量动态伸缩的搜索框 */}
        <div
          className={[
            "flex items-center gap-2 min-w-0",
            showTopDropZone ? "shrink-0" : "flex-1",
          ].join(" ")}
        >
          <button
            type="button"
            onClick={handleLogoClick}
            title={appVersion ? `${t("logo.homeTitle")} (v${appVersion})` : t("logo.homeTitle")}
            aria-label={t("logo.homeTitle")}
            className="kite-logo-btn"
          >
            <KiteLogo size={20} />
            {appVersion && <span className="kite-logo-version">v{appVersion}</span>}
          </button>
          <span aria-hidden className="kite-logo-divider" />

          <div className={["relative transition-all duration-200", searchWidthClass].join(" ")}>
            <div
              className={[
                "kite-search-slot flex items-center gap-1.5 h-[40px] px-2.5 w-full",
                searchFocused ? "kite-search-slot--focused" : "",
              ].join(" ")}
            >
              <Search
                className="w-[16px] h-[16px] shrink-0 transition-colors"
                style={{
                  color: searchFocused ? "var(--kite-accent)" : "var(--kite-text-muted)",
                }}
              />
              <input
                ref={inputRef}
                value={query}
                onChange={(e) => {
                  setQuery(e.target.value);
                  setActiveIndex(0);
                }}
                onFocus={() => {
                  setSearchFocused(true);
                  setActivePopover(null);
                  setOverflowOpen(false);
                  setSystemPopover(null);
                }}
                onKeyDown={handleInputKeyDown}
                placeholder={t("search.placeholder")}
                className="w-full min-w-0 bg-transparent border-none outline-none text-[13px]"
                style={{ color: "var(--kite-text-primary)" }}
              />
            </div>

            <AnimatePresence onExitComplete={publishHitRegions}>
              {showSearchDropdown && (
                <motion.div
                  key="search-dropdown"
                  initial={{ opacity: 0, y: -8, scale: 0.985 }}
                  animate={{ opacity: 1, y: 0, scale: 1 }}
                  exit={{ opacity: 0, y: -6, scale: 0.985 }}
                  transition={kiteSpring.popover}
                  className="kite-popover kite-search-popover absolute left-0 w-[340px] p-1.5 z-30"
                >
                  <button
                    type="button"
                    onMouseEnter={() => setActiveIndex(0)}
                    onClick={triggerWebSearch}
                    className="w-full flex items-center justify-between gap-2 px-3 py-2.5 rounded-[var(--kite-radius-item)] text-left transition-colors"
                    style={{
                      background:
                        activeIndex === 0 ? "var(--kite-surface-hover)" : "transparent",
                    }}
                  >
                    <span className="flex items-center gap-2.5 min-w-0">
                      <Search
                        className="w-4 h-4 shrink-0"
                        style={{ color: "var(--kite-accent)" }}
                      />
                      <span
                        className="text-[13px] truncate"
                        style={{ color: "var(--kite-text-primary)" }}
                      >
                        {t("search.webAction")} &ldquo;{query.trim()}&rdquo;
                      </span>
                    </span>
                    <span className="kite-keycap shrink-0 inline-flex items-center gap-1 px-2 py-[2px] rounded-[6px] text-[11px]">
                      <CornerDownLeft className="w-3 h-3" />
                      Enter
                    </span>
                  </button>

                  {matchedApps.map((app, idx) => {
                    const rowIndex = idx + 1;
                    return (
                      <button
                        key={app.id}
                        type="button"
                        onMouseEnter={() => setActiveIndex(rowIndex)}
                        onClick={() => triggerLaunchApp(app)}
                        className="mt-0.5 w-full flex items-center justify-between gap-2 px-3 py-2 rounded-[var(--kite-radius-item)] text-left transition-colors"
                        style={{
                          background:
                            activeIndex === rowIndex ? "var(--kite-surface-hover)" : "transparent",
                        }}
                      >
                        <span className="flex items-center gap-2.5 min-w-0">
                          {app.iconUrl ? (
                            <img
                              src={app.iconUrl}
                              alt=""
                              draggable={false}
                              className="w-4 h-4 rounded-[3px] shrink-0 object-contain"
                            />
                          ) : (
                            <Folder
                              className="w-4 h-4 shrink-0"
                              style={{ color: "var(--kite-text-secondary)" }}
                            />
                          )}
                          <span
                            className="text-[13px] truncate"
                            style={{ color: "var(--kite-text-primary)" }}
                          >
                            {t("search.appAction")} &ldquo;{app.name}&rdquo;
                          </span>
                        </span>
                        <span className="kite-keycap shrink-0 inline-flex items-center justify-center w-6 h-5 rounded-[6px]">
                          <CornerDownLeft className="w-3 h-3" />
                        </span>
                      </button>
                    );
                  })}
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        </div>

        {/* 中间：顶部灵动岛胶囊区（上限 6 颗）或拖拽投放热区（顶栏已满时不显示顶部热区） */}
        {showTopDropZone ? (
          <div
            className={[
              "kite-drop-zone kite-drop-zone--coral h-[44px] px-4 flex items-center justify-center gap-2 text-[12px] font-medium flex-1 min-w-0",
              drag.overZone === "island" ? "kite-drop-zone--active" : "",
            ].join(" ")}
            style={{ color: "var(--kite-danger)" }}
          >
            <ArrowUpFromLine className="w-4 h-4" />
            <span>{t("drag.dropTop")}</span>
          </div>
        ) : visibleCapsules.length > 0 || overflowCapsules.length > 0 ? (
          <div className="flex items-center justify-center gap-1 shrink-0">
            {visibleCapsules.map((inst) => (
              <div
                key={inst.id}
                ref={(el) => {
                  capsuleRefs.current[inst.id] = el;
                }}
                onAuxClick={(e) => {
                  if (e.button === 1) {
                    e.preventDefault();
                    hideWidget(inst.id);
                  }
                }}
              >
                <WidgetCapsuleView
                  id={inst.id}
                  active={activePopover === inst.id}
                  onMouseDown={(e) => handleCapsuleMouseDown(inst.id, e)}
                  onClick={() => {
                    setSearchFocused(false);
                    setOverflowOpen(false);
                    setSystemPopover(null);
                    if (activePopover === inst.id) {
                      setPopoverLeft(null);
                    } else {
                      setPopoverLeft(computePopoverLeft(inst.id));
                    }
                    togglePopover(inst.id);
                  }}
                />
              </div>
            ))}

            {overflowCapsules.length > 0 && (
              <div className="relative">
                <button
                  type="button"
                  onClick={() => {
                    setSearchFocused(false);
                    setActivePopover(null);
                    setSystemPopover(null);
                    setOverflowOpen((v) => !v);
                  }}
                  title={isEn ? `${overflowCapsules.length} more widgets` : `展开其余 ${overflowCapsules.length} 个组件`}
                  className={[
                    "kite-island-pill px-2.5",
                    overflowOpen ? "kite-island-pill--active" : "",
                  ].join(" ")}
                >
                  <span className="kite-tabular text-[12px] font-semibold">
                    ⋯ +{overflowCapsules.length}
                  </span>
                </button>
                <AnimatePresence onExitComplete={publishHitRegions}>
                  {overflowOpen && (
                    <motion.div
                      key="overflow-popover"
                      initial={{ opacity: 0, y: -8, scale: 0.96 }}
                      animate={{ opacity: 1, y: 0, scale: 1 }}
                      exit={{ opacity: 0, y: -6, scale: 0.96 }}
                      transition={kiteSpring.popover}
                      className="kite-popover absolute right-0 top-[46px] w-[196px] p-1.5 z-30"
                    >
                      {overflowCapsules.map((inst) => {
                        const meta = WIDGET_REGISTRY[inst.id];
                        return (
                          <button
                            key={inst.id}
                            type="button"
                            onClick={() => {
                              setOverflowOpen(false);
                              setActivePopover(inst.id);
                            }}
                            className="w-full flex items-center gap-2 px-2.5 py-2 rounded-[var(--kite-radius-item)] text-[12px] text-left hover:bg-[var(--kite-surface-hover)] transition-colors"
                            style={{ color: "var(--kite-text-primary)" }}
                          >
                            <span style={{ color: meta.accentVar }}>
                              <WidgetGlyph id={inst.id} className="w-4 h-4" />
                            </span>
                            <span className="truncate flex-1">
                              {isEn ? meta.nameEn : meta.name}
                            </span>
                          </button>
                        );
                      })}
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            )}
          </div>
        ) : null}

        {/* 右侧常驻系统功能区：电脑控制状态图标组 + 可点击展开日历的时钟 */}
        <div className="flex items-center gap-2 shrink-0 pl-1">
          <SystemStatusTrigger
            active={systemPopover === "controls"}
            onClick={() => {
              setSearchFocused(false);
              setActivePopover(null);
              setOverflowOpen(false);
              setSystemPopover((cur) => (cur === "controls" ? null : "controls"));
            }}
          />

          <button
            type="button"
            data-popover-trigger="calendar"
            onClick={() => {
              setSearchFocused(false);
              setActivePopover(null);
              setOverflowOpen(false);
              setSystemPopover((cur) => (cur === "calendar" ? null : "calendar"));
            }}
            aria-expanded={systemPopover === "calendar"}
            title={(() => {
              const todayKey = formatDateKey(now);
              const evCount = calendar.events.filter(
                (e) => doesEventOccurOnDate(e, todayKey) && !isEventDoneOnDate(e, todayKey),
              ).length;
              const tdCount = todos.filter((t) => t.dateKey === todayKey && !t.done).length;
              return isEn
                ? `Calendar (${evCount} events, ${tdCount} tasks today)`
                : `点击展开日历与待办（今日 ${evCount} 日程 / ${tdCount} 待办）`;
            })()}
            className={[
              "flex flex-col items-end leading-tight shrink-0 px-2 py-1 rounded-[12px] transition-colors cursor-pointer",
              systemPopover === "calendar"
                ? "bg-[var(--kite-surface-hover)]"
                : "hover:bg-[var(--kite-surface-hover)]",
            ].join(" ")}
          >
            <span
              className="kite-tabular text-[20px] font-semibold tracking-tight leading-none"
              style={{ color: "var(--kite-text-primary)" }}
            >
              {hm}
            </span>
            <span
              className="mt-1 inline-flex items-center gap-1 text-[11px] font-normal tracking-wide whitespace-nowrap"
              style={{ color: "var(--kite-text-secondary)" }}
            >
              <span>{dateLabel}</span>
              {calendar.events.some((e) => {
                const tk = formatDateKey(now);
                return doesEventOccurOnDate(e, tk) && !isEventDoneOnDate(e, tk);
              }) && (
                <span
                  className="w-1.5 h-1.5 rounded-full shrink-0"
                  style={{ background: "var(--kite-w-calendar)" }}
                />
              )}
              {todos.some((t) => t.dateKey === formatDateKey(now) && !t.done) && (
                <span
                  className="w-1.5 h-1.5 rounded-full shrink-0"
                  style={{ background: "var(--kite-w-todo)" }}
                />
              )}
            </span>
          </button>
        </div>
      </div>

      {/* 顶部右侧常驻系统浮层：电脑控制中心 / 日历 */}
      <AnimatePresence onExitComplete={publishHitRegions}>
        {systemPopover && (
          <motion.div
            key={`system-popover-${systemPopover}`}
            initial={{ opacity: 0, y: -10, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -8, scale: 0.96 }}
            transition={kiteSpring.popover}
            style={{
              right: 14,
              borderTop: `2px solid ${
                systemPopover === "calendar"
                  ? "var(--kite-w-calendar)"
                  : "var(--kite-w-controls)"
              }`,
            }}
            className={[
              "kite-popover absolute top-[78px] p-3.5 z-30 flex flex-col max-h-[calc(100vh-92px)] overflow-hidden",
              systemPopover === "calendar" ? "w-[364px]" : "w-[320px]",
            ].join(" ")}
          >
            <div className="flex items-center justify-between gap-2 mb-2 shrink-0">
              <div className="flex items-center gap-2 min-w-0">
                <span
                  style={{
                    color:
                      systemPopover === "calendar"
                        ? "var(--kite-w-calendar)"
                        : "var(--kite-w-controls)",
                  }}
                >
                  {systemPopover === "calendar" ? (
                    <CalendarDays className="w-4 h-4" />
                  ) : (
                    <SlidersHorizontal className="w-4 h-4" />
                  )}
                </span>
                <span
                  className="text-[13px] font-semibold truncate"
                  style={{ color: "var(--kite-text-primary)" }}
                >
                  {systemPopover === "calendar"
                    ? isEn
                      ? "Calendar & Tasks"
                      : "日历 · 日程与待办"
                    : isEn
                      ? "System Controls"
                      : "电脑快捷控制"}
                </span>
              </div>
              <button
                type="button"
                aria-label={isEn ? "Close" : "关闭"}
                onClick={() => setSystemPopover(null)}
                className="p-1 rounded hover:bg-[var(--kite-surface-hover)] cursor-pointer"
                style={{ color: "var(--kite-text-muted)" }}
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
            {systemPopover === "calendar" ? (
              <CalendarBody />
            ) : (
              <SystemControlsPanel onLayoutChange={publishHitRegions} />
            )}
          </motion.div>
        )}
      </AnimatePresence>

      {/* 顶栏灵动岛展开微卡（带 2px 语义色顶边） */}
      <AnimatePresence onExitComplete={publishHitRegions}>
        {activePopover && activeMeta && (
          <motion.div
            key={`popover-${activePopover}`}
            initial={{ opacity: 0, y: -10, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -8, scale: 0.96 }}
            transition={kiteSpring.popover}
            style={{
              left: popoverLeft ?? undefined,
              right: popoverLeft === null ? 14 : undefined,
              borderTop: `2px solid ${activeMeta.accentVar}`,
            }}
            className="kite-popover absolute top-[78px] w-[308px] p-3.5 z-20"
          >
            <div className="flex items-center justify-between gap-2 mb-2.5">
              <div className="flex items-center gap-2 min-w-0">
                <span style={{ color: activeMeta.accentVar }}>
                  <WidgetGlyph id={activePopover} className="w-4 h-4" />
                </span>
                <span
                  className="text-[13px] font-semibold truncate"
                  style={{ color: "var(--kite-text-primary)" }}
                >
                  {isEn ? activeMeta.nameEn : activeMeta.name}
                </span>
              </div>

              <div className="flex items-center gap-1 shrink-0">
                <button
                  type="button"
                  title={t("dock.toLeft")}
                  onClick={() => {
                    moveWidgetToDock(activePopover, "left");
                    setActivePopover(null);
                  }}
                  className="p-1 rounded hover:bg-[var(--kite-surface-hover)]"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  <PanelLeft className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  title={t("dock.toRight")}
                  onClick={() => {
                    moveWidgetToDock(activePopover, "right");
                    setActivePopover(null);
                  }}
                  className="p-1 rounded hover:bg-[var(--kite-surface-hover)]"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  <PanelRight className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  title={t("dock.hide")}
                  aria-label={t("dock.hide")}
                  onClick={() => hideWidget(activePopover)}
                  className="p-1 rounded hover:bg-[var(--kite-surface-hover)]"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            <WidgetBodyView id={activePopover} mode="popover" />
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
};
