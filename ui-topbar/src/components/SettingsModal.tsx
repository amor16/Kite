import React, { useEffect } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Bell, CheckCircle2, Command, Power, Settings, ShieldCheck, Type, X } from "lucide-react";
import { usePrefsStore } from "../stores/usePrefsStore";

export interface KiteSettingsState {
  autoStart: boolean;
  replaceStartMenu: boolean;
  notifyToastEnabled: boolean;
  error?: string | null;
}

export interface SettingsModalProps {
  open: boolean;
  settings: KiteSettingsState;
  onToggleAutoStart: (enabled: boolean) => void;
  onToggleReplaceStartMenu: (enabled: boolean) => void;
  onToggleNotifyToast: (enabled: boolean) => void;
  onClose: () => void;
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
  onToggleAutoStart,
  onToggleReplaceStartMenu,
  onToggleNotifyToast,
  onClose,
}) => {
  const { resolvedLocale, appNameMode, setAppNameMode } = usePrefsStore();
  const isEn = resolvedLocale === "en";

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
            className="kite-modal-card w-[420px] max-w-full p-4 space-y-3.5"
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

            <div className="flex justify-end">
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
