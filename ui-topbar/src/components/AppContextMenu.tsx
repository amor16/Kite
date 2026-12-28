import React, { useLayoutEffect, useMemo, useRef, useState } from "react";
import { FolderOpen, Pin, PinOff, Play, ShieldCheck } from "lucide-react";
import { createTranslator } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";
import type { AppMenuTarget } from "../types/pinned";

export type AppMenuAction = "launch" | "launch_admin" | "unpin" | "pin" | "open_location";

export interface AppContextMenuProps {
  target: AppMenuTarget;
  adminMode: boolean;
  onAction: (action: AppMenuAction, target: AppMenuTarget) => void;
  onClose: () => void;
}

/** 打包应用（shell:AppsFolder）没有可定位的文件 */
function hasFileLocation(path: string): boolean {
  return !!path.trim() && !path.toLowerCase().startsWith("shell:");
}

export const AppContextMenu: React.FC<AppContextMenuProps> = ({
  target,
  adminMode,
  onAction,
  onClose,
}) => {
  const { resolvedLocale } = usePrefsStore();
  const t = useMemo(() => createTranslator(resolvedLocale), [resolvedLocale]);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: target.x, top: target.y });

  // 菜单贴着鼠标弹出，超出可视区时往回收
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const margin = 6;
    setPos({
      left: Math.max(margin, Math.min(target.x, window.innerWidth - r.width - margin)),
      top: Math.max(margin, Math.min(target.y, window.innerHeight - r.height - margin)),
    });
  }, [target.x, target.y]);

  const items: {
    action: AppMenuAction;
    label: string;
    Icon: React.FC<{ className?: string }>;
    danger?: boolean;
  }[] = [{ action: "launch", label: t("menu.launch"), Icon: Play }];
  if (!adminMode) {
    items.push({ action: "launch_admin", label: t("menu.launchAdmin"), Icon: ShieldCheck });
  }
  if (target.pinned) {
    items.push({ action: "unpin", label: t("menu.unpin"), Icon: PinOff, danger: true });
  } else {
    items.push({ action: "pin", label: t("menu.pin"), Icon: Pin });
  }
  if (hasFileLocation(target.app.path)) {
    items.push({ action: "open_location", label: t("menu.openLocation"), Icon: FolderOpen });
  }

  return (
    <div
      className="fixed inset-0 z-[60]"
      onPointerDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      <div
        ref={ref}
        role="menu"
        className="kite-context-menu absolute min-w-[168px] py-1"
        style={{ left: pos.left, top: pos.top }}
      >
        <div
          className="px-3 pt-1 pb-1.5 text-[11px] truncate max-w-[220px]"
          style={{ color: "var(--kite-text-muted)" }}
        >
          {target.app.name}
        </div>
        {items.map(({ action, label, Icon, danger }) => (
          <button
            key={action}
            type="button"
            role="menuitem"
            onClick={() => {
              onClose();
              onAction(action, target);
            }}
            className={["kite-menu-item", danger ? "kite-menu-item--danger" : ""].join(" ")}
          >
            <Icon className="w-3.5 h-3.5 shrink-0 opacity-85" />
            {label}
          </button>
        ))}
      </div>
    </div>
  );
};
