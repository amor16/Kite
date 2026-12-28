import React, { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, Globe, Monitor, Moon, Palette, Sun } from "lucide-react";
import { kiteSpring } from "../lib/motion";
import { createTranslator } from "../lib/i18n";
import { type LocaleMode, type ThemeMode, usePrefsStore } from "../stores/usePrefsStore";

const THEME_OPTIONS: {
  value: ThemeMode;
  Icon: React.FC<{ className?: string }>;
  labelKey:
    | "prefs.theme.dark"
    | "prefs.theme.light"
    | "prefs.theme.bauhaus"
    | "prefs.theme.system";
}[] = [
  { value: "dark", Icon: Moon, labelKey: "prefs.theme.dark" },
  { value: "light", Icon: Sun, labelKey: "prefs.theme.light" },
  { value: "bauhaus", Icon: Palette, labelKey: "prefs.theme.bauhaus" },
  { value: "system", Icon: Monitor, labelKey: "prefs.theme.system" },
];

const LANG_OPTIONS: {
  value: LocaleMode;
  labelKey: "prefs.lang.zh-CN" | "prefs.lang.en" | "prefs.lang.system";
}[] = [
  { value: "zh-CN", labelKey: "prefs.lang.zh-CN" },
  { value: "en", labelKey: "prefs.lang.en" },
  { value: "system", labelKey: "prefs.lang.system" },
];

export const ToolbarPrefsControls: React.FC = () => {
  const { theme, locale, resolvedLocale, setTheme, setLocale } = usePrefsStore();
  const t = useMemo(() => createTranslator(resolvedLocale), [resolvedLocale]);
  const [openMenu, setOpenMenu] = useState<"theme" | "lang" | null>(null);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onPointerDown = (e: MouseEvent) => {
      if (!wrapRef.current?.contains(e.target as Node)) setOpenMenu(null);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpenMenu(null);
    };
    const onClosePopovers = () => setOpenMenu(null);

    document.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("kite:close-popovers", onClosePopovers);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("kite:close-popovers", onClosePopovers);
    };
  }, []);

  const ActiveThemeIcon = THEME_OPTIONS.find((o) => o.value === theme)?.Icon ?? Moon;

  return (
    <div ref={wrapRef} className="relative flex items-center gap-2 shrink-0">
      {/* 竖向分割线：分隔“改内容”与“改外观” */}
      <span
        aria-hidden
        className="h-4 mx-0.5 shrink-0"
        style={{
          width: "var(--kite-border-width)",
          background: "var(--kite-border-soft)",
        }}
      />

      {/* 主题切换按钮 */}
      <button
        type="button"
        title={t("prefs.themeTitle")}
        aria-label={t("prefs.themeTitle")}
        onClick={() => setOpenMenu((m) => (m === "theme" ? null : "theme"))}
        className="kite-toolbar-btn flex items-center justify-center w-8 h-8 rounded-[var(--kite-radius-btn)] transition-colors"
        style={{
          background: openMenu === "theme" ? "var(--kite-accent-soft)" : "var(--kite-card-bg)",
          border: `var(--kite-border-width) solid ${openMenu === "theme" ? "var(--kite-accent-border)" : "var(--kite-border-color)"}`,
          color: openMenu === "theme" ? "var(--kite-accent)" : "var(--kite-text-secondary)",
        }}
      >
        <ActiveThemeIcon className="w-[16px] h-[16px]" />
      </button>

      {/* 语言切换按钮 */}
      <button
        type="button"
        title={t("prefs.langTitle")}
        aria-label={t("prefs.langTitle")}
        onClick={() => setOpenMenu((m) => (m === "lang" ? null : "lang"))}
        className="kite-toolbar-btn flex items-center justify-center w-8 h-8 rounded-[var(--kite-radius-btn)] transition-colors"
        style={{
          background: openMenu === "lang" ? "var(--kite-accent-soft)" : "var(--kite-card-bg)",
          border: `var(--kite-border-width) solid ${openMenu === "lang" ? "var(--kite-accent-border)" : "var(--kite-border-color)"}`,
          color: openMenu === "lang" ? "var(--kite-accent)" : "var(--kite-text-secondary)",
        }}
      >
        <Globe className="w-[16px] h-[16px]" />
      </button>

      {/* 外观色系下拉菜单（4项） */}
      <AnimatePresence>
        {openMenu === "theme" && (
          <motion.div
            key="theme-popover"
            initial={{ opacity: 0, y: -6, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -4, scale: 0.97 }}
            transition={kiteSpring.popover}
            style={{
              transformOrigin: "top right",
              background: "var(--kite-popover-bg)",
              border: "var(--kite-border-width) solid var(--kite-border-color)",
              boxShadow: "var(--kite-shadow-popover)",
              borderRadius: "var(--kite-radius-card)",
            }}
            className="kite-popover absolute right-0 top-[42px] w-[176px] p-1.5 z-40"
          >
            <div
              className="px-2.5 pt-1.5 pb-1 text-[11px] font-medium"
              style={{ color: "var(--kite-text-muted)" }}
            >
              {t("prefs.themeTitle")}
            </div>
            {THEME_OPTIONS.map(({ value, Icon, labelKey }) => {
              const selected = theme === value;
              return (
                <button
                  key={value}
                  type="button"
                  onClick={() => {
                    setTheme(value);
                    setOpenMenu(null);
                  }}
                  className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-[var(--kite-radius-item)] text-[13px] transition-colors"
                  style={{
                    background: selected ? "var(--kite-accent-soft)" : "transparent",
                    color: selected ? "var(--kite-text-primary)" : "var(--kite-text-secondary)",
                    fontWeight: selected ? 500 : 400,
                  }}
                >
                  <span className="flex items-center gap-2.5">
                    <Icon className="w-4 h-4 shrink-0" />
                    <span>{t(labelKey)}</span>
                  </span>
                  {selected && (
                    <Check className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--kite-accent)" }} />
                  )}
                </button>
              );
            })}
          </motion.div>
        )}
      </AnimatePresence>

      {/* 界面语言下拉菜单（3项） */}
      <AnimatePresence>
        {openMenu === "lang" && (
          <motion.div
            key="lang-popover"
            initial={{ opacity: 0, y: -6, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -4, scale: 0.97 }}
            transition={kiteSpring.popover}
            style={{
              transformOrigin: "top right",
              background: "var(--kite-popover-bg)",
              border: "var(--kite-border-width) solid var(--kite-border-color)",
              boxShadow: "var(--kite-shadow-popover)",
              borderRadius: "var(--kite-radius-card)",
            }}
            className="kite-popover absolute right-0 top-[42px] w-[164px] p-1.5 z-40"
          >
            <div
              className="px-2.5 pt-1.5 pb-1 text-[11px] font-medium"
              style={{ color: "var(--kite-text-muted)" }}
            >
              {t("prefs.langTitle")}
            </div>
            {LANG_OPTIONS.map(({ value, labelKey }) => {
              const selected = locale === value;
              return (
                <button
                  key={value}
                  type="button"
                  onClick={() => {
                    setLocale(value);
                    setOpenMenu(null);
                  }}
                  className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-[var(--kite-radius-item)] text-[13px] transition-colors"
                  style={{
                    background: selected ? "var(--kite-accent-soft)" : "transparent",
                    color: selected ? "var(--kite-text-primary)" : "var(--kite-text-secondary)",
                    fontWeight: selected ? 500 : 400,
                  }}
                >
                  <span>{t(labelKey)}</span>
                  {selected && (
                    <Check className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--kite-accent)" }} />
                  )}
                </button>
              );
            })}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
};
