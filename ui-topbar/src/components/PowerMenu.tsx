import React, { useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  HardDriveDownload,
  Lock,
  LogOut,
  Moon,
  Power,
  RotateCcw,
  TriangleAlert,
} from "lucide-react";
import { createTranslator } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";

export type PowerActionId =
  | "sleep"
  | "hibernate"
  | "lock"
  | "sign_out"
  | "restart"
  | "shutdown";

type ConfirmableAction = "sign_out" | "restart" | "shutdown";

export interface PowerMenuProps {
  open: boolean;
  canSleep: boolean;
  canHibernate: boolean;
  onAction: (action: PowerActionId) => void;
  onClose: () => void;
}

interface MenuItemSpec {
  id: PowerActionId;
  labelKey:
    | "power.sleep"
    | "power.hibernate"
    | "power.lock"
    | "power.signOut"
    | "power.restart"
    | "power.shutdown";
  Icon: React.FC<{ className?: string }>;
  confirm?: boolean;
  danger?: boolean;
}

export const PowerMenu: React.FC<PowerMenuProps> = ({
  open,
  canSleep,
  canHibernate,
  onAction,
  onClose,
}) => {
  const { resolvedLocale } = usePrefsStore();
  const t = useMemo(() => createTranslator(resolvedLocale), [resolvedLocale]);
  const [confirmAction, setConfirmAction] = useState<ConfirmableAction | null>(null);
  const activeConfirm = open ? confirmAction : null;

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        if (activeConfirm) {
          setConfirmAction(null);
        } else {
          onClose();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, activeConfirm, onClose]);

  const handleClose = () => {
    setConfirmAction(null);
    onClose();
  };

  const primaryItems: MenuItemSpec[] = [];
  if (canSleep) {
    primaryItems.push({ id: "sleep", labelKey: "power.sleep", Icon: Moon });
  }
  if (canHibernate) {
    primaryItems.push({
      id: "hibernate",
      labelKey: "power.hibernate",
      Icon: HardDriveDownload,
    });
  }
  primaryItems.push(
    { id: "lock", labelKey: "power.lock", Icon: Lock },
    { id: "sign_out", labelKey: "power.signOut", Icon: LogOut, confirm: true },
  );

  const destructiveItems: MenuItemSpec[] = [
    { id: "restart", labelKey: "power.restart", Icon: RotateCcw, confirm: true },
    { id: "shutdown", labelKey: "power.shutdown", Icon: Power, confirm: true, danger: true },
  ];

  const handleItemClick = (item: MenuItemSpec) => {
    if (item.confirm) {
      setConfirmAction(item.id as ConfirmableAction);
      return;
    }
    handleClose();
    onAction(item.id);
  };

  const confirmCopy = (() => {
    switch (activeConfirm) {
      case "shutdown":
        return {
          title: t("power.confirmShutdownTitle"),
          confirm: t("power.confirmShutdown"),
        };
      case "restart":
        return {
          title: t("power.confirmRestartTitle"),
          confirm: t("power.confirmRestart"),
        };
      case "sign_out":
        return {
          title: t("power.confirmSignOutTitle"),
          confirm: t("power.confirmSignOut"),
        };
      default:
        return null;
    }
  })();

  const renderItem = (item: MenuItemSpec) => {
    const { id, labelKey, Icon, danger } = item;
    return (
      <button
        key={id}
        type="button"
        role="menuitem"
        onClick={() => handleItemClick(item)}
        className={["kite-menu-item", danger ? "kite-menu-item--danger" : ""].join(" ")}
      >
        <Icon className="w-3.5 h-3.5 shrink-0 opacity-85" />
        <span className="truncate">{t(labelKey)}</span>
      </button>
    );
  };

  return (
    <AnimatePresence>
      {open && !activeConfirm && (
        <div
          key="power-menu-overlay"
          className="fixed inset-0 z-[65]"
          onPointerDown={(e) => {
            if (e.target === e.currentTarget) handleClose();
          }}
          onContextMenu={(e) => {
            e.preventDefault();
            handleClose();
          }}
        >
          <motion.div
            role="menu"
            aria-label={t("power.title")}
            initial={{ opacity: 0, scale: 0.96, y: 6 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 6 }}
            transition={{ duration: 0.14 }}
            className="kite-context-menu absolute right-2 bottom-2 min-w-[168px] py-1"
          >
            <div
              className="px-3 pt-1 pb-1.5 text-[11px] font-medium"
              style={{ color: "var(--kite-text-muted)" }}
            >
              {t("power.title")}
            </div>
            {primaryItems.map(renderItem)}
            <div className="kite-menu-divider" />
            {destructiveItems.map(renderItem)}
          </motion.div>
        </div>
      )}

      {open && activeConfirm && confirmCopy && (
        <motion.div
          key="power-confirm-overlay"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.14 }}
          className="absolute inset-0 z-[75] flex items-center justify-center rounded-[14px]"
          style={{ background: "var(--kite-overlay-bg)" }}
          onClick={handleClose}
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.96, y: 6 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 6 }}
            transition={{ duration: 0.15 }}
            onClick={(e) => e.stopPropagation()}
            className="kite-modal-card w-[320px] p-4"
          >
            <div
              className="flex items-center gap-2 text-[14px] font-medium"
              style={{ color: "var(--kite-danger-text)" }}
            >
              <TriangleAlert className="w-4 h-4 shrink-0" />
              {confirmCopy.title}
            </div>
            <p
              className="mt-2.5 text-[12px] leading-relaxed"
              style={{ color: "var(--kite-text-secondary)" }}
            >
              {t("power.confirmDesc")}
            </p>
            <div className="mt-4 flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setConfirmAction(null)}
                className="kite-btn-ghost px-3 py-1.5 text-[12px] cursor-pointer"
              >
                {t("toolbar.cancel")}
              </button>
              <button
                type="button"
                autoFocus
                onClick={() => {
                  const act = activeConfirm;
                  setConfirmAction(null);
                  onClose();
                  onAction(act);
                }}
                className="px-3 py-1.5 rounded-[var(--kite-radius-btn)] text-white text-[12px] font-medium transition-colors cursor-pointer"
                style={{ background: "var(--kite-danger-bg)" }}
              >
                {confirmCopy.confirm}
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
