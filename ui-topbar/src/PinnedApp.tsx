import { useCallback, useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ArrowDownToLine, Sparkles, TriangleAlert, X } from "lucide-react";
import { PinnedGrid } from "./components/PinnedGrid";
import { AllAppsList } from "./components/AllAppsList";
import { AppContextMenu, type AppMenuAction } from "./components/AppContextMenu";
import { DragDropOverlay } from "./components/DragDropOverlay";
import { PowerMenu, type PowerActionId } from "./components/PowerMenu";
import {
  SettingsModal,
  type KiteSettingsState,
  type UpdateReleaseInfo,
  type UpdateState,
} from "./components/SettingsModal";
import { ViewTabs } from "./components/ViewTabs";
import { WidgetDockColumn } from "./components/WidgetDockColumn";
import { WidgetLauncher } from "./components/WidgetLauncher";
import { WidgetLibraryModal } from "./components/WidgetLibraryModal";
import { createTranslator } from "./lib/i18n";
import {
  initSystemListeners,
  pushCurrentPrefsToHost,
  syncPrefsFromHost,
  usePrefsStore,
} from "./stores/usePrefsStore";
import {
  handleWidgetDataHostMessage,
  initWidgetDataStorageSync,
  setAvailableApps,
} from "./stores/useWidgetDataStore";
import {
  getDockedWidgets,
  handleWidgetLayoutHostMessage,
  initWidgetLayoutStorageSync,
  setLauncherOpen,
  toggleLauncherOpen,
  useWidgetLayoutStore,
} from "./stores/useWidgetLayoutStore";
import type { AppGroup, AppMenuTarget, PinnedApp, PinnedLayout, RightView } from "./types/pinned";
import type { WidgetId } from "./types/widgets";
import "./styles/kite-widgets.css";

/** 本地预览默认数据 */
const MOCK_LAYOUT: PinnedLayout = {
  groups: [
    {
      id: "dev",
      name: "开发工具",
      icon: "code",
      apps: [
        { id: "cursor", name: "Cursor", path: "cursor.exe" },
        { id: "vs2022", name: "Visual Studio", path: "devenv.exe" },
        { id: "dbx", name: "DBX", path: "dbx.exe" },
        { id: "antigravity", name: "Antigravity", path: "antigravity.exe" },
      ],
    },
    {
      id: "ai",
      name: "AI 助手",
      icon: "bot",
      apps: [
        { id: "gemini", name: "Gemini", path: "gemini.exe" },
        { id: "doubao", name: "豆包工作", path: "doubao.exe" },
      ],
    },
    {
      id: "daily",
      name: "日常与工具",
      icon: "grid",
      apps: [
        { id: "wechat", name: "微信", path: "WeChat.exe" },
        { id: "edge", name: "Edge", path: "msedge.exe" },
        { id: "ppt", name: "PowerPoint", path: "powerpnt.exe" },
      ],
    },
  ],
  loose: [
    { id: "clash", name: "Clash Verge", path: "clash-verge.exe" },
    { id: "localsend", name: "LocalSend", path: "localsend_app.exe" },
    { id: "orca", name: "Orca", path: "orca.exe" },
  ],
};

const MOCK_ALL_APPS: PinnedApp[] = [
  ...MOCK_LAYOUT.groups.flatMap((g) => g.apps),
  ...MOCK_LAYOUT.loose,
  { id: "docker", name: "Docker Desktop", path: "docker.exe" },
  { id: "postman", name: "Postman", path: "postman.exe" },
].map((a) => ({
  ...a,
  section: a.name[0].toUpperCase().match(/[A-Z]/) ? a.name[0].toUpperCase() : "#",
  sortKey: a.name.toLowerCase(),
  pinned: a.id !== "docker" && a.id !== "postman",
}));

function postToRust(payload: Record<string, unknown>) {
  window.chrome?.webview?.postMessage(payload);
}

const stripIcons = (apps: PinnedApp[]) => apps.map(({ id, name, path }) => ({ id, name, path }));

export default function PinnedAppEntry() {
  const { resolvedLocale } = usePrefsStore();
  const t = useMemo(() => createTranslator(resolvedLocale), [resolvedLocale]);

  const [layout, setLayout] = useState<PinnedLayout>(MOCK_LAYOUT);
  const [allApps, setAllApps] = useState<PinnedApp[]>(MOCK_ALL_APPS);
  const [view, setView] = useState<RightView>("pinned");
  const [adminMode, setAdminMode] = useState(false);
  const [confirmAdmin, setConfirmAdmin] = useState(false);
  const [menu, setMenu] = useState<AppMenuTarget | null>(null);
  const [powerMenu, setPowerMenu] = useState<{
    open: boolean;
    canSleep: boolean;
    canHibernate: boolean;
  }>({ open: false, canSleep: true, canHibernate: false });
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [kiteSettings, setKiteSettings] = useState<KiteSettingsState>({
    autoStart: true,
    replaceStartMenu: false,
    notifyToastEnabled: true,
    onboardingCompleted: true,
    version: "",
    error: null,
  });
  const [updateState, setUpdateState] = useState<UpdateState>({
    phase: "idle",
    currentVersion: "",
    skippedTag: "",
    downloaded: 0,
    total: 0,
    manual: false,
    error: null,
    release: null,
  });
  const [updateBannerDismissed, setUpdateBannerDismissed] = useState(false);
  const [appsReady, setAppsReady] = useState(true);
  const [highlightedWidget, setHighlightedWidget] = useState<WidgetId | null>(null);

  const { items: widgetItems } = useWidgetLayoutStore();
  const hasLeftDock = getDockedWidgets(widgetItems, "left").length > 0;
  const hasRightDock = getDockedWidgets(widgetItems, "right").length > 0;

  useEffect(() => {
    postToRust({
      type: "widget_dock_bounds",
      hasLeft: hasLeftDock,
      hasRight: hasRightDock,
    });
  }, [hasLeftDock, hasRightDock]);

  useEffect(() => {
    const onAnyPointerDown = () => {
      postToRust({ type: "dismiss_other_popovers" });
    };
    window.addEventListener("pointerdown", onAnyPointerDown, true);
    return () => window.removeEventListener("pointerdown", onAnyPointerDown, true);
  }, []);

  useEffect(() => {
    const cleanupPrefs = initSystemListeners();
    const cleanupLayout = initWidgetLayoutStorageSync();
    const cleanupData = initWidgetDataStorageSync();
    pushCurrentPrefsToHost();

    const webview = window.chrome?.webview;
    if (!webview) {
      return () => {
        cleanupPrefs();
        cleanupLayout();
        cleanupData();
      };
    }

    const handler = (ev: { data: unknown }) => {
      const msg = ev.data as Record<string, unknown> & {
        type?: string;
        groups?: AppGroup[];
        loose?: PinnedApp[];
        allApps?: PinnedApp[];
        appsReady?: boolean;
        theme?: string;
        resolvedTheme?: string;
        locale?: string;
        resolvedLocale?: string;
        canSleep?: boolean;
        canHibernate?: boolean;
      };
      if (msg?.type === "init_pinned_data") {
        setLayout({
          groups: Array.isArray(msg.groups) ? msg.groups : [],
          loose: Array.isArray(msg.loose) ? msg.loose : [],
        });
        if (Array.isArray(msg.allApps)) {
          setAllApps(msg.allApps);
          setAvailableApps(msg.allApps);
        }
        setAppsReady(msg.appsReady !== false);
      } else if (msg?.type === "sync_prefs") {
        syncPrefsFromHost(msg);
      } else if (msg?.type === "dismiss_popovers") {
        setMenu(null);
        setPowerMenu((p) => (p.open ? { ...p, open: false } : p));
        setSettingsOpen(false);
        setLauncherOpen(false);
        window.dispatchEvent(new CustomEvent("kite:close-popovers"));
      } else if (msg?.type === "toggle_settings_modal") {
        setMenu(null);
        setPowerMenu((p) => (p.open ? { ...p, open: false } : p));
        setLauncherOpen(false);
        setKiteSettings({
          autoStart: Boolean(msg.autoStart),
          replaceStartMenu: Boolean(msg.replaceStartMenu),
          notifyToastEnabled: msg.notifyToastEnabled !== false,
          onboardingCompleted: Boolean(msg.onboardingCompleted),
          version: typeof msg.version === "string" ? msg.version : "",
          displayDpi: typeof msg.displayDpi === "number" ? msg.displayDpi : undefined,
          displayScale: typeof msg.displayScale === "number" ? msg.displayScale : undefined,
          uiScale: typeof msg.uiScale === "number" ? msg.uiScale : 1,
          effectiveUiScale:
            typeof msg.effectiveUiScale === "number" ? msg.effectiveUiScale : undefined,
          error: typeof msg.error === "string" ? msg.error : null,
        });
        setSettingsOpen((v) => !v);
      } else if (msg?.type === "settings_state") {
        setKiteSettings({
          autoStart: Boolean(msg.autoStart),
          replaceStartMenu: Boolean(msg.replaceStartMenu),
          notifyToastEnabled: msg.notifyToastEnabled !== false,
          onboardingCompleted: Boolean(msg.onboardingCompleted),
          version: typeof msg.version === "string" ? msg.version : "",
          displayDpi: typeof msg.displayDpi === "number" ? msg.displayDpi : undefined,
          displayScale: typeof msg.displayScale === "number" ? msg.displayScale : undefined,
          uiScale: typeof msg.uiScale === "number" ? msg.uiScale : 1,
          effectiveUiScale:
            typeof msg.effectiveUiScale === "number" ? msg.effectiveUiScale : undefined,
          error: typeof msg.error === "string" ? msg.error : null,
        });
      } else if (msg?.type === "update_state") {
        const nextRelease =
          msg.release && typeof msg.release === "object"
            ? (msg.release as UpdateReleaseInfo)
            : null;
        setUpdateState({
          phase:
            typeof msg.phase === "string"
              ? (msg.phase as UpdateState["phase"])
              : "idle",
          currentVersion:
            typeof msg.currentVersion === "string" ? msg.currentVersion : "",
          skippedTag:
            typeof msg.skippedTag === "string" ? msg.skippedTag : "",
          downloaded: typeof msg.downloaded === "number" ? msg.downloaded : 0,
          total: typeof msg.total === "number" ? msg.total : 0,
          manual: Boolean(msg.manual),
          error: typeof msg.error === "string" ? msg.error : null,
          release: nextRelease,
        });
      } else if (msg?.type === "navigate_home") {
        setMenu(null);
        setPowerMenu((p) => (p.open ? { ...p, open: false } : p));
        setView("pinned");
        setLauncherOpen(false);
        window.dispatchEvent(new CustomEvent("kite:close-popovers"));
      } else if (msg?.type === "toggle_widget_launcher") {
        setPowerMenu((p) => (p.open ? { ...p, open: false } : p));
        toggleLauncherOpen();
      } else if (msg?.type === "close_widget_launcher") {
        setLauncherOpen(false);
      } else if (msg?.type === "toggle_power_menu") {
        setMenu(null);
        setLauncherOpen(false);
        setPowerMenu((p) => ({
          open: !p.open,
          canSleep: typeof msg.canSleep === "boolean" ? msg.canSleep : p.canSleep,
          canHibernate:
            typeof msg.canHibernate === "boolean" ? msg.canHibernate : p.canHibernate,
        }));
      } else if (msg?.type === "close_power_menu") {
        setPowerMenu((p) => (p.open ? { ...p, open: false } : p));
      } else if (msg?.type) {
        handleWidgetLayoutHostMessage(msg);
        handleWidgetDataHostMessage(msg);
      }
    };

    webview.addEventListener?.("message", handler);
    postToRust({ type: "pinned_ready" });
    return () => {
      cleanupPrefs();
      cleanupLayout();
      cleanupData();
      webview.removeEventListener?.("message", handler);
    };
  }, []);

  const scannedApps = useMemo(() => allApps.filter((a) => a.section !== undefined), [allApps]);

  const launch = useCallback((apps: PinnedApp[], admin: boolean) => {
    if (apps.length === 1) {
      postToRust({ type: "launch_app", id: apps[0].id, path: apps[0].path, admin });
    } else if (apps.length > 1) {
      postToRust({ type: "launch_apps", paths: apps.map((a) => a.path), admin });
    }
  }, []);

  const unpin = useCallback((apps: PinnedApp[]) => {
    const ids = new Set(apps.map((a) => a.id));
    setLayout((prev) => ({
      groups: prev.groups.map((g) => ({ ...g, apps: g.apps.filter((a) => !ids.has(a.id)) })),
      loose: prev.loose.filter((a) => !ids.has(a.id)),
    }));
    setAllApps((prev) => prev.map((a) => (ids.has(a.id) ? { ...a, pinned: false } : a)));
    postToRust({ type: "unpin_apps", ids: [...ids] });
  }, []);

  const pin = useCallback((apps: PinnedApp[]) => {
    const ids = new Set(apps.map((a) => a.id));
    setLayout((prev) => {
      const placed = new Set(
        [...prev.loose, ...prev.groups.flatMap((g) => g.apps)].map((a) => a.id),
      );
      const fresh = apps.filter((a) => !placed.has(a.id));
      return fresh.length === 0 ? prev : { ...prev, loose: [...prev.loose, ...fresh] };
    });
    setAllApps((prev) => prev.map((a) => (ids.has(a.id) ? { ...a, pinned: true } : a)));
    postToRust({ type: "pin_apps", apps: stripIcons(apps) });
  }, []);

  const switchView = (next: RightView) => {
    setMenu(null);
    setView(next);
    postToRust({ type: "switch_tab", tab: next === "all" ? "all_apps" : "pinned" });
  };

  const toggleAdmin = () => {
    if (adminMode) setAdminMode(false);
    else setConfirmAdmin(true);
  };

  const handleMenuAction = (action: AppMenuAction, target: AppMenuTarget) => {
    const { app } = target;
    switch (action) {
      case "launch":
        launch([app], adminMode);
        break;
      case "launch_admin":
        launch([app], true);
        break;
      case "unpin":
        unpin([app]);
        break;
      case "pin":
        pin([app]);
        break;
      case "open_location":
        postToRust({ type: "open_location", path: app.path });
        break;
    }
  };

  const header = (
    <ViewTabs view={view} adminMode={adminMode} onSwitch={switchView} onToggleAdmin={toggleAdmin} />
  );

  const handleHighlightDock = (id: WidgetId) => {
    setHighlightedWidget(id);
    window.setTimeout(() => {
      setHighlightedWidget((cur) => (cur === id ? null : cur));
    }, 1200);
  };

  return (
    <div
      className="relative w-full h-full p-1.5 bg-transparent flex items-stretch gap-3 overflow-hidden"
      onContextMenu={(e) => e.preventDefault()}
    >
      {/* 1. 左侧停靠大窗口（无组件时自动归 0） */}
      <WidgetDockColumn side="left" highlightedId={highlightedWidget} />

      {/* 2. 中间主应用区（撑满剩余宽度；组件快速启动胶囊挂载于此容器底部，与应用列表等宽） */}
      <div className="relative flex-1 min-w-0 h-full flex flex-col gap-1.5">
        <AnimatePresence>
          {kiteSettings.onboardingCompleted === false && (
            <motion.div
              key="kite-onboarding-bar"
              initial={{ opacity: 0, y: -6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.16 }}
              className="shrink-0 flex items-center justify-between gap-2.5 px-3 py-2 rounded-[11px] text-[11.5px]"
              style={{
                background: "var(--kite-row-bg)",
                border: "1px solid var(--kite-accent)",
                color: "var(--kite-text-secondary)",
              }}
            >
              <div className="flex items-center gap-2 min-w-0">
                <Sparkles
                  className="w-3.5 h-3.5 shrink-0"
                  style={{ color: "var(--kite-accent)" }}
                />
                <span className="truncate">
                  {resolvedLocale === "en" ? (
                    <>
                      Press <strong style={{ color: "var(--kite-text-primary)" }}>{kiteSettings.replaceStartMenu ? "Win" : "Win+S"}</strong> anytime or click the tray icon to toggle Kite
                      {kiteSettings.version ? ` · v${kiteSettings.version}` : ""}
                    </>
                  ) : (
                    <>
                      欢迎使用 Kite{kiteSettings.version ? ` v${kiteSettings.version}` : ""}：按{" "}
                      <strong style={{ color: "var(--kite-text-primary)" }}>
                        {kiteSettings.replaceStartMenu ? "Win 键" : "Win+S"}
                      </strong>{" "}
                      或单击/双击托盘图标随时唤起，也可在设置中替换开始菜单
                    </>
                  )}
                </span>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onClick={() => postToRust({ type: "widget_action", action: "settings_open_modal" })}
                  className="px-2 py-0.5 rounded-[6px] text-[11px] font-medium cursor-pointer"
                  style={{
                    background: "var(--kite-control-bg)",
                    color: "var(--kite-text-primary)",
                  }}
                >
                  {resolvedLocale === "en" ? "Settings" : "打开设置"}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setKiteSettings((prev) => ({ ...prev, onboardingCompleted: true }));
                    postToRust({ type: "widget_action", action: "settings_dismiss_onboarding" });
                  }}
                  className="px-2 py-0.5 rounded-[6px] text-[11px] font-medium text-white cursor-pointer"
                  style={{ background: "var(--kite-accent-solid)" }}
                >
                  {resolvedLocale === "en" ? "Got it" : "知道了"}
                </button>
                <button
                  type="button"
                  aria-label={resolvedLocale === "en" ? "Dismiss" : "关闭引导"}
                  onClick={() => {
                    setKiteSettings((prev) => ({ ...prev, onboardingCompleted: true }));
                    postToRust({ type: "widget_action", action: "settings_dismiss_onboarding" });
                  }}
                  className="p-0.5 rounded-[5px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <AnimatePresence>
          {updateState.release &&
            !updateBannerDismissed &&
            updateState.release.tag !== updateState.skippedTag &&
            (updateState.phase === "available" ||
              updateState.phase === "downloading" ||
              updateState.phase === "verifying" ||
              updateState.phase === "replacing") && (
              <motion.div
                key="kite-update-bar"
                initial={{ opacity: 0, y: -6 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -6 }}
                transition={{ duration: 0.16 }}
                className="shrink-0 flex items-center justify-between gap-2.5 px-3 py-1.5 rounded-[11px] text-[11.5px]"
                style={{
                  background: "var(--kite-row-bg)",
                  border: "1px solid var(--kite-accent)",
                  color: "var(--kite-text-secondary)",
                }}
              >
                <div className="flex items-center gap-2 min-w-0">
                  <ArrowDownToLine
                    className="w-3.5 h-3.5 shrink-0"
                    style={{ color: "var(--kite-accent)" }}
                  />
                  <span className="truncate">
                    {updateState.phase === "downloading" ? (
                      resolvedLocale === "en" ? (
                        <>Downloading {updateState.release.tag}...</>
                      ) : (
                        <>
                          正在下载 {updateState.release.tag}
                          {updateState.total > 0
                            ? ` · ${Math.min(100, Math.round((updateState.downloaded / updateState.total) * 100))}%`
                            : ""}
                        </>
                      )
                    ) : updateState.phase === "verifying" ? (
                      resolvedLocale === "en" ? "Verifying checksum..." : "正在校验 SHA256..."
                    ) : updateState.phase === "replacing" ? (
                      resolvedLocale === "en" ? "Restarting Kite..." : "校验通过，正在重启更新..."
                    ) : resolvedLocale === "en" ? (
                      <>
                        New version{" "}
                        <strong style={{ color: "var(--kite-text-primary)" }}>
                          {updateState.release.tag}
                        </strong>{" "}
                        available
                      </>
                    ) : (
                      <>
                        发现新版本{" "}
                        <strong style={{ color: "var(--kite-text-primary)" }}>
                          {updateState.release.tag}
                        </strong>
                        （同意后才会下载）
                      </>
                    )}
                  </span>
                </div>
                <div className="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    onClick={() => {
                      postToRust({ type: "widget_action", action: "settings_open_modal" });
                    }}
                    className="px-2 py-0.5 rounded-[6px] text-[11px] font-medium text-white cursor-pointer"
                    style={{ background: "var(--kite-accent-solid)" }}
                  >
                    {resolvedLocale === "en" ? "View update" : "查看更新"}
                  </button>
                  {updateState.phase === "available" && (
                    <button
                      type="button"
                      onClick={() =>
                        postToRust({
                          type: "widget_action",
                          action: "update_skip_version",
                          text: updateState.release!.tag,
                        })
                      }
                      className="px-1.5 py-0.5 rounded-[6px] text-[11px] cursor-pointer hover:bg-[var(--kite-surface-hover)]"
                      style={{ color: "var(--kite-text-muted)" }}
                    >
                      {resolvedLocale === "en" ? "Skip" : "跳过"}
                    </button>
                  )}
                  <button
                    type="button"
                    aria-label={resolvedLocale === "en" ? "Dismiss" : "暂不提示"}
                    onClick={() => setUpdateBannerDismissed(true)}
                    className="p-0.5 rounded-[5px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
                    style={{ color: "var(--kite-text-muted)" }}
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
              </motion.div>
            )}
        </AnimatePresence>

        <div className="relative flex-1 min-h-0">
        {view === "pinned" ? (
          <PinnedGrid
            layout={layout}
            allApps={allApps}
            header={header}
            onLaunchApps={(apps) => launch(apps, adminMode)}
            onSaveLayout={(next) => {
              setLayout(next);
              postToRust({
                type: "save_layout",
                groups: next.groups.map((g) => ({ ...g, apps: stripIcons(g.apps) })),
              });
            }}
            onUnpinApps={unpin}
            onOpenAppPicker={() => postToRust({ type: "rescan_apps" })}
            onTileContextMenu={(app, x, y) => setMenu({ app, pinned: true, x, y })}
          />
        ) : (
          <AllAppsList
            header={header}
            apps={scannedApps}
            ready={appsReady}
            onLaunch={(app) => launch([app], adminMode)}
            onTogglePin={(app) => (app.pinned ? unpin([app]) : pin([app]))}
            onContextMenu={(app, x, y) => setMenu({ app, pinned: !!app.pinned, x, y })}
          />
        )}

        {/* 底部横向组件快速启动收纳胶囊：位于应用列表下沿、底栏最小化应用上方 */}
        <WidgetLauncher onHighlightDock={handleHighlightDock} />
        </div>
      </div>

      {/* 3. 右侧停靠大窗口（无组件时自动归 0） */}
      <WidgetDockColumn side="right" highlightedId={highlightedWidget} />

      <DragDropOverlay />
      <WidgetLibraryModal />

      {menu && (
        <AppContextMenu
          target={menu}
          adminMode={adminMode}
          onAction={handleMenuAction}
          onClose={() => setMenu(null)}
        />
      )}

      <PowerMenu
        open={powerMenu.open}
        canSleep={powerMenu.canSleep}
        canHibernate={powerMenu.canHibernate}
        onAction={(action: PowerActionId) => postToRust({ type: "power_action", action })}
        onClose={() => setPowerMenu((p) => ({ ...p, open: false }))}
      />

      <SettingsModal
        open={settingsOpen}
        settings={kiteSettings}
        updateState={updateState}
        onToggleAutoStart={(enabled) =>
          postToRust({
            type: "widget_action",
            action: "settings_set_auto_start",
            value: enabled ? 1 : 0,
          })
        }
        onToggleReplaceStartMenu={(enabled) =>
          postToRust({
            type: "widget_action",
            action: "settings_set_replace_start_menu",
            value: enabled ? 1 : 0,
          })
        }
        onToggleNotifyToast={(enabled) =>
          postToRust({
            type: "widget_action",
            action: "settings_set_notify_toast",
            value: enabled ? 1 : 0,
          })
        }
        onChangeUiScale={(scale) => {
          setKiteSettings((prev) => ({ ...prev, uiScale: scale }));
          postToRust({
            type: "widget_action",
            action: "settings_set_ui_scale",
            value: scale,
          });
        }}
        onCheckUpdate={() =>
          postToRust({ type: "widget_action", action: "update_check" })
        }
        onDownloadUpdate={() =>
          postToRust({ type: "widget_action", action: "update_download_apply" })
        }
        onSkipUpdate={(tag) =>
          postToRust({
            type: "widget_action",
            action: "update_skip_version",
            text: tag,
          })
        }
        onOpenReleaseUrl={() =>
          postToRust({ type: "widget_action", action: "update_open_release" })
        }
        onClose={() => setSettingsOpen(false)}
      />

      <AnimatePresence>
        {confirmAdmin && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.14 }}
            className="absolute inset-0 z-[70] flex items-center justify-center rounded-[14px]"
            style={{ background: "var(--kite-overlay-bg)" }}
            onClick={() => setConfirmAdmin(false)}
          >
            <motion.div
              initial={{ opacity: 0, scale: 0.96, y: 6 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.96, y: 6 }}
              transition={{ duration: 0.15 }}
              onClick={(e) => e.stopPropagation()}
              className="kite-modal-card w-[340px] p-4"
            >
              <div
                className="flex items-center gap-2 text-[14px] font-medium"
                style={{ color: "var(--kite-danger-text)" }}
              >
                <TriangleAlert className="w-4 h-4 shrink-0" />
                {t("adminConfirm.title")}
              </div>
              <p
                className="mt-2.5 text-[12px] leading-relaxed"
                style={{ color: "var(--kite-text-secondary)" }}
              >
                {t("adminConfirm.desc1")}
              </p>
              <p
                className="mt-1.5 text-[12px] leading-relaxed"
                style={{ color: "var(--kite-danger-text)" }}
              >
                {t("adminConfirm.desc2")}
              </p>
              <div className="mt-4 flex items-center justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setConfirmAdmin(false)}
                  className="kite-btn-ghost px-3 py-1.5 text-[12px]"
                >
                  {t("toolbar.cancel")}
                </button>
                <button
                  type="button"
                  autoFocus
                  onClick={() => {
                    setAdminMode(true);
                    setConfirmAdmin(false);
                  }}
                  className="px-3 py-1.5 rounded-[var(--kite-radius-btn)] text-white text-[12px] font-medium transition-colors"
                  style={{ background: "var(--kite-danger-bg)" }}
                >
                  {t("adminConfirm.confirm")}
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
