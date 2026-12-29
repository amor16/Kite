import { useEffect, useState } from "react";
import { TopCapsuleBar, type LocalAppItem } from "./components/TopCapsuleBar";
import {
  initSystemListeners,
  pushCurrentPrefsToHost,
  syncPrefsFromHost,
} from "./stores/usePrefsStore";
import {
  handleWidgetDataHostMessage,
  initWidgetDataStorageSync,
  setAvailableApps,
} from "./stores/useWidgetDataStore";
import {
  handleWidgetLayoutHostMessage,
  initWidgetLayoutStorageSync,
} from "./stores/useWidgetLayoutStore";
import "./styles/kite-widgets.css";

function postToRust(payload: Record<string, unknown>): boolean {
  if (window.chrome?.webview?.postMessage) {
    window.chrome.webview.postMessage(payload);
    return true;
  }
  return false;
}

export default function App() {
  const [localApps, setLocalApps] = useState<LocalAppItem[]>([]);
  const [appVersion, setAppVersion] = useState<string>("");

  useEffect(() => {
    const cleanup = initSystemListeners();
    const cleanupLayout = initWidgetLayoutStorageSync();
    const cleanupData = initWidgetDataStorageSync();
    pushCurrentPrefsToHost();

    const webview = window.chrome?.webview;
    if (!webview?.addEventListener) {
      return () => {
        cleanup();
        cleanupLayout();
        cleanupData();
      };
    }

    const onMessage = (ev: { data: unknown }) => {
      const msg = ev.data as Record<string, unknown> & {
        type?: string;
        theme?: string;
        resolvedTheme?: string;
        locale?: string;
        resolvedLocale?: string;
      };
      if (msg?.type === "sync_prefs") {
        syncPrefsFromHost(msg);
      } else if (msg?.type === "init_topbar_apps" && Array.isArray(msg.apps)) {
        const apps = msg.apps as LocalAppItem[];
        setLocalApps(apps);
        setAvailableApps(apps);
      } else if (msg?.type === "topbar_meta") {
        if (typeof msg.version === "string") {
          setAppVersion(msg.version);
        }
      } else if (msg?.type === "dismiss_popovers") {
        window.dispatchEvent(new CustomEvent("kite:dismiss-topbar-popovers"));
      } else if (msg?.type === "panel_visibility") {
        window.dispatchEvent(
          new CustomEvent("kite:panel-visibility", {
            detail: { visible: Boolean(msg.visible) },
          }),
        );
      } else if (msg?.type) {
        handleWidgetLayoutHostMessage(msg);
        handleWidgetDataHostMessage(msg);
      }
    };

    webview.addEventListener("message", onMessage);
    return () => {
      cleanup();
      cleanupLayout();
      cleanupData();
      webview.removeEventListener?.("message", onMessage);
    };
  }, []);

  const handleWebSearch = (query: string) => {
    const sent = postToRust({ type: "web_search", query });
    if (!sent) {
      window.open(
        `https://www.google.com/search?q=${encodeURIComponent(query)}`,
        "_blank",
        "noopener,noreferrer",
      );
    }
  };

  const handleLaunchApp = (app: LocalAppItem) => {
    const sent = postToRust({ type: "launch_app", id: app.id, path: app.path });
    if (!sent) {
      console.info("[WebView2 Dev Fallback] Launch:", app);
    }
  };

  const handleLogoClick = () => {
    postToRust({ type: "navigate_home" });
  };

  return (
    <div className="w-full h-full flex items-start justify-center pt-[12px] px-4 bg-transparent">
      <TopCapsuleBar
        onWebSearch={handleWebSearch}
        onLaunchApp={handleLaunchApp}
        onLogoClick={handleLogoClick}
        localApps={localApps}
        appVersion={appVersion}
      />
    </div>
  );
}
