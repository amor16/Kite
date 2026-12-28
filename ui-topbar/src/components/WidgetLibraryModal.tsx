import React from "react";
import { AnimatePresence, motion } from "motion/react";
import { LayoutGrid, X } from "lucide-react";
import { createTranslator } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";
import {
  setLibraryOpen,
  toggleWidgetEnabled,
  useWidgetLayoutStore,
} from "../stores/useWidgetLayoutStore";
import { ALL_WIDGET_IDS, WIDGET_REGISTRY } from "../types/widgets";
import { WidgetGlyph } from "./widgets/WidgetGlyph";

export const WidgetLibraryModal: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const t = createTranslator(resolvedLocale);
  const { libraryOpen, items } = useWidgetLayoutStore();
  const [filter, setFilter] = React.useState<"all" | "enabled" | "disabled">("all");
  const isEn = resolvedLocale === "en";

  const enabledCount = ALL_WIDGET_IDS.filter((id) => Boolean(items[id]?.enabled)).length;
  const disabledCount = ALL_WIDGET_IDS.length - enabledCount;
  const filteredIds = ALL_WIDGET_IDS.filter((id) => {
    const enabled = Boolean(items[id]?.enabled);
    if (filter === "enabled") return enabled;
    if (filter === "disabled") return !enabled;
    return true;
  });

  return (
    <AnimatePresence>
      {libraryOpen && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.14 }}
          className="absolute inset-0 z-[90] flex items-center justify-center p-4 rounded-[14px]"
          style={{ background: "var(--kite-overlay-bg)" }}
          onClick={() => setLibraryOpen(false)}
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.96, y: 8 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 8 }}
            transition={{ duration: 0.16 }}
            onClick={(e) => e.stopPropagation()}
            className="kite-library-modal w-[780px] max-w-full max-h-[520px] flex flex-col overflow-hidden"
          >
            {/* 头部 */}
            <div
              className="flex items-start justify-between gap-3 px-5 pt-4 pb-3 border-b"
              style={{ borderColor: "var(--kite-border-soft)" }}
            >
              <div className="flex items-center gap-3">
                <div
                  className="w-10 h-10 rounded-[11px] flex items-center justify-center shrink-0"
                  style={{
                    background: "var(--kite-control-bg)",
                    border: "var(--kite-border-width) solid var(--kite-border-color)",
                    color: "var(--kite-accent)",
                  }}
                >
                  <LayoutGrid className="w-5 h-5" />
                </div>
                <div>
                  <h2
                    className="text-[16px] font-semibold leading-tight"
                    style={{ color: "var(--kite-text-primary)" }}
                  >
                    {t("library.title")}
                  </h2>
                  <p className="mt-0.5 text-[12px]" style={{ color: "var(--kite-text-secondary)" }}>
                    {t("library.subtitle")}
                  </p>
                </div>
              </div>

              <button
                type="button"
                onClick={() => setLibraryOpen(false)}
                className="p-1.5 rounded-lg hover:bg-[var(--kite-surface-hover)]"
                style={{ color: "var(--kite-text-secondary)" }}
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            {/* 启用状态筛选 */}
            <div className="px-5 pt-3 pb-2 flex items-center justify-between gap-2">
              <span
                className="text-[12px] kite-tabular"
                style={{ color: "var(--kite-text-secondary)" }}
              >
                {isEn
                  ? `${enabledCount} / ${ALL_WIDGET_IDS.length} enabled`
                  : `已启用 ${enabledCount} / ${ALL_WIDGET_IDS.length}`}
              </span>

              <div className="kite-seg-wrap inline-flex items-center p-[2px] text-[11px] kite-tabular">
                {(
                  [
                    { key: "all", label: isEn ? `All ${ALL_WIDGET_IDS.length}` : `全部 ${ALL_WIDGET_IDS.length}` },
                    { key: "enabled", label: isEn ? `On ${enabledCount}` : `已启用 ${enabledCount}` },
                    { key: "disabled", label: isEn ? `Off ${disabledCount}` : `未启用 ${disabledCount}` },
                  ] as const
                ).map((tab) => {
                  const active = filter === tab.key;
                  return (
                    <button
                      key={tab.key}
                      type="button"
                      onClick={() => setFilter(tab.key)}
                      className={[
                        "px-2.5 py-1 rounded-[6px] transition-colors whitespace-nowrap",
                        active ? "kite-tab-active" : "",
                      ].join(" ")}
                      style={active ? undefined : { color: "var(--kite-text-secondary)" }}
                    >
                      {tab.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* 两列组件开关卡片（名称与位置标签分行展示，完整显示组件名） */}
            <div className="flex-1 overflow-y-auto kite-pinned-scroll px-5 py-2 grid grid-cols-2 gap-3 content-start">
              {filteredIds.map((id) => {
                const meta = WIDGET_REGISTRY[id];
                const inst = items[id];
                const enabled = Boolean(inst?.enabled);
                const name = isEn ? meta.nameEn : meta.name;
                const badge = isEn ? meta.badgeEn : meta.badge;
                const desc = isEn ? meta.descriptionEn : meta.description;

                return (
                  <div
                    key={id}
                    onClick={() => toggleWidgetEnabled(id)}
                    className="kite-card flex items-start gap-3 p-3.5 rounded-[13px] cursor-pointer transition-colors"
                    style={{
                      background: "var(--kite-card-bg)",
                      border: `var(--kite-border-width) solid ${
                        enabled ? "var(--kite-border-color)" : "var(--kite-border-soft)"
                      }`,
                      opacity: enabled ? 1 : 0.78,
                    }}
                  >
                    <div
                      className="w-10 h-10 rounded-[11px] flex items-center justify-center text-white shrink-0"
                      style={{ background: meta.gradientVar }}
                    >
                      <WidgetGlyph id={id} className="w-5 h-5" />
                    </div>

                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <span
                          className="text-[13.5px] font-semibold leading-snug whitespace-nowrap"
                          style={{ color: "var(--kite-text-primary)" }}
                        >
                          {name}
                        </span>

                        {/* 开关 */}
                        <span
                          className="relative inline-block w-8 h-[18px] rounded-full shrink-0 transition-colors"
                          style={{
                            background: enabled
                              ? "var(--kite-accent-solid)"
                              : "var(--kite-switch-off-bg)",
                          }}
                        >
                          <span
                            className="absolute top-[2px] w-[14px] h-[14px] rounded-full bg-white transition-transform"
                            style={{
                              left: "2px",
                              transform: enabled ? "translateX(14px)" : "translateX(0)",
                            }}
                          />
                        </span>
                      </div>

                      <div className="mt-1">
                        <span
                          className="inline-flex items-center px-1.5 py-[1px] rounded text-[10px] leading-tight"
                          style={{
                            background: "var(--kite-control-bg)",
                            color: "var(--kite-text-secondary)",
                          }}
                        >
                          {badge}
                        </span>
                      </div>

                      <p
                        className="mt-1.5 text-[11px] leading-snug line-clamp-2"
                        style={{ color: "var(--kite-text-muted)" }}
                      >
                        {desc}
                      </p>
                    </div>
                  </div>
                );
              })}
            </div>

            {/* 底部提示与完成按钮 */}
            <div
              className="flex items-center justify-between px-5 py-3 border-t"
              style={{ borderColor: "var(--kite-border-soft)" }}
            >
              <span className="text-[12px]" style={{ color: "var(--kite-text-muted)" }}>
                {t("library.tip")}
              </span>
              <button
                type="button"
                onClick={() => setLibraryOpen(false)}
                className="px-4 py-1.5 rounded-[var(--kite-radius-btn)] text-[13px] font-medium text-white transition-colors"
                style={{ background: "var(--kite-accent-solid)" }}
              >
                {t("library.done")}
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
