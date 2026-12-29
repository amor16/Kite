import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AppWindow, ArrowDownAZ, ArrowUpZA } from "lucide-react";
import { createTranslator } from "../lib/i18n";
import { usePrefsStore } from "../stores/usePrefsStore";
import { ToolbarPrefsControls } from "./ToolbarPrefsControls";
import type { PinnedApp } from "../types/pinned";

type Filter = "all" | "recent" | "system";

export interface AllAppsListProps {
  header: React.ReactNode;
  /** 只含开始菜单扫描到的快捷方式（带 section） */
  apps: PinnedApp[];
  ready: boolean;
  onLaunch: (app: PinnedApp) => void;
  onTogglePin: (app: PinnedApp) => void;
  onContextMenu: (app: PinnedApp, x: number, y: number) => void;
}

const LETTERS = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ", "#"];
const ROW_H = 42;
const ROW_GAP = 6;
const HEAD_H = 22;
const SEC_GAP = 12;

function sectionRank(c: string): number {
  const code = c.charCodeAt(0);
  return code >= 65 && code <= 90 ? code - 65 : 26;
}

type Section = { letter: string; apps: PinnedApp[] };

function sectionHeight(s: Section): number {
  const n = s.apps.length;
  return HEAD_H + n * ROW_H + Math.max(0, n - 1) * ROW_GAP + SEC_GAP;
}

/** 两列从顶部同时排：按估算高度在一半处切开，和原生版一致 */
function splitColumns(sections: Section[]): [Section[], Section[]] {
  if (sections.length <= 1) return [sections, []];
  const total = sections.reduce((acc, s) => acc + sectionHeight(s), 0);
  let acc = 0;
  for (let i = 0; i < sections.length; i++) {
    if (i > 0 && acc >= total / 2) return [sections.slice(0, i), sections.slice(i)];
    acc += sectionHeight(sections[i]);
  }
  return [sections, []];
}

export const AllAppsList: React.FC<AllAppsListProps> = ({
  header,
  apps,
  ready,
  onLaunch,
  onTogglePin,
  onContextMenu,
}) => {
  const { resolvedLocale, appNameMode } = usePrefsStore();
  const t = useMemo(() => createTranslator(resolvedLocale), [resolvedLocale]);

  const filters: { key: Filter; label: string }[] = useMemo(
    () => [
      { key: "all", label: t("allApps.filter.all") },
      { key: "recent", label: t("allApps.filter.recent") },
      { key: "system", label: t("allApps.filter.system") },
    ],
    [t],
  );

  const [filter, setFilter] = useState<Filter>("all");
  const [sortAz, setSortAz] = useState(true);
  const [activeLetter, setActiveLetter] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const headRefs = useRef(new Map<string, HTMLDivElement>());

  const sections = useMemo(() => {
    const visible = apps.filter((a) =>
      filter === "recent" ? a.recent && !a.system : filter === "system" ? a.system : !a.system,
    );
    visible.sort((a, b) => {
      const ord =
        sectionRank(a.section ?? "#") - sectionRank(b.section ?? "#") ||
        (a.sortKey ?? "").localeCompare(b.sortKey ?? "") ||
        a.name.toLowerCase().localeCompare(b.name.toLowerCase());
      return sortAz ? ord : -ord;
    });
    const out: Section[] = [];
    for (const app of visible) {
      const letter = app.section ?? "#";
      const last = out[out.length - 1];
      if (last && last.letter === letter) last.apps.push(app);
      else out.push({ letter, apps: [app] });
    }
    return out;
  }, [apps, filter, sortAz]);

  const [leftCol, rightCol] = useMemo(() => splitColumns(sections), [sections]);
  const present = useMemo(() => new Set(sections.map((s) => s.letter)), [sections]);

  const refreshActive = useCallback(() => {
    const sc = scrollRef.current;
    if (!sc) return;
    const top = sc.getBoundingClientRect().top;
    let pick: { y: number; rank: number; letter: string } | null = null;
    for (const [letter, el] of headRefs.current) {
      const y = el.getBoundingClientRect().top - top;
      if (y > 6) continue;
      const rank = sectionRank(letter);
      if (!pick || y > pick.y + 1 || (Math.abs(y - pick.y) <= 1 && rank < pick.rank)) {
        pick = { y, rank, letter };
      }
    }
    setActiveLetter(pick?.letter ?? sections[0]?.letter ?? null);
  }, [sections]);

  useEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 });
    refreshActive();
  }, [filter, sortAz, refreshActive]);

  const jumpTo = (letter: string) => {
    const sc = scrollRef.current;
    if (!sc) return;
    const rank = sectionRank(letter);
    const target =
      sections.find((s) => (sortAz ? sectionRank(s.letter) >= rank : sectionRank(s.letter) <= rank)) ??
      sections[sections.length - 1];
    const el = target ? headRefs.current.get(target.letter) : undefined;
    if (!el) return;
    const offset = el.getBoundingClientRect().top - sc.getBoundingClientRect().top + sc.scrollTop;
    sc.scrollTo({ top: offset, behavior: "smooth" });
  };

  const renderRow = (app: PinnedApp) => (
    <div
      key={app.id}
      role="button"
      tabIndex={-1}
      title={app.name}
      onClick={() => onLaunch(app)}
      onContextMenu={(e) => {
        e.preventDefault();
        onContextMenu(app, e.clientX, e.clientY);
      }}
      className="kite-all-row group/row"
    >
      <div className="kite-app-icon-wrap flex items-center justify-center shrink-0">
        {app.iconUrl ? (
          <img
            src={app.iconUrl}
            alt=""
            loading="lazy"
            decoding="async"
            draggable={false}
            className="w-7 h-7 rounded-[7px] object-contain shrink-0"
          />
        ) : (
          <div
            className="w-7 h-7 rounded-[7px] flex items-center justify-center shrink-0"
            style={{
              background: "var(--kite-control-bg)",
              color: "var(--kite-text-secondary)",
            }}
          >
            <AppWindow className="w-4 h-4" />
          </div>
        )}
      </div>
      <span
        className={[
          "flex-1 min-w-0 text-[12px]",
          appNameMode === "wrap"
            ? "whitespace-normal break-words leading-snug [overflow-wrap:anywhere]"
            : "truncate",
        ].join(" ")}
        style={{ color: "var(--kite-text-primary)" }}
      >
        {app.name}
      </span>
      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          onTogglePin(app);
        }}
        title={app.pinned ? t("allApps.unpinTitle") : t("allApps.pinTitle")}
        className={[
          "kite-all-pin shrink-0",
          app.pinned ? "kite-all-pin--on" : "opacity-0 group-hover/row:opacity-100",
        ].join(" ")}
      >
        {app.pinned ? t("allApps.pinned") : t("allApps.pin")}
      </button>
    </div>
  );

  const renderColumn = (col: Section[]) => (
    <div className="flex-1 min-w-0 flex flex-col">
      {col.map((s) => (
        <div key={s.letter} style={{ marginBottom: SEC_GAP }}>
          <div
            ref={(el) => {
              if (el) headRefs.current.set(s.letter, el);
              else headRefs.current.delete(s.letter);
            }}
            className="h-[22px] px-0.5 text-[13px] font-semibold"
            style={{ color: "var(--kite-text-secondary)" }}
          >
            {s.letter}
          </div>
          <div className="flex flex-col" style={{ gap: ROW_GAP }}>
            {s.apps.map(renderRow)}
          </div>
        </div>
      ))}
    </div>
  );

  const emptyText = !ready
    ? t("allApps.emptyLoading")
    : filter === "recent"
      ? t("allApps.emptyRecent")
      : filter === "system"
        ? t("allApps.emptySystem")
        : t("allApps.emptyDefault");

  return (
    <div
      className="relative flex flex-col w-full h-full select-none"
      style={{ color: "var(--kite-text-primary)" }}
    >
      <div className="flex items-center justify-between gap-3 pb-3.5 shrink-0">
        {header}
        <ToolbarPrefsControls />
      </div>

      <div className="flex items-center justify-between gap-2 pb-3 shrink-0">
        <div className="flex items-center gap-2">
          {filters.map((f) => (
            <button
              key={f.key}
              type="button"
              onClick={() => setFilter(f.key)}
              className={["kite-chip", filter === f.key ? "kite-chip--on" : ""].join(" ")}
            >
              {f.label}
            </button>
          ))}
        </div>
        <button
          type="button"
          onClick={() => setSortAz((v) => !v)}
          className="kite-btn-ghost inline-flex items-center gap-1.5 px-3 py-1 text-[11px] mr-7 whitespace-nowrap"
        >
          {sortAz ? <ArrowDownAZ className="w-3.5 h-3.5" /> : <ArrowUpZA className="w-3.5 h-3.5" />}
          {t("allApps.sortPrefix")}
          {sortAz ? "A-Z" : "Z-A"}
        </button>
      </div>

      <div className="flex-1 min-h-0 flex gap-1.5">
        <div ref={scrollRef} onScroll={refreshActive} className="kite-pinned-scroll flex-1 pr-1 pb-6">
          {sections.length === 0 ? (
            <div
              className="h-full flex items-center justify-center text-[14px] font-semibold"
              style={{ color: "var(--kite-text-muted)" }}
            >
              {emptyText}
            </div>
          ) : (
            <div className="flex gap-2.5 items-start">
              {renderColumn(leftCol)}
              {renderColumn(rightCol)}
            </div>
          )}
        </div>

        <div className="w-[22px] shrink-0 flex flex-col justify-between py-0.5">
          {LETTERS.map((letter) => {
            const active = activeLetter === letter;
            const hasLetter = present.has(letter);
            return (
              <button
                key={letter}
                type="button"
                onClick={() => jumpTo(letter)}
                className="text-[10.5px] leading-none text-center transition-colors"
                style={{
                  color: active
                    ? "var(--kite-accent)"
                    : hasLetter
                      ? "var(--kite-text-secondary)"
                      : "var(--kite-text-muted)",
                  fontWeight: active ? 700 : 400,
                  opacity: active || hasLetter ? 1 : 0.45,
                }}
              >
                {letter}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
};
