import React from "react";
import { Anchor, ArrowUpFromLine } from "lucide-react";
import { createTranslator } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";
import { canDropToIsland, useWidgetLayoutStore } from "../stores/useWidgetLayoutStore";
import { WidgetGlyph } from "./widgets/WidgetGlyph";

export const DragDropOverlay: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const t = createTranslator(resolvedLocale);
  const { items, drag } = useWidgetLayoutStore();

  if (!drag.active) return null;

  const hasPointer = drag.pointerX > 0 || drag.pointerY > 0;
  const showTopZone = canDropToIsland(items, drag.widgetId);

  return (
    <div className="pointer-events-none absolute inset-0 z-[80]">
      {/* 顶部热区提示条（仅顶栏仍有空位或拖拽组件本就在顶栏时显示） */}
      {showTopZone && (
        <div
          className={[
            "kite-drop-zone kite-drop-zone--coral absolute left-2 right-2 top-1 h-11 flex items-center justify-center gap-2 text-[12px] font-medium",
            drag.overZone === "island" ? "kite-drop-zone--active" : "",
          ].join(" ")}
          style={{ color: "var(--kite-danger)" }}
        >
          <ArrowUpFromLine className="w-4 h-4" />
          <span>{t("drag.dropTop")}</span>
        </div>
      )}

      {/* 左侧大窗口投放热区 */}
      <div
        className={[
          "kite-drop-zone absolute left-2 top-14 bottom-2 w-[196px] flex flex-col items-center justify-center gap-2 text-center px-4",
          drag.overZone === "left" ? "kite-drop-zone--active" : "",
        ].join(" ")}
        style={{ color: "var(--kite-w-calendar)" }}
      >
        <Anchor className="w-5 h-5" />
        <span className="text-[12px] font-medium leading-snug">{t("drag.dropLeft")}</span>
      </div>

      {/* 右侧大窗口投放热区 */}
      <div
        className={[
          "kite-drop-zone absolute right-2 top-14 bottom-2 w-[196px] flex flex-col items-center justify-center gap-2 text-center px-4",
          drag.overZone === "right" ? "kite-drop-zone--active" : "",
        ].join(" ")}
        style={{ color: "var(--kite-w-calendar)" }}
      >
        <Anchor className="w-5 h-5" />
        <span className="text-[12px] font-medium leading-snug">{t("drag.dropRight")}</span>
      </div>

      {/* 光标跟手半透明预览胶囊 */}
      {hasPointer && drag.widgetId && (
        <div
          className="kite-widget-drag-preview"
          style={{
            left: drag.pointerX,
            top: drag.pointerY,
            background: drag.accentVar,
          }}
        >
          <WidgetGlyph id={drag.widgetId} className="w-4 h-4" />
          <span>{drag.label}</span>
        </div>
      )}
    </div>
  );
};
