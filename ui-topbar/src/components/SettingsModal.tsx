import React, { useEffect } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowDownToLine,
  Bell,
  CheckCircle2,
  Command,
  ExternalLink,
  Loader2,
  Power,
  RefreshCw,
  Settings,
  ShieldCheck,
  Type,
  X,
} from "lucide-react";
import { usePrefsStore } from "../stores/usePrefsStore";

export interface UpdateReleaseInfo {
  tag: string;
  version: string;
  name: string;
  body: string;
  htmlUrl: string;
  exeSize: number;
}

export interface UpdateState {
  phase:
    | "idle"
    | "checking"
    | "up_to_date"
    | "available"
    | "downloading"
    | "verifying"
    | "replacing"
    | "error";
  currentVersion: string;
  skippedTag: string;
  downloaded: number;
  total: number;
  manual: boolean;
  error: string | null;
  release: UpdateReleaseInfo | null;
}

export interface KiteSettingsState {
  autoStart: boolean;
  replaceStartMenu: boolean;
  notifyToastEnabled: boolean;
  onboardingCompleted?: boolean;
  version?: string;
  displayDpi?: number;
  displayScale?: number;
  uiScale?: number;
  effectiveUiScale?: number;
  error?: string | null;
}

export interface SettingsModalProps {
  open: boolean;
  settings: KiteSettingsState;
  updateState: UpdateState;
  onToggleAutoStart: (enabled: boolean) => void;
  onToggleReplaceStartMenu: (enabled: boolean) => void;
  onToggleNotifyToast: (enabled: boolean) => void;
  onChangeUiScale: (scale: number) => void;
  onCheckUpdate: () => void;
  onDownloadUpdate: () => void;
  onSkipUpdate: (tag: string) => void;
  onOpenReleaseUrl: () => void;
  onClose: () => void;
}

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** 安全渲染精简版 GitHub Release Markdown 行内格式（无 dangerouslySetInnerHTML） */
function renderInline(text: string): React.ReactNode[] {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g);
  return parts.map((part, idx) => {
    if (part.startsWith("**") && part.endsWith("**") && part.length > 4) {
      return (
        <strong key={idx} style={{ color: "var(--kite-text-primary)" }}>
          {part.slice(2, -2)}
        </strong>
      );
    }
    if (part.startsWith("`") && part.endsWith("`") && part.length > 2) {
      return (
        <code
          key={idx}
          className="px-1 py-0.2 rounded text-[10px] font-mono"
          style={{ background: "var(--kite-control-bg)" }}
        >
          {part.slice(1, -1)}
        </code>
      );
    }
    return <React.Fragment key={idx}>{part}</React.Fragment>;
  });
}

function ReleaseNotesView({ body, isEn }: { body: string; isEn: boolean }) {
  const lines = body
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0 && !/^\*\*Full Changelog\*\*/i.test(l) && !/^Full Changelog:/i.test(l));

  if (lines.length === 0) {
    return (
      <div className="text-[11px] opacity-80" style={{ color: "var(--kite-text-secondary)" }}>
        {isEn
          ? "Bug fixes and stability improvements."
          : "包含问题修复与体验稳定性提升。"}
      </div>
    );
  }

  return (
    <div className="space-y-1 text-[11px] leading-relaxed" style={{ color: "var(--kite-text-secondary)" }}>
      {lines.slice(0, 60).map((line, i) => {
        if (/^#{1,3}\s+/.test(line)) {
          return (
            <div
              key={i}
              className="text-[11px] font-semibold pt-1 first:pt-0"
              style={{ color: "var(--kite-text-primary)" }}
            >
              {line.replace(/^#{1,3}\s+/, "")}
            </div>
          );
        }
        if (/^[-*+]\s+/.test(line)) {
          return (
            <div key={i} className="flex items-start gap-1.5 pl-0.5">
              <span className="mt-1.5 w-1 h-1 rounded-full shrink-0" style={{ background: "var(--kite-accent)" }} />
              <span className="min-w-0 break-words">{renderInline(line.replace(/^[-*+]\s+/, ""))}</span>
            </div>
          );
        }
        return (
          <div key={i} className="break-words">
            {renderInline(line)}
          </div>
        );
      })}
    </div>
  );
}

const SwitchToggle: React.FC<{
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}> = ({ checked, onChange, label }) => (
  <button
    type="button"
    role="switch"
    aria-checked={checked}
    aria-label={label}
    onClick={() => onChange(!checked)}
    className="relative inline-flex items-center w-10 h-5 rounded-full transition-colors shrink-0 cursor-pointer"
    style={{
      background: checked ? "var(--kite-accent-solid)" : "var(--kite-control-bg)",
      border: "var(--kite-border-width) solid var(--kite-border-soft)",
    }}
  >
    <span
      className="inline-block w-3.5 h-3.5 rounded-full bg-white shadow transition-transform"
      style={{
        transform: checked ? "translateX(20px)" : "translateX(3px)",
      }}
    />
  </button>
);

export const SettingsModal: React.FC<SettingsModalProps> = ({
  open,
  settings,
  updateState,
  onToggleAutoStart,
  onToggleReplaceStartMenu,
  onToggleNotifyToast,
  onChangeUiScale,
  onCheckUpdate,
  onDownloadUpdate,
  onSkipUpdate,
  onOpenReleaseUrl,
  onClose,
}) => {
  const { resolvedLocale, appNameMode, setAppNameMode } = usePrefsStore();
  const isEn = resolvedLocale === "en";
  const detectedScale =
    settings.displayScale && settings.displayScale > 0
      ? settings.displayScale
      : typeof window !== "undefined"
        ? Math.round((window.devicePixelRatio || 1) * 100)
        : 100;
  const detectedDpi =
    settings.displayDpi && settings.displayDpi > 0
      ? settings.displayDpi
      : Math.round(detectedScale * 0.96);
  const targetScale =
    typeof settings.uiScale === "number" && Number.isFinite(settings.uiScale)
      ? Math.max(0.9, Math.min(1.5, settings.uiScale))
      : 1;
  const effectiveScale =
    typeof settings.effectiveUiScale === "number" && Number.isFinite(settings.effectiveUiScale)
      ? settings.effectiveUiScale
      : targetScale;
  const [draftScale, setDraftScale] = React.useState(targetScale);
  const commitTimerRef = React.useRef<number | null>(null);

  useEffect(() => {
    setDraftScale(targetScale);
  }, [targetScale, open]);

  useEffect(() => {
    return () => {
      if (commitTimerRef.current !== null) {
        window.clearTimeout(commitTimerRef.current);
      }
    };
  }, []);

  const scheduleCommitScale = (next: number, immediate = false) => {
    const clamped = Math.round(Math.max(0.9, Math.min(1.5, next)) * 20) / 20;
    setDraftScale(clamped);
    if (commitTimerRef.current !== null) {
      window.clearTimeout(commitTimerRef.current);
      commitTimerRef.current = null;
    }
    if (immediate) {
      onChangeUiScale(clamped);
    } else {
      commitTimerRef.current = window.setTimeout(() => {
        commitTimerRef.current = null;
        onChangeUiScale(clamped);
      }, 120);
    }
  };
  const isClampedByScreen = targetScale - effectiveScale > 0.03;
  const currentVersion = updateState.currentVersion || settings.version || "";
  const isBusyUpdate =
    updateState.phase === "checking" ||
    updateState.phase === "downloading" ||
    updateState.phase === "verifying" ||
    updateState.phase === "replacing";
  const dlPercent =
    updateState.total > 0
      ? Math.min(100, Math.round((updateState.downloaded / updateState.total) * 100))
      : 0;

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, onClose]);

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="settings-modal-overlay"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.14 }}
          className="absolute inset-0 z-[85] flex items-center justify-center rounded-[14px] p-4"
          style={{ background: "var(--kite-overlay-bg)" }}
          onClick={onClose}
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.96, y: 6 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 6 }}
            transition={{ duration: 0.16 }}
            onClick={(e) => e.stopPropagation()}
            className="kite-modal-card w-[440px] max-w-full max-h-[86vh] overflow-y-auto p-4 space-y-3"
          >
            {/* 头部 */}
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Settings className="w-4 h-4" style={{ color: "var(--kite-accent)" }} />
                <span
                  className="text-[14px] font-semibold"
                  style={{ color: "var(--kite-text-primary)" }}
                >
                  {isEn ? "Kite Settings" : "Kite 设置"}
                </span>
                {settings.version && (
                  <span
                    className="px-1.5 py-0.5 rounded-[6px] text-[10px] font-mono font-medium"
                    style={{
                      background: "var(--kite-control-bg)",
                      color: "var(--kite-text-muted)",
                      border: "var(--kite-border-width) solid var(--kite-border-soft)",
                    }}
                  >
                    v{settings.version}
                  </span>
                )}
              </div>
              <button
                type="button"
                aria-label={isEn ? "Close" : "关闭"}
                onClick={onClose}
                className="p-1 rounded-[7px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
                style={{ color: "var(--kite-text-muted)" }}
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            {settings.error && (
              <div
                className="px-3 py-2 rounded-[9px] text-[11.5px]"
                style={{
                  background: "rgba(239, 68, 68, 0.14)",
                  color: "var(--kite-danger-text)",
                }}
              >
                {settings.error}
              </div>
            )}

            {/* 设置项列表 */}
            <div className="space-y-2.5">
              {/* 1. 开机自动启动 */}
              <div
                className="flex items-center justify-between gap-3 px-3 py-2.5 rounded-[10px]"
                style={{
                  background: "var(--kite-row-bg)",
                  border: "var(--kite-border-width) solid var(--kite-border-soft)",
                }}
              >
                <div className="flex items-start gap-2.5 min-w-0">
                  <Power
                    className="w-4 h-4 mt-0.5 shrink-0"
                    style={{ color: "var(--kite-w-todo)" }}
                  />
                  <div className="min-w-0">
                    <div
                      className="text-[12.5px] font-medium"
                      style={{ color: "var(--kite-text-primary)" }}
                    >
                      {isEn ? "Launch at Windows Startup" : "开机默认自动启动"}
                    </div>
                    <div
                      className="text-[11px] mt-0.5 leading-snug"
                      style={{ color: "var(--kite-text-muted)" }}
                    >
                      {isEn
                        ? "Register under current user Run key; turn off anytime to remove."
                        : "登录 Windows 后自动常驻后台（写入当前用户标准启动项，关闭即移除）。"}
                    </div>
                  </div>
                </div>
                <SwitchToggle
                  checked={settings.autoStart}
                  onChange={onToggleAutoStart}
                  label={isEn ? "Launch at startup" : "开机默认自动启动"}
                />
              </div>

              {/* 2. 替换系统开始菜单（方案 B） */}
              <div
                className="flex items-center justify-between gap-3 px-3 py-2.5 rounded-[10px]"
                style={{
                  background: "var(--kite-row-bg)",
                  border: settings.replaceStartMenu
                    ? "1px solid var(--kite-accent)"
                    : "var(--kite-border-width) solid var(--kite-border-soft)",
                }}
              >
                <div className="flex items-start gap-2.5 min-w-0">
                  <Command
                    className="w-4 h-4 mt-0.5 shrink-0"
                    style={{ color: "var(--kite-accent)" }}
                  />
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span
                        className="text-[12.5px] font-medium"
                        style={{ color: "var(--kite-text-primary)" }}
                      >
                        {isEn ? "Replace Windows Start Menu" : "替换系统开始菜单"}
                      </span>
                      {settings.replaceStartMenu && (
                        <span
                          className="px-1.5 py-0.2 rounded-full text-[9.5px] font-medium text-white"
                          style={{ background: "var(--kite-accent-solid)" }}
                        >
                          {isEn ? "Active" : "已接管"}
                        </span>
                      )}
                    </div>
                    <div
                      className="text-[11px] mt-0.5 leading-snug"
                      style={{ color: "var(--kite-text-muted)" }}
                    >
                      {isEn
                        ? "Tap Win key or click taskbar Start button to open Kite. Win+E/D/Tab/S stay untouched."
                        : "开启后单击 Win 键或点击任务栏「开始」图标直接弹出 Kite；Win+E / D / Tab / S 等组合键照常透传。"}
                    </div>
                  </div>
                </div>
                <SwitchToggle
                  checked={settings.replaceStartMenu}
                  onChange={onToggleReplaceStartMenu}
                  label={isEn ? "Replace Start Menu" : "替换系统开始菜单"}
                />
              </div>

              {/* 3. 消息弹窗提示 */}
              <div
                className="flex items-center justify-between gap-3 px-3 py-2.5 rounded-[10px]"
                style={{
                  background: "var(--kite-row-bg)",
                  border: "var(--kite-border-width) solid var(--kite-border-soft)",
                }}
              >
                <div className="flex items-start gap-2.5 min-w-0">
                  <Bell
                    className="w-4 h-4 mt-0.5 shrink-0"
                    style={{ color: "var(--kite-w-countdown)" }}
                  />
                  <div className="min-w-0">
                    <div
                      className="text-[12.5px] font-medium"
                      style={{ color: "var(--kite-text-primary)" }}
                    >
                      {isEn ? "Notification Popups" : "消息弹窗提示"}
                    </div>
                    <div
                      className="text-[11px] mt-0.5 leading-snug"
                      style={{ color: "var(--kite-text-muted)" }}
                    >
                      {isEn
                        ? "Show bottom toast for background app notifications. Auto-muted while Kite is open."
                        : "有后台应用新消息时在屏幕底部弹出通知；Kite 面板显示期间自动静默。"}
                    </div>
                  </div>
                </div>
                <SwitchToggle
                  checked={settings.notifyToastEnabled}
                  onChange={onToggleNotifyToast}
                  label={isEn ? "Notification popups" : "消息弹窗提示"}
                />
              </div>

              {/* 4. 应用名称显示 */}
              <div
                className="flex items-center justify-between gap-3 px-3 py-2.5 rounded-[10px]"
                style={{
                  background: "var(--kite-row-bg)",
                  border: "var(--kite-border-width) solid var(--kite-border-soft)",
                }}
              >
                <div className="flex items-start gap-2.5 min-w-0">
                  <Type
                    className="w-4 h-4 mt-0.5 shrink-0"
                    style={{ color: "var(--kite-w-music)" }}
                  />
                  <div className="min-w-0">
                    <div
                      className="text-[12.5px] font-medium"
                      style={{ color: "var(--kite-text-primary)" }}
                    >
                      {isEn ? "App Name Display" : "应用名称显示"}
                    </div>
                    <div
                      className="text-[11px] mt-0.5 leading-snug"
                      style={{ color: "var(--kite-text-muted)" }}
                    >
                      {isEn
                        ? "Choose full multi-line wrap or single-line ellipsis for app names."
                        : "控制磁贴与全部应用列表中长名称的展示方式（默认多行全称）。"}
                    </div>
                  </div>
                </div>
                <div
                  className="inline-flex items-center p-0.5 rounded-[8px] shrink-0"
                  role="radiogroup"
                  aria-label={isEn ? "App name display mode" : "应用名称显示模式"}
                  style={{
                    background: "var(--kite-control-bg)",
                    border: "var(--kite-border-width) solid var(--kite-border-soft)",
                  }}
                >
                  {(
                    [
                      { value: "wrap", label: isEn ? "Multi-line" : "多行全称" },
                      { value: "truncate", label: isEn ? "Single-line" : "单行缩略" },
                    ] as const
                  ).map((opt) => {
                    const active = appNameMode === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        role="radio"
                        aria-checked={active}
                        onClick={() => setAppNameMode(opt.value)}
                        className="px-2 py-1 rounded-[6px] text-[11px] font-medium transition-colors whitespace-nowrap cursor-pointer"
                        style={{
                          background: active ? "var(--kite-accent-solid)" : "transparent",
                          color: active ? "#ffffff" : "var(--kite-text-secondary)",
                        }}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>
              {/* 5. 界面与字体等比缩放滑动条（90% ~ 150%） */}
              <div
                className="px-3 py-2.5 rounded-[10px] space-y-2"
                style={{
                  background: "var(--kite-row-bg)",
                  border: "var(--kite-border-width) solid var(--kite-border-soft)",
                }}
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="flex items-start gap-2.5 min-w-0">
                    <Type
                      className="w-4 h-4 mt-0.5 shrink-0"
                      style={{ color: "var(--kite-accent)" }}
                    />
                    <div className="min-w-0">
                      <div
                        className="text-[12.5px] font-medium"
                        style={{ color: "var(--kite-text-primary)" }}
                      >
                        {isEn ? "UI & Font Scale" : "界面与字体缩放"}
                      </div>
                      <div
                        className="text-[11px] mt-0.5 leading-snug"
                        style={{ color: "var(--kite-text-muted)" }}
                      >
                        {isEn
                          ? `Scales text, icons & panels together. Follows Windows scaling (${detectedScale}% · DPI ${detectedDpi}).`
                          : `文字、图标与面板尺寸同步等比缩放；已自动适配系统缩放（${detectedScale}% · DPI ${detectedDpi}）。`}
                      </div>
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {Math.abs(draftScale - 1) > 0.01 && (
                      <button
                        type="button"
                        onClick={() => scheduleCommitScale(1, true)}
                        className="text-[10.5px] px-1.5 py-0.5 rounded-[5px] cursor-pointer hover:bg-[var(--kite-surface-hover)]"
                        style={{ color: "var(--kite-text-muted)" }}
                      >
                        {isEn ? "Reset" : "重置"}
                      </button>
                    )}
                    <span
                      className="text-[11px] font-mono px-1.5 py-0.5 rounded-[6px]"
                      style={{
                        background: "var(--kite-control-bg)",
                        color: "var(--kite-text-primary)",
                      }}
                    >
                      {Math.round(draftScale * 100)}%
                    </span>
                  </div>
                </div>

                <div className="space-y-1">
                  <input
                    type="range"
                    min={0.9}
                    max={1.5}
                    step={0.05}
                    value={draftScale}
                    aria-label={isEn ? "UI and font scale" : "界面与字体缩放"}
                    onChange={(e) => scheduleCommitScale(Number(e.target.value), false)}
                    onPointerUp={(e) =>
                      scheduleCommitScale(Number((e.target as HTMLInputElement).value), true)
                    }
                    onKeyUp={(e) =>
                      scheduleCommitScale(Number((e.target as HTMLInputElement).value), true)
                    }
                    className="w-full h-1.5 rounded-full cursor-pointer"
                    style={{ accentColor: "var(--kite-accent-solid)" }}
                  />
                  <div
                    className="flex items-center justify-between text-[10px] font-mono"
                    style={{ color: "var(--kite-text-muted)" }}
                  >
                    <span>90%</span>
                    <span>100%</span>
                    <span>125%</span>
                    <span>150%</span>
                  </div>
                </div>

                {isClampedByScreen && (
                  <div
                    className="text-[10.5px] leading-snug"
                    style={{ color: "var(--kite-badge-amber-text)" }}
                  >
                    {isEn
                      ? `Fit to current screen work area: displaying at ${Math.round(effectiveScale * 100)}%.`
                      : `为避免超出当前屏幕空间，当前实际按 ${Math.round(effectiveScale * 100)}% 显示。`}
                  </div>
                )}
              </div>
            </div>

            {/* 版本与更新（仅用户同意后才下载） */}
            <div
              className="px-3 py-2.5 rounded-[10px] space-y-2"
              style={{
                background: "var(--kite-row-bg)",
                border: updateState.release
                  ? "1px solid var(--kite-accent)"
                  : "var(--kite-border-width) solid var(--kite-border-soft)",
              }}
            >
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2 min-w-0">
                  <ArrowDownToLine
                    className="w-4 h-4 shrink-0"
                    style={{ color: "var(--kite-accent)" }}
                  />
                  <div className="min-w-0">
                    <div
                      className="text-[12.5px] font-medium flex items-center gap-1.5"
                      style={{ color: "var(--kite-text-primary)" }}
                    >
                      <span>{isEn ? "Software Update" : "版本与更新"}</span>
                      {updateState.release && (
                        <span
                          className="px-1.5 py-0.2 rounded-full text-[9.5px] font-medium text-white"
                          style={{ background: "var(--kite-accent-solid)" }}
                        >
                          {updateState.release.tag}
                        </span>
                      )}
                    </div>
                    <div className="text-[10.5px]" style={{ color: "var(--kite-text-muted)" }}>
                      {updateState.phase === "checking"
                        ? isEn
                          ? "Checking GitHub Releases..."
                          : "正在检查 GitHub 最新版本..."
                        : updateState.phase === "up_to_date"
                          ? isEn
                            ? `You're on the latest version (v${currentVersion})`
                            : `当前已是最新版本（v${currentVersion}）`
                          : updateState.release
                            ? isEn
                              ? `New version available · ${formatBytes(updateState.release.exeSize) || "kite.exe"}`
                              : `发现新版本 ${updateState.release.tag}${updateState.release.exeSize > 0 ? ` · ${formatBytes(updateState.release.exeSize)}` : ""}`
                            : isEn
                              ? `Current version v${currentVersion}`
                              : `当前版本 v${currentVersion}（仅在你同意后下载）`}
                    </div>
                  </div>
                </div>

                <button
                  type="button"
                  disabled={isBusyUpdate}
                  onClick={onCheckUpdate}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-[7px] text-[11px] font-medium shrink-0 cursor-pointer disabled:opacity-50"
                  style={{
                    background: "var(--kite-control-bg)",
                    color: "var(--kite-text-primary)",
                    border: "var(--kite-border-width) solid var(--kite-border-soft)",
                  }}
                >
                  {updateState.phase === "checking" ? (
                    <Loader2 className="w-3 h-3 animate-spin" />
                  ) : (
                    <RefreshCw className="w-3 h-3" />
                  )}
                  <span>{isEn ? "Check" : "检查更新"}</span>
                </button>
              </div>

              {updateState.release && (
                <div
                  className="p-2.5 rounded-[8px] max-h-[128px] overflow-y-auto"
                  style={{
                    background: "var(--kite-control-bg)",
                    border: "var(--kite-border-width) solid var(--kite-border-soft)",
                  }}
                >
                  <ReleaseNotesView body={updateState.release.body} isEn={isEn} />
                </div>
              )}

              {updateState.phase === "downloading" && (
                <div className="space-y-1">
                  <div className="flex justify-between text-[10.5px]" style={{ color: "var(--kite-text-secondary)" }}>
                    <span>{isEn ? "Downloading update..." : "正在下载更新包..."}</span>
                    <span className="font-mono">
                      {formatBytes(updateState.downloaded)}
                      {updateState.total > 0 ? ` / ${formatBytes(updateState.total)} (${dlPercent}%)` : ""}
                    </span>
                  </div>
                  <div
                    className="h-1.5 rounded-full overflow-hidden"
                    style={{ background: "var(--kite-control-bg)" }}
                  >
                    <div
                      className="h-full transition-all duration-150"
                      style={{
                        width: `${updateState.total > 0 ? dlPercent : 30}%`,
                        background: "var(--kite-accent-solid)",
                      }}
                    />
                  </div>
                </div>
              )}

              {updateState.phase === "verifying" && (
                <div className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--kite-text-secondary)" }}>
                  <Loader2 className="w-3.5 h-3.5 animate-spin" style={{ color: "var(--kite-accent)" }} />
                  <span>{isEn ? "Verifying SHA256 checksum..." : "正在校验 SHA256 安全指纹..."}</span>
                </div>
              )}

              {updateState.phase === "replacing" && (
                <div className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--kite-w-todo)" }}>
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  <span>{isEn ? "Applying update and restarting Kite..." : "校验通过，正在替换并重启 Kite..."}</span>
                </div>
              )}

              {updateState.phase === "error" && updateState.error && (
                <div
                  className="px-2.5 py-1.5 rounded-[7px] text-[11px] break-words"
                  style={{
                    background: "rgba(239, 68, 68, 0.14)",
                    color: "var(--kite-danger-text)",
                  }}
                >
                  {updateState.error}
                </div>
              )}

              {(updateState.release || updateState.phase === "error") && !isBusyUpdate && (
                <div className="flex items-center justify-between gap-2 pt-0.5">
                  <button
                    type="button"
                    onClick={onOpenReleaseUrl}
                    className="inline-flex items-center gap-1 text-[11px] hover:underline cursor-pointer"
                    style={{ color: "var(--kite-text-muted)" }}
                  >
                    <ExternalLink className="w-3 h-3" />
                    <span>{isEn ? "View on GitHub" : "在 GitHub 查看"}</span>
                  </button>

                  <div className="flex items-center gap-1.5">
                    {updateState.release && (
                      <button
                        type="button"
                        onClick={() => onSkipUpdate(updateState.release!.tag)}
                        className="px-2 py-1 rounded-[7px] text-[11px] cursor-pointer hover:bg-[var(--kite-surface-hover)]"
                        style={{ color: "var(--kite-text-muted)" }}
                      >
                        {isEn ? "Skip" : "跳过此版本"}
                      </button>
                    )}
                    {updateState.release && (
                      <button
                        type="button"
                        onClick={onDownloadUpdate}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-[7px] text-[11px] font-medium text-white cursor-pointer"
                        style={{ background: "var(--kite-accent-solid)" }}
                      >
                        <ArrowDownToLine className="w-3 h-3" />
                        <span>
                          {updateState.phase === "error"
                            ? isEn
                              ? "Retry update"
                              : "重试更新"
                            : isEn
                              ? "Download & Update"
                              : "立即下载并更新"}
                        </span>
                      </button>
                    )}
                  </div>
                </div>
              )}
            </div>

            {/* 当前触发模式与非侵入还原说明 */}
            <div
              className="flex items-start gap-2 px-3 py-2 rounded-[9px] text-[11px] leading-relaxed"
              style={{
                background: "var(--kite-control-bg)",
                color: "var(--kite-text-secondary)",
              }}
            >
              {settings.replaceStartMenu ? (
                <CheckCircle2
                  className="w-3.5 h-3.5 mt-0.5 shrink-0"
                  style={{ color: "var(--kite-w-todo)" }}
                />
              ) : (
                <ShieldCheck
                  className="w-3.5 h-3.5 mt-0.5 shrink-0"
                  style={{ color: "var(--kite-accent)" }}
                />
              )}
              <div>
                <div>
                  {isEn ? "Current trigger: " : "当前唤起方式："}
                  <strong style={{ color: "var(--kite-text-primary)" }}>
                    {settings.replaceStartMenu
                      ? isEn
                        ? "Win key / Taskbar Start button"
                        : "单击 Win 键 / 点击任务栏开始图标"
                      : "Win + S"}
                  </strong>
                </div>
                <div className="mt-0.5 opacity-80">
                  {isEn
                    ? "Non-invasive: no explorer.exe injection. Turning off or exiting Kite restores Windows immediately."
                    : "独立进程不注入 explorer.exe；关闭开关或退出 Kite 后，系统开始菜单与快捷键立即还原。"}
                </div>
              </div>
            </div>

            <div className="flex items-center justify-between gap-2">
              <span
                className="text-[11px] font-mono"
                style={{ color: "var(--kite-text-muted)" }}
              >
                {settings.version ? `Kite v${settings.version}` : ""}
              </span>
              <button
                type="button"
                onClick={onClose}
                className="kite-btn-ghost px-3.5 py-1.5 text-[12px] cursor-pointer"
              >
                {isEn ? "Done" : "完成"}
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
