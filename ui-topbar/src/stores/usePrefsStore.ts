import { useSyncExternalStore } from "react";

export type ThemeMode = "dark" | "light" | "bauhaus" | "system";
export type ResolvedTheme = "dark" | "light" | "bauhaus";

export type LocaleMode = "zh-CN" | "en" | "system";
export type ResolvedLocale = "zh-CN" | "en";

export type AppNameMode = "wrap" | "truncate";

const STORAGE_KEY = "kite.prefs.v1";

function detectSystemTheme(): "dark" | "light" {
  if (typeof window === "undefined" || !window.matchMedia) return "dark";
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

function detectSystemLocale(): ResolvedLocale {
  if (typeof navigator === "undefined") return "en";
  const preferred = navigator.languages?.[0] ?? navigator.language ?? "";
  return preferred.toLowerCase().startsWith("zh") ? "zh-CN" : "en";
}

export function resolveTheme(mode: ThemeMode): ResolvedTheme {
  return mode === "system" ? detectSystemTheme() : mode;
}

export function resolveLocale(mode: LocaleMode): ResolvedLocale {
  return mode === "system" ? detectSystemLocale() : mode;
}

function applyPrefsToDom(
  theme: ResolvedTheme,
  locale: ResolvedLocale,
  appNameMode: AppNameMode,
) {
  if (typeof document === "undefined") return;
  document.documentElement.dataset.theme = theme;
  document.documentElement.lang = locale;
  document.documentElement.dataset.appNameMode = appNameMode;
}

function notifyHost(payload: {
  theme: ThemeMode;
  resolvedTheme: ResolvedTheme;
  locale: LocaleMode;
  resolvedLocale: ResolvedLocale;
}) {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent("kite:prefs-change", { detail: payload }));
  window.chrome?.webview?.postMessage({
    type: "prefs_change",
    theme: payload.theme,
    resolvedTheme: payload.resolvedTheme,
    locale: payload.locale,
    resolvedLocale: payload.resolvedLocale,
  });
}

function loadSaved(): { theme: ThemeMode; locale: LocaleMode; appNameMode: AppNameMode } {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { theme: "dark", locale: "system", appNameMode: "wrap" };
    const parsed = JSON.parse(raw) as {
      theme?: string;
      locale?: string;
      appNameMode?: string;
    };
    return {
      theme: ["dark", "light", "bauhaus", "system"].includes(parsed.theme ?? "")
        ? (parsed.theme as ThemeMode)
        : "dark",
      locale: ["zh-CN", "en", "system"].includes(parsed.locale ?? "")
        ? (parsed.locale as LocaleMode)
        : "system",
      appNameMode: parsed.appNameMode === "truncate" ? "truncate" : "wrap",
    };
  } catch {
    return { theme: "dark", locale: "system", appNameMode: "wrap" };
  }
}

function savePrefs(theme: ThemeMode, locale: LocaleMode, appNameMode: AppNameMode) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ theme, locale, appNameMode }));
  } catch {
    // 忽略隐私模式或受限环境写入失败
  }
}

export interface PrefsSnapshot {
  theme: ThemeMode;
  resolvedTheme: ResolvedTheme;
  locale: LocaleMode;
  resolvedLocale: ResolvedLocale;
  appNameMode: AppNameMode;
}

const initial = loadSaved();
let state: PrefsSnapshot = {
  theme: initial.theme,
  resolvedTheme: resolveTheme(initial.theme),
  locale: initial.locale,
  resolvedLocale: resolveLocale(initial.locale),
  appNameMode: initial.appNameMode,
};
applyPrefsToDom(state.resolvedTheme, state.resolvedLocale, state.appNameMode);

const listeners = new Set<() => void>();

function emitChange() {
  for (const listener of listeners) {
    listener();
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function getSnapshot(): PrefsSnapshot {
  return state;
}

export function setTheme(mode: ThemeMode) {
  const resolvedTheme = resolveTheme(mode);
  state = {
    ...state,
    theme: mode,
    resolvedTheme,
  };
  applyPrefsToDom(state.resolvedTheme, state.resolvedLocale, state.appNameMode);
  savePrefs(state.theme, state.locale, state.appNameMode);
  notifyHost(state);
  emitChange();
}

export function setLocale(mode: LocaleMode) {
  const resolvedLocale = resolveLocale(mode);
  state = {
    ...state,
    locale: mode,
    resolvedLocale,
  };
  applyPrefsToDom(state.resolvedTheme, state.resolvedLocale, state.appNameMode);
  savePrefs(state.theme, state.locale, state.appNameMode);
  notifyHost(state);
  emitChange();
}

export function setAppNameMode(mode: AppNameMode) {
  if (state.appNameMode === mode) return;
  state = {
    ...state,
    appNameMode: mode,
  };
  applyPrefsToDom(state.resolvedTheme, state.resolvedLocale, state.appNameMode);
  savePrefs(state.theme, state.locale, state.appNameMode);
  emitChange();
}

export function syncPrefsFromHost(payload: {
  theme?: string;
  resolvedTheme?: string;
  locale?: string;
  resolvedLocale?: string;
}) {
  const nextTheme: ThemeMode = ["dark", "light", "bauhaus", "system"].includes(payload.theme ?? "")
    ? (payload.theme as ThemeMode)
    : state.theme;
  const nextLocale: LocaleMode = ["zh-CN", "en", "system"].includes(payload.locale ?? "")
    ? (payload.locale as LocaleMode)
    : state.locale;
  const nextResolvedTheme: ResolvedTheme = ["dark", "light", "bauhaus"].includes(
    payload.resolvedTheme ?? "",
  )
    ? (payload.resolvedTheme as ResolvedTheme)
    : resolveTheme(nextTheme);
  const nextResolvedLocale: ResolvedLocale = ["zh-CN", "en"].includes(payload.resolvedLocale ?? "")
    ? (payload.resolvedLocale as ResolvedLocale)
    : resolveLocale(nextLocale);

  if (
    nextTheme === state.theme &&
    nextResolvedTheme === state.resolvedTheme &&
    nextLocale === state.locale &&
    nextResolvedLocale === state.resolvedLocale
  ) {
    return;
  }

  state = {
    theme: nextTheme,
    resolvedTheme: nextResolvedTheme,
    locale: nextLocale,
    resolvedLocale: nextResolvedLocale,
    appNameMode: state.appNameMode,
  };
  applyPrefsToDom(state.resolvedTheme, state.resolvedLocale, state.appNameMode);
  savePrefs(state.theme, state.locale, state.appNameMode);
  emitChange();
}

export function pushCurrentPrefsToHost() {
  notifyHost(state);
}

export function initSystemListeners(): () => void {
  if (typeof window === "undefined") return () => {};
  const mq = window.matchMedia("(prefers-color-scheme: dark)");

  const onThemeChange = () => {
    if (state.theme !== "system") return;
    const next = resolveTheme("system");
    if (next === state.resolvedTheme) return;
    state = { ...state, resolvedTheme: next };
    applyPrefsToDom(state.resolvedTheme, state.resolvedLocale, state.appNameMode);
    notifyHost(state);
    emitChange();
  };

  const onLangChange = () => {
    if (state.locale !== "system") return;
    const next = resolveLocale("system");
    if (next === state.resolvedLocale) return;
    state = { ...state, resolvedLocale: next };
    applyPrefsToDom(state.resolvedTheme, state.resolvedLocale, state.appNameMode);
    notifyHost(state);
    emitChange();
  };

  const onStorage = (e: StorageEvent) => {
    if (e.key !== STORAGE_KEY || !e.newValue) return;
    try {
      const parsed = JSON.parse(e.newValue) as {
        theme?: string;
        locale?: string;
        appNameMode?: string;
      };
      if (parsed.appNameMode === "wrap" || parsed.appNameMode === "truncate") {
        if (parsed.appNameMode !== state.appNameMode) {
          state = { ...state, appNameMode: parsed.appNameMode };
          applyPrefsToDom(state.resolvedTheme, state.resolvedLocale, state.appNameMode);
          emitChange();
        }
      }
      syncPrefsFromHost({ theme: parsed.theme, locale: parsed.locale });
    } catch {
      // 忽略无效存储值
    }
  };

  mq.addEventListener("change", onThemeChange);
  window.addEventListener("languagechange", onLangChange);
  window.addEventListener("storage", onStorage);
  return () => {
    mq.removeEventListener("change", onThemeChange);
    window.removeEventListener("languagechange", onLangChange);
    window.removeEventListener("storage", onStorage);
  };
}

export function usePrefsStore() {
  const snap = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
  return {
    ...snap,
    setTheme,
    setLocale,
    setAppNameMode,
    initSystemListeners,
    syncFromHost: syncPrefsFromHost,
  };
}
