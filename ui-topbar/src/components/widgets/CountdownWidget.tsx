import React, { useEffect, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import {
  addMilestone,
  removeMilestone,
  setOffWorkTime,
  useWidgetDataStore,
  type MilestoneItem,
} from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";

function formatMilestoneText(m: MilestoneItem, now: Date, isEn: boolean): string {
  if (!m.targetDate) return m.label;
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(m.targetDate);
  if (!match) return m.label;
  const target = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const diffDays = Math.round((target.getTime() - today.getTime()) / 86_400_000);
  if (diffDays === 0) return isEn ? `${m.label} · Today` : `${m.label} · 就是今天`;
  if (diffDays > 0) return isEn ? `${m.label} in ${diffDays}d` : `${m.label} 还有 ${diffDays}天`;
  const passed = Math.abs(diffDays);
  return isEn ? `${m.label} · ${passed}d` : `${m.label} 已过 ${passed}天`;
}

function defaultTargetDateKey(): string {
  const d = new Date(Date.now() + 30 * 86_400_000);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

function calcOffWorkInfo(hour: number, minute: number, now: Date) {
  const start = new Date(now);
  start.setHours(9, 0, 0, 0);
  const target = new Date(now);
  target.setHours(hour, minute, 0, 0);

  const diffMs = target.getTime() - now.getTime();
  if (diffMs <= 0) {
    return { label: "00:00", done: true, progress: 100 };
  }
  const totalSec = Math.floor(diffMs / 1000);
  const hh = Math.floor(totalSec / 3600);
  const mm = Math.floor((totalSec % 3600) / 60);
  const span = Math.max(1, target.getTime() - start.getTime());
  const progress = Math.min(100, Math.max(4, ((now.getTime() - start.getTime()) / span) * 100));
  return {
    label: `${String(hh).padStart(2, "0")}:${String(mm).padStart(2, "0")}`,
    done: false,
    progress,
  };
}

export const CountdownCapsule: React.FC<{
  active?: boolean;
  onClick?: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}> = ({ active, onClick, onMouseDown }) => {
  const { resolvedLocale } = usePrefsStore();
  const { countdown } = useWidgetDataStore();
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 15_000);
    return () => window.clearInterval(t);
  }, []);

  const info = calcOffWorkInfo(countdown.offWorkHour, countdown.offWorkMinute, now);
  const r = 7;
  const c = 2 * Math.PI * r;
  const offset = c * (1 - info.progress / 100);

  return (
    <button
      type="button"
      onMouseDown={onMouseDown}
      onClick={onClick}
      className={[
        "kite-island-pill",
        active ? "kite-island-pill--active" : "",
      ].join(" ")}
    >
      <svg className="w-[18px] h-[18px] -rotate-90 shrink-0" viewBox="0 0 18 18">
        <circle cx="9" cy="9" r={r} fill="none" stroke="var(--kite-tick-track-bg)" strokeWidth="2.2" />
        <circle
          cx="9"
          cy="9"
          r={r}
          fill="none"
          stroke="var(--kite-w-countdown)"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeDasharray={c}
          strokeDashoffset={offset}
        />
      </svg>
      <span className="kite-tabular text-[13px] font-medium">
        {info.done
          ? resolvedLocale === "en"
            ? "Off Work"
            : "已下班"
          : `${resolvedLocale === "en" ? "EOD" : "下班"} ${info.label}`}
      </span>
      <span
        className="w-1.5 h-1.5 rounded-full shrink-0"
        style={{ background: "var(--kite-w-countdown)" }}
      />
    </button>
  );
};

export const CountdownBody: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const { countdown } = useWidgetDataStore();
  const [now, setNow] = useState(() => new Date());
  const [managing, setManaging] = useState(false);
  const [newLabel, setNewLabel] = useState("");
  const [newDate, setNewDate] = useState(() => defaultTargetDateKey());
  const [newKind, setNewKind] = useState<"pink" | "amber">("amber");
  const isEn = resolvedLocale === "en";

  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 15_000);
    return () => window.clearInterval(t);
  }, []);

  const info = calcOffWorkInfo(countdown.offWorkHour, countdown.offWorkMinute, now);

  const offWorkTimeValue = `${String(countdown.offWorkHour).padStart(2, "0")}:${String(
    countdown.offWorkMinute,
  ).padStart(2, "0")}`;

  const handleOffWorkTimeChange = (value: string) => {
    const match = /^(\d{2}):(\d{2})$/.exec(value);
    if (!match) return;
    const h = Math.min(23, Math.max(0, Number(match[1])));
    const m = Math.min(59, Math.max(0, Number(match[2])));
    setOffWorkTime(h, m);
  };

  return (
    <div>
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-[12px]" style={{ color: "var(--kite-text-secondary)" }}>
          {isEn ? "Until EOD" : "距离下班还有"}
        </span>
        <div className="flex items-baseline gap-1">
          <span
            className="kite-tabular text-[24px] font-semibold leading-none tracking-tight"
            style={{ color: "var(--kite-text-primary)" }}
          >
            {info.done ? (isEn ? "Off Work" : "已下班") : info.label}
          </span>
          {!info.done && (
            <span className="text-[11px]" style={{ color: "var(--kite-text-muted)" }}>
              {isEn ? "hrs" : "小时"}
            </span>
          )}
        </div>
      </div>

      <div className="kite-tick-track mt-2.5 h-[6px] w-full rounded-full overflow-hidden">
        <div
          className="h-full rounded-full transition-all"
          style={{
            width: `${info.progress}%`,
            background: "linear-gradient(90deg, var(--kite-w-countdown), var(--kite-accent))",
          }}
        />
      </div>

      {countdown.milestones.length > 0 && (
        <div className="mt-2.5 flex flex-wrap gap-1.5">
          {countdown.milestones.map((m) => (
            <span
              key={m.id}
              className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-[8px] text-[11px] font-medium"
              style={{
                background:
                  m.kind === "pink" ? "var(--kite-badge-pink-bg)" : "var(--kite-badge-amber-bg)",
                color:
                  m.kind === "pink"
                    ? "var(--kite-badge-pink-text)"
                    : "var(--kite-badge-amber-text)",
                border: "var(--kite-border-width) solid var(--kite-border-soft)",
              }}
            >
              <span>{m.kind === "pink" ? "♥" : "★"}</span>
              <span>{formatMilestoneText(m, now, isEn)}</span>
              {managing && (
                <button
                  type="button"
                  onClick={() => removeMilestone(m.id)}
                  aria-label={isEn ? "Remove milestone" : "删除纪念日"}
                  className="opacity-70 hover:opacity-100"
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              )}
            </span>
          ))}
        </div>
      )}

      <div className="mt-2.5 flex items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => setManaging((v) => !v)}
          className="text-[11px] px-2 py-0.5 rounded-[6px] hover:bg-[var(--kite-surface-hover)] transition-colors"
          style={{
            color: managing ? "var(--kite-accent)" : "var(--kite-text-muted)",
            background: managing ? "var(--kite-accent-soft)" : "transparent",
          }}
        >
          {managing ? (isEn ? "Done" : "完成") : isEn ? "Manage" : "管理"}
        </button>

        {managing && (
          <label
            className="flex items-center gap-1.5 text-[11px] kite-tabular"
            style={{ color: "var(--kite-text-secondary)" }}
          >
            <span>{isEn ? "EOD" : "下班"}</span>
            <input
              type="time"
              value={offWorkTimeValue}
              onChange={(e) => handleOffWorkTimeChange(e.target.value)}
              className="h-6 px-1.5 rounded-[6px] text-[11px] outline-none kite-tabular"
              style={{
                background: "var(--kite-input-bg)",
                color: "var(--kite-text-primary)",
                border: "var(--kite-border-width) solid var(--kite-border-soft)",
              }}
            />
          </label>
        )}
      </div>

      {managing && (
        <form
          className="mt-2 space-y-1.5"
          onSubmit={(e) => {
            e.preventDefault();
            if (!newLabel.trim()) return;
            addMilestone(newLabel, 0, newKind, newDate);
            setNewLabel("");
          }}
        >
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setNewKind((k) => (k === "pink" ? "amber" : "pink"))}
              title={isEn ? "Toggle badge style" : "切换标签配色"}
              className="w-7 h-7 rounded-[7px] flex items-center justify-center shrink-0 text-[12px]"
              style={{
                background:
                  newKind === "pink" ? "var(--kite-badge-pink-bg)" : "var(--kite-badge-amber-bg)",
                color:
                  newKind === "pink"
                    ? "var(--kite-badge-pink-text)"
                    : "var(--kite-badge-amber-text)",
                border: "var(--kite-border-width) solid var(--kite-border-soft)",
              }}
            >
              {newKind === "pink" ? "♥" : "★"}
            </button>
            <input
              value={newLabel}
              onChange={(e) => setNewLabel(e.target.value)}
              placeholder={isEn ? "Milestone name..." : "纪念日 / 倒数日名称..."}
              className="flex-1 min-w-0 h-7 px-2 rounded-[7px] text-[11px] outline-none"
              style={{
                background: "var(--kite-input-bg)",
                color: "var(--kite-text-primary)",
                border: "var(--kite-border-width) solid var(--kite-border-soft)",
              }}
            />
          </div>
          <div className="flex items-center gap-1.5">
            <input
              type="date"
              value={newDate}
              onChange={(e) => setNewDate(e.target.value)}
              className="flex-1 min-w-0 h-7 px-2 rounded-[7px] text-[11px] outline-none kite-tabular"
              style={{
                background: "var(--kite-input-bg)",
                color: "var(--kite-text-primary)",
                border: "var(--kite-border-width) solid var(--kite-border-soft)",
              }}
            />
            <button
              type="submit"
              title={isEn ? "Add milestone" : "添加纪念日"}
              className="kite-control-btn px-2.5 h-7 rounded-[7px] flex items-center justify-center gap-1 text-[11px] shrink-0"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>{isEn ? "Add" : "添加"}</span>
            </button>
          </div>
        </form>
      )}
    </div>
  );
};
