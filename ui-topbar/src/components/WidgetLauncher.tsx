import React, { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { EyeOff, PanelLeft, PanelRight, Plus, Trash2 } from "lucide-react";
import { createTranslator } from "../lib/i18n";
import { kiteSpring } from "../lib/motion";
import { usePrefsStore } from "../stores/usePrefsStore";
import {
  canDropToIsland,
  endWidgetDrag,
  getEnabledWidgets,
  hideWidget,
  moveWidgetToDock,
  onLauncherWidgetClick,
  removeWidget,
  setLauncherOpen,
  setLibraryOpen,
  startWidgetDrag,
  updateWidgetDrag,
  useWidgetLayoutStore,
} from "../stores/useWidgetLayoutStore";
import { WIDGET_REGISTRY, type WidgetId } from "../types/widgets";
import { WidgetGlyph } from "./widgets/WidgetGlyph";

const DRAG_THRESHOLD = 6;

export function resolveDropZoneFromPoint(
  clientX: number,
  clientY: number,
  containerWidth: number,
  allowIsland = true,
): "island" | "left" | "right" | null {
  if (allowIsland && clientY < 16) return "island";
  if (clientX <= 220) return "left";
  if (clientX >= containerWidth - 220) return "right";
  return null;
}

export const WidgetLauncher: React.FC<{
  onHighlightDock?: (id: WidgetId) => void;
}> = ({ onHighlightDock }) => {
  const { resolvedLocale } = usePrefsStore();
  const t = createTranslator(resolvedLocale);
  const { items, drag, launcherOpen } = useWidgetLayoutStore();
  const enabled = getEnabledWidgets(items);
  const capsuleRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const [ctxMenu, setCtxMenu] = useState<{ id: WidgetId; x: number; y: number } | null>(null);

  useEffect(() => {
    if (!launcherOpen) {
      setCtxMenu(null);
      return;
    }
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (capsuleRef.current?.contains(target) || menuRef.current?.contains(target)) {
        return;
      }
      setCtxMenu(null);
      setLauncherOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (ctxMenu) {
          setCtxMenu(null);
        } else {
          setLauncherOpen(false);
        }
      }
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [launcherOpen, ctxMenu]);

  const handlePointerDown = (id: WidgetId, e: React.MouseEvent) => {
    if (e.button !== 0) return;
    setCtxMenu(null);
    const startX = e.clientX;
    const startY = e.clientY;
    let dragging = false;

    const allowIsland = canDropToIsland(items, id);
    const onMove = (ev: MouseEvent) => {
      const dx = ev.clientX - startX;
      const dy = ev.clientY - startY;
      if (!dragging && Math.hypot(dx, dy) >= DRAG_THRESHOLD) {
        dragging = true;
        startWidgetDrag(id, ev.clientX, ev.clientY, resolvedLocale);
      }
      if (dragging) {
        const w = window.innerWidth || 716;
        const zone = resolveDropZoneFromPoint(ev.clientX, ev.clientY, w, allowIsland);
        updateWidgetDrag(ev.clientX, ev.clientY, zone);
      }
    };

    const onUp = (ev: MouseEvent) => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      if (dragging) {
        const w = window.innerWidth || 716;
        const zone = resolveDropZoneFromPoint(ev.clientX, ev.clientY, w, allowIsland);
        endWidgetDrag(zone);
      } else {
        const targetDock = onLauncherWidgetClick(id);
        if (targetDock === "left" || targetDock === "right") {
          onHighlightDock?.(id);
        }
      }
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const ctxInst = ctxMenu ? items[ctxMenu.id] : null;
  const menuW = 168;
  const menuH = 154;
  const clampedX = ctxMenu
    ? Math.min(ctxMenu.x, Math.max(8, (window.innerWidth || 716) - menuW - 8))
    : 0;
  const clampedY = ctxMenu
    ? Math.min(ctxMenu.y, Math.max(8, (window.innerHeight || 568) - menuH - 8))
    : 0;

  return (
    <AnimatePresence>
      {launcherOpen && (
        <motion.div
          ref={capsuleRef}
          initial={{ opacity: 0, y: 12, scale: 0.98 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: 10, scale: 0.98 }}
          transition={kiteSpring.popover}
          onMouseDown={(e) => e.stopPropagation()}
          className="kite-widget-launcher absolute left-0 right-0 bottom-1 z-[65] select-none"
        >
          {/* 横向组件图标列表（与中间应用列表等宽，方便连续点击多个组件而不位移） */}
          <div className="flex-1 min-w-0 flex items-center gap-2.5 kite-launcher-scroll py-0.5 px-0.5">
            {enabled.map((inst) => {
              const meta = WIDGET_REGISTRY[inst.id];
              const isDraggingThis = drag.active && drag.widgetId === inst.id;
              const label = resolvedLocale === "en" ? meta.shortLabelEn : meta.shortLabel;
              const inIsland = inst.dock === "island";
              const inSide = inst.dock === "left" || inst.dock === "right";
              const isHidden = inst.dock === "hidden";

              return (
                <div
                  key={inst.id}
                  className="flex flex-col items-center gap-1 shrink-0 min-w-[56px]"
                >
                  <div
                    onMouseDown={(e) => handlePointerDown(inst.id, e)}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      setCtxMenu({ id: inst.id, x: e.clientX, y: e.clientY });
                    }}
                    title={resolvedLocale === "en" ? meta.nameEn : meta.name}
                    className="kite-widget-icon-btn"
                    style={{
                      background: meta.gradientVar,
                      opacity: isDraggingThis ? 0.28 : isHidden ? 0.52 : 1,
                      borderStyle: isDraggingThis ? "dashed" : undefined,
                    }}
                  >
                    {inSide && (
                      <span
                        className="kite-launcher-bar"
                        style={{ background: meta.accentVar }}
                        aria-hidden
                      />
                    )}
                    <WidgetGlyph id={inst.id} className="w-[20px] h-[20px]" />
                    {inIsland && (
                      <span
                        className="kite-launcher-dot"
                        style={{ background: meta.accentVar, color: meta.accentVar }}
                        aria-hidden
                      />
                    )}
                  </div>
                  <span
                    className="text-[11px] leading-none whitespace-nowrap"
                    style={{
                      color: isHidden ? "var(--kite-text-muted)" : "var(--kite-text-secondary)",
                    }}
                  >
                    {label}
                  </span>
                </div>
              );
            })}
          </div>

          {/* 竖分割线 + 添加按钮 */}
          <div className="kite-launcher-divider" />
          <div className="flex flex-col items-center gap-1 shrink-0">
            <button
              type="button"
              onClick={() => setLibraryOpen(true)}
              className="kite-widget-icon-btn kite-widget-icon-btn--add"
              title={t("library.title")}
            >
              <Plus className="w-5 h-5" />
            </button>
            <span className="text-[11px] leading-none" style={{ color: "var(--kite-text-muted)" }}>
              {t("launcher.add")}
            </span>
          </div>

          {ctxMenu && ctxInst && (
            <div
              ref={menuRef}
              onMouseDown={(e) => e.stopPropagation()}
              style={{ left: clampedX, top: clampedY, width: menuW }}
              className="kite-context-menu fixed z-[95] py-1 text-[12px]"
            >
              <button
                type="button"
                onClick={() => {
                  moveWidgetToDock(ctxMenu.id, "left");
                  onHighlightDock?.(ctxMenu.id);
                  setCtxMenu(null);
                }}
                className="w-full flex items-center gap-2 px-3 py-1.5 text-left hover:bg-[var(--kite-surface-hover)]"
                style={{
                  color:
                    ctxInst.dock === "left" ? "var(--kite-accent)" : "var(--kite-text-primary)",
                }}
              >
                <PanelLeft className="w-3.5 h-3.5 shrink-0" />
                <span className="truncate">{t("launcher.menu.toLeft")}</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  moveWidgetToDock(ctxMenu.id, "right");
                  onHighlightDock?.(ctxMenu.id);
                  setCtxMenu(null);
                }}
                className="w-full flex items-center gap-2 px-3 py-1.5 text-left hover:bg-[var(--kite-surface-hover)]"
                style={{
                  color:
                    ctxInst.dock === "right" ? "var(--kite-accent)" : "var(--kite-text-primary)",
                }}
              >
                <PanelRight className="w-3.5 h-3.5 shrink-0" />
                <span className="truncate">{t("launcher.menu.toRight")}</span>
              </button>
              {ctxInst.dock !== "hidden" && (
                <button
                  type="button"
                  onClick={() => {
                    hideWidget(ctxMenu.id);
                    setCtxMenu(null);
                  }}
                  className="w-full flex items-center gap-2 px-3 py-1.5 text-left hover:bg-[var(--kite-surface-hover)]"
                  style={{ color: "var(--kite-text-primary)" }}
                >
                  <EyeOff className="w-3.5 h-3.5 shrink-0" />
                  <span className="truncate">{t("launcher.menu.hide")}</span>
                </button>
              )}
              <div className="my-1 border-t" style={{ borderColor: "var(--kite-border-soft)" }} />
              <button
                type="button"
                onClick={() => {
                  removeWidget(ctxMenu.id);
                  setCtxMenu(null);
                }}
                className="w-full flex items-center gap-2 px-3 py-1.5 text-left hover:bg-[var(--kite-surface-hover)]"
                style={{ color: "var(--kite-danger-text)" }}
              >
                <Trash2 className="w-3.5 h-3.5 shrink-0" />
                <span className="truncate">{t("launcher.menu.remove")}</span>
              </button>
            </div>
          )}
        </motion.div>
      )}
    </AnimatePresence>
  );
};
