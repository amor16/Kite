import React from "react";
import { Activity, ArrowDown, ArrowUp, ExternalLink } from "lucide-react";
import { openArgus, useWidgetDataStore } from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";

export const SysmonCapsule: React.FC<{
  active?: boolean;
  onClick?: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}> = ({ active, onClick, onMouseDown }) => {
  const { sysmon } = useWidgetDataStore();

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
      <Activity className="w-4 h-4 shrink-0" style={{ color: "var(--kite-w-sysmon)" }} />
      <span className="kite-tabular text-[13px] font-medium">
        CPU {Math.round(sysmon.cpuPercent)}% · {Math.round(sysmon.memPercent)}%
      </span>
    </button>
  );
};

export const SysmonBody: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const { sysmon } = useWidgetDataStore();
  const isEn = resolvedLocale === "en";

  const barColor = (pct: number, fallback: string) => {
    if (pct >= 85) return "var(--kite-w-pomodoro)";
    if (pct >= 65) return "var(--kite-w-clipboard)";
    return fallback;
  };

  return (
    <div className="space-y-2.5">
      <div>
        <div className="flex items-center justify-between text-[12px] kite-tabular">
          <span style={{ color: "var(--kite-text-secondary)" }}>
            CPU <strong style={{ color: "var(--kite-text-primary)" }}>{Math.round(sysmon.cpuPercent)}%</strong>
          </span>
          <span className="text-[11px]" style={{ color: "var(--kite-text-muted)" }}>
            {sysmon.cores > 0
              ? `${sysmon.freqGhz} / ${sysmon.cores} ${isEn ? "Cores" : "核"}`
              : sysmon.freqGhz}
          </span>
        </div>
        <div className="mt-1.5 h-[6px] w-full rounded-full overflow-hidden" style={{ background: "var(--kite-tick-track-bg)" }}>
          <div
            className="h-full rounded-full transition-all"
            style={{
              width: `${Math.min(100, Math.max(0, sysmon.cpuPercent))}%`,
              background: barColor(sysmon.cpuPercent, "var(--kite-w-sysmon)"),
            }}
          />
        </div>
      </div>

      <div>
        <div className="flex items-center justify-between text-[12px] kite-tabular">
          <span style={{ color: "var(--kite-text-secondary)" }}>{isEn ? "Memory" : "内存"}</span>
          <span style={{ color: "var(--kite-text-primary)" }}>
            {sysmon.memUsedGb.toFixed(1)} / {sysmon.memTotalGb.toFixed(0)} GB ({Math.round(sysmon.memPercent)}%)
          </span>
        </div>
        <div className="mt-1.5 h-[6px] w-full rounded-full overflow-hidden" style={{ background: "var(--kite-tick-track-bg)" }}>
          <div
            className="h-full rounded-full transition-all"
            style={{
              width: `${Math.min(100, Math.max(0, sysmon.memPercent))}%`,
              background: barColor(sysmon.memPercent, "var(--kite-w-countdown)"),
            }}
          />
        </div>
      </div>

      <div
        className="pt-1.5 flex items-center justify-between px-2 py-1.5 rounded-[8px] text-[11px] kite-tabular"
        style={{ background: "var(--kite-row-bg)", color: "var(--kite-text-secondary)" }}
      >
        <span className="inline-flex items-center gap-1">
          <ArrowUp className="w-3 h-3" style={{ color: "var(--kite-w-sysmon)" }} />
          {sysmon.upSpeed}
        </span>
        <span className="inline-flex items-center gap-1">
          <ArrowDown className="w-3 h-3" style={{ color: "var(--kite-w-todo)" }} />
          {sysmon.downSpeed}
        </span>
      </div>

      {sysmon.argusInstalled && (
        <button
          type="button"
          onClick={openArgus}
          className="w-full flex items-center justify-center gap-1.5 h-7 rounded-[8px] text-[11px] font-medium transition-colors hover:bg-[var(--kite-surface-hover)] cursor-pointer"
          style={{
            background: "var(--kite-control-bg)",
            color: "var(--kite-text-secondary)",
            border: "var(--kite-border-width) solid var(--kite-border-soft)",
          }}
        >
          <ExternalLink className="w-3 h-3" />
          <span>{isEn ? "Open Argus" : "打开 Argus"}</span>
        </button>
      )}
    </div>
  );
};
