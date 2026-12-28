import React, { useMemo } from "react";
import { ShieldCheck } from "lucide-react";
import { createTranslator } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";
import type { RightView } from "../types/pinned";

export interface ViewTabsProps {
  view: RightView;
  adminMode: boolean;
  onSwitch: (view: RightView) => void;
  onToggleAdmin: () => void;
}

/** 固定分区 / 全部应用 切换，以及紧挨着的管理员模式开关 */
export const ViewTabs: React.FC<ViewTabsProps> = ({ view, adminMode, onSwitch, onToggleAdmin }) => {
  const { resolvedLocale } = usePrefsStore();
  const t = useMemo(() => createTranslator(resolvedLocale), [resolvedLocale]);

  const tab = (key: RightView, label: string) => {
    const active = view === key;
    return (
      <button
        type="button"
        onClick={() => onSwitch(key)}
        className={[
          "px-3 py-1 rounded-[7px] transition-colors whitespace-nowrap",
          active ? "kite-tab-active" : "",
        ].join(" ")}
        style={
          active
            ? undefined
            : {
                color: "var(--kite-text-secondary)",
              }
        }
      >
        {label}
      </button>
    );
  };

  return (
    <div className="flex items-center gap-2 shrink-0">
      <div className="kite-seg-wrap inline-flex items-center p-[3px] text-[13px]">
        {tab("pinned", t("toolbar.pinned"))}
        {tab("all", t("toolbar.allApps"))}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={adminMode}
        title={adminMode ? t("toolbar.adminOnTitle") : t("toolbar.adminOffTitle")}
        onClick={onToggleAdmin}
        className={["kite-admin-toggle", adminMode ? "kite-admin-toggle--on" : ""].join(" ")}
      >
        <ShieldCheck className="w-3.5 h-3.5 shrink-0" />
        <span className="whitespace-nowrap">{t("toolbar.adminMode")}</span>
        <span className="kite-admin-knob shrink-0" aria-hidden />
      </button>
    </div>
  );
};
