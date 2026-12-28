import React from "react";
import { GripVertical, X } from "lucide-react";
import { createTranslator } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";
import {
  canDropToIsland,
  endWidgetDrag,
  getDockedWidgets,
  hideWidget,
  startWidgetDrag,
  updateWidgetDrag,
  useWidgetLayoutStore,
} from "../stores/useWidgetLayoutStore";
import { WIDGET_REGISTRY, type WidgetId } from "../types/widgets";
import { resolveDropZoneFromPoint } from "./WidgetLauncher";
import { WidgetBodyView } from "./widgets/WidgetRenderer";

const DRAG_THRESHOLD = 6;

export const WidgetDockColumn: React.FC<{
  side: "left" | "right";
  highlightedId?: WidgetId | null;
}> = ({ side, highlightedId }) => {
  const { resolvedLocale } = usePrefsStore();
  const t = createTranslator(resolvedLocale);
  const { items } = useWidgetLayoutStore();
  const widgets = getDockedWidgets(items, side);

  if (widgets.length === 0) {
    return null;
  }

  const handleGripDown = (id: WidgetId, e: React.MouseEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const startX = e.clientX;
    const startY = e.clientY;
    let dragging = false;

    const allowIsland = canDropToIsland(items, id);
    const onMove = (ev: MouseEvent) => {
      if (!dragging && Math.hypot(ev.clientX - startX, ev.clientY - startY) >= DRAG_THRESHOLD) {
        dragging = true;
        startWidgetDrag(id, ev.clientX, ev.clientY, resolvedLocale);
      }
      if (dragging) {
        const zone = resolveDropZoneFromPoint(
          ev.clientX,
          ev.clientY,
          window.innerWidth || 1036,
          allowIsland,
        );
        updateWidgetDrag(ev.clientX, ev.clientY, zone);
      }
    };

    const onUp = (ev: MouseEvent) => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      if (dragging) {
        const zone = resolveDropZoneFromPoint(
          ev.clientX,
          ev.clientY,
          window.innerWidth || 1036,
          allowIsland,
        );
        endWidgetDrag(zone);
      }
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  return (
    <section className="kite-dock-column overflow-y-auto kite-pinned-scroll">
      {widgets.map((inst, idx) => {
        const meta = WIDGET_REGISTRY[inst.id];
        const title = resolvedLocale === "en" ? meta.nameEn : meta.name;
        const isHighlight = highlightedId === inst.id;
        const indexNo = String(idx + 1).padStart(2, "0");

        return (
          <div
            key={inst.id}
            className="kite-dock-card shrink-0"
            style={{
              borderColor: isHighlight ? meta.accentVar : undefined,
              boxShadow: isHighlight ? `0 0 0 1px ${meta.accentVar}` : undefined,
            }}
          >
            <div className="flex items-center justify-between gap-2 mb-2.5">
              <div
                onMouseDown={(e) => handleGripDown(inst.id, e)}
                className="flex items-center gap-1.5 min-w-0 cursor-grab active:cursor-grabbing"
              >
                <GripVertical
                  className="w-3.5 h-3.5 shrink-0"
                  style={{ color: "var(--kite-text-muted)" }}
                />
                <span
                  className="text-[10px] font-medium kite-tabular shrink-0"
                  style={{
                    display: "var(--kite-show-bauhaus-index, none)",
                    color: "var(--kite-text-muted)",
                  }}
                >
                  {indexNo} //
                </span>
                <span
                  className="w-2 h-2 rounded-full shrink-0"
                  style={{ background: meta.accentVar }}
                />
                <span
                  className="text-[13px] font-semibold truncate"
                  style={{ color: "var(--kite-text-primary)" }}
                >
                  {title}
                </span>
              </div>

              <button
                type="button"
                title={t("dock.hide")}
                aria-label={t("dock.hide")}
                onClick={() => hideWidget(inst.id)}
                className="flex items-center justify-center w-[22px] h-[22px] rounded-[7px] hover:bg-[var(--kite-surface-hover)] transition-colors shrink-0"
                style={{ color: "var(--kite-text-muted)" }}
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>

            <WidgetBodyView id={inst.id} mode="panel" />
          </div>
        );
      })}
    </section>
  );
};
