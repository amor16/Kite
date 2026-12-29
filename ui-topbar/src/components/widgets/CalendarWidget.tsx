import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  CalendarPlus,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Globe,
  Pencil,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import {
  CALENDAR_SYSTEM_OPTIONS,
  LUNAR_MONTH_NAMES_HANT,
  LUNAR_MONTH_NAMES_ZH,
  REPEAT_CALENDAR_OPTIONS,
  formatLunarDayCn,
  getCalendarMonthDay,
  getDayCalendarMeta,
  type DayCalendarMeta,
  type RepeatCalendarId,
  type SecondaryCalendarId,
} from "../../lib/calendarSystems";
import {
  addCalendarEvent,
  addTodoItem,
  doesEventOccurOnDate,
  formatEventRepeatBadge,
  isEventDoneOnDate,
  jumpCalendarToToday,
  removeCalendarEvent,
  removeTodoItem,
  selectCalendarDate,
  setCalendarTab,
  setSecondaryCalendar,
  toggleCalendarEventDone,
  toggleCalendarMonthExpanded,
  toggleTodoItem,
  updateCalendarEvent,
  updateTodoItem,
  useWidgetDataStore,
  type CalendarEventItem,
  type EventRepeatRule,
  type TodoItem,
} from "../../stores/useWidgetDataStore";
import { usePrefsStore } from "../../stores/usePrefsStore";

export function formatDateKey(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

export function parseDateKey(dateKey: string): Date {
  const [y, m, d] = dateKey.split("-").map(Number);
  if (!y || !m || !d) return new Date();
  return new Date(y, m - 1, d);
}

function getWeekDays(anchor: Date, todayStr: string) {
  const dayOfWeek = anchor.getDay();
  const mondayOffset = dayOfWeek === 0 ? -6 : 1 - dayOfWeek;
  const monday = new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate() + mondayOffset);
  const weekNamesZh = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
  const weekNamesEn = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  return Array.from({ length: 7 }, (_, i) => {
    const d = new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + i);
    const key = formatDateKey(d);
    return {
      date: d,
      dateKey: key,
      dayNum: d.getDate(),
      labelZh: weekNamesZh[i],
      labelEn: weekNamesEn[i],
      isToday: key === todayStr,
    };
  });
}

function getMonthGrid(year: number, month: number, todayStr: string) {
  const first = new Date(year, month, 1);
  const offset = first.getDay() === 0 ? 6 : first.getDay() - 1;
  const daysInMonth = new Date(year, month + 1, 0).getDate();
  const cells: { key: string; date: Date | null; day: number | null; isToday: boolean }[] = [];
  for (let i = 0; i < offset; i++) {
    cells.push({ key: `empty_${year}_${month}_${i}`, date: null, day: null, isToday: false });
  }
  for (let d = 1; d <= daysInMonth; d++) {
    const dt = new Date(year, month, d);
    const k = formatDateKey(dt);
    cells.push({ key: k, date: dt, day: d, isToday: k === todayStr });
  }
  return cells;
}

function sortEvents(list: CalendarEventItem[], dateKey: string): CalendarEventItem[] {
  return [...list].sort((a, b) => {
    if (Boolean(a.allDay) !== Boolean(b.allDay)) return a.allDay ? -1 : 1;
    const aDone = isEventDoneOnDate(a, dateKey);
    const bDone = isEventDoneOnDate(b, dateKey);
    if (aDone !== bDone) return aDone ? 1 : -1;
    return (a.time || "").localeCompare(b.time || "");
  });
}

function sortTodos(list: TodoItem[]): TodoItem[] {
  return [...list].sort((a, b) => {
    if (a.done !== b.done) return a.done ? 1 : -1;
    if (a.group !== b.group) return a.group === "must" ? -1 : 1;
    return 0;
  });
}

function getCellLabelColor(kind: DayCalendarMeta["cellLabelKind"], selected: boolean): string {
  if (selected) return "rgba(255,255,255,0.92)";
  switch (kind) {
    case "holiday":
      return "var(--kite-w-pomodoro)";
    case "solar_term":
      return "var(--kite-w-todo)";
    case "observance":
      return "var(--kite-w-calendar)";
    case "month_start":
      return "var(--kite-text-primary)";
    default:
      return "var(--kite-text-muted)";
  }
}

type EditorState =
  | null
  | {
      mode: "event";
      id?: string;
      title: string;
      dateKey: string;
      time: string;
      allDay: boolean;
      note: string;
      repeat: EventRepeatRule;
      repeatCalendar: RepeatCalendarId;
      repeatMonth: number;
      repeatDay: number;
      repeatIsLeap: boolean;
    }
  | {
      mode: "todo";
      id?: string;
      text: string;
      group: "must" | "work";
      dateKey: string;
      note: string;
    };

export const CalendarBody: React.FC = () => {
  const { resolvedLocale } = usePrefsStore();
  const { calendar, todos } = useWidgetDataStore();
  const isEn = resolvedLocale === "en";
  const now = useMemo(() => new Date(), []);
  const todayStr = useMemo(() => formatDateKey(now), [now]);

  const [monthOffset, setMonthOffset] = useState(0);
  const [weekOffset, setWeekOffset] = useState(0);
  const [editor, setEditor] = useState<EditorState>(null);
  const [showUnscheduled, setShowUnscheduled] = useState(false);
  const editorFormRef = useRef<HTMLFormElement | null>(null);

  const editorScrollKey = editor
    ? `${editor.mode}:${editor.id ?? "new"}:${
        editor.mode === "event" ? `${editor.repeat}:${editor.repeatCalendar}` : ""
      }`
    : "";

  useEffect(() => {
    if (editorScrollKey && editorFormRef.current) {
      editorFormRef.current.scrollIntoView({ block: "nearest", behavior: "smooth" });
    }
  }, [editorScrollKey]);

  const viewMonthDate = useMemo(
    () => new Date(now.getFullYear(), now.getMonth() + monthOffset, 1),
    [now, monthOffset],
  );
  const viewWeekAnchor = useMemo(
    () => new Date(now.getFullYear(), now.getMonth(), now.getDate() + weekOffset * 7),
    [now, weekOffset],
  );
  const weekDays = useMemo(
    () => getWeekDays(viewWeekAnchor, todayStr),
    [viewWeekAnchor, todayStr],
  );
  const monthCells = useMemo(
    () => getMonthGrid(viewMonthDate.getFullYear(), viewMonthDate.getMonth(), todayStr),
    [viewMonthDate, todayStr],
  );

  // 预计算各日期副历法与节日信息
  const weekMetas = useMemo(
    () =>
      weekDays.map((d) =>
        getDayCalendarMeta(d.date, calendar.secondaryCalendar, resolvedLocale),
      ),
    [weekDays, calendar.secondaryCalendar, resolvedLocale],
  );
  const monthMetas = useMemo(() => {
    const map = new Map<string, DayCalendarMeta>();
    for (const c of monthCells) {
      if (c.date) {
        map.set(c.key, getDayCalendarMeta(c.date, calendar.secondaryCalendar, resolvedLocale));
      }
    }
    return map;
  }, [monthCells, calendar.secondaryCalendar, resolvedLocale]);

  const selectedDate = useMemo(
    () => parseDateKey(calendar.selectedDateKey),
    [calendar.selectedDateKey],
  );
  const selectedMeta = useMemo(
    () => getDayCalendarMeta(selectedDate, calendar.secondaryCalendar, resolvedLocale),
    [selectedDate, calendar.secondaryCalendar, resolvedLocale],
  );

  // 汇总每日圆点映射（日程数 / 未完成待办数，支持重复日程）
  const dayStats = useMemo(() => {
    const map = new Map<string, { events: number; activeTodos: number }>();
    const visibleKeys = calendar.monthExpanded
      ? monthCells.filter((c) => c.date !== null).map((c) => c.key)
      : weekDays.map((d) => d.dateKey);

    for (const key of visibleKeys) {
      let evCount = 0;
      for (const ev of calendar.events) {
        if (doesEventOccurOnDate(ev, key)) evCount += 1;
      }
      if (evCount > 0) {
        map.set(key, { events: evCount, activeTodos: 0 });
      }
    }
    for (const td of todos) {
      if (!td.dateKey || td.done) continue;
      const cur = map.get(td.dateKey) ?? { events: 0, activeTodos: 0 };
      cur.activeTodos += 1;
      map.set(td.dateKey, cur);
    }
    return map;
  }, [calendar.events, calendar.monthExpanded, monthCells, weekDays, todos]);

  const dayEvents = useMemo(
    () =>
      sortEvents(
        calendar.events.filter((e) => doesEventOccurOnDate(e, calendar.selectedDateKey)),
        calendar.selectedDateKey,
      ),
    [calendar.events, calendar.selectedDateKey],
  );
  const dayTodos = useMemo(
    () => sortTodos(todos.filter((t) => t.dateKey === calendar.selectedDateKey)),
    [todos, calendar.selectedDateKey],
  );
  const unscheduledTodos = useMemo(
    () => sortTodos(todos.filter((t) => !t.dateKey)),
    [todos],
  );

  const headerDateObj = calendar.monthExpanded ? viewMonthDate : weekDays[3].date;
  const headerTitle = isEn
    ? headerDateObj.toLocaleString("en-US", { month: "long", year: "numeric" })
    : `${headerDateObj.getFullYear()}年 ${headerDateObj.getMonth() + 1}月`;

  const selectedDateTitle = useMemo(() => {
    if (isEn) {
      return selectedDate.toLocaleDateString("en-US", {
        weekday: "short",
        month: "short",
        day: "numeric",
      });
    }
    const weekdays = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
    return `${selectedDate.getMonth() + 1}月${selectedDate.getDate()}日 ${weekdays[selectedDate.getDay()]}`;
  }, [selectedDate, isEn]);

  const isNotToday =
    calendar.selectedDateKey !== todayStr ||
    (calendar.monthExpanded ? monthOffset !== 0 : weekOffset !== 0);

  const openNewEvent = () => {
    const defaultCal: RepeatCalendarId =
      calendar.secondaryCalendar !== "none" ? calendar.secondaryCalendar : "gregory";
    const md = getCalendarMonthDay(selectedDate, defaultCal) ?? {
      month: selectedDate.getMonth() + 1,
      day: selectedDate.getDate(),
      isLeap: false,
    };
    setEditor({
      mode: "event",
      title: "",
      dateKey: calendar.selectedDateKey,
      time: "15:00",
      allDay: false,
      note: "",
      repeat: "none",
      repeatCalendar: defaultCal,
      repeatMonth: md.month,
      repeatDay: md.day,
      repeatIsLeap: md.isLeap,
    });
  };

  const openEditEvent = (ev: CalendarEventItem) => {
    const repeat: EventRepeatRule = ev.repeat ?? "none";
    const repeatCal: RepeatCalendarId =
      ev.repeatCalendar ??
      (calendar.secondaryCalendar !== "none" ? calendar.secondaryCalendar : "gregory");
    const anchor = parseDateKey(ev.dateKey);
    const md = getCalendarMonthDay(anchor, repeatCal) ?? {
      month: anchor.getMonth() + 1,
      day: anchor.getDate(),
      isLeap: false,
    };
    setEditor({
      mode: "event",
      id: ev.id,
      title: ev.title,
      dateKey: ev.dateKey,
      time: ev.time || "09:30",
      allDay: Boolean(ev.allDay),
      note: ev.note ?? "",
      repeat,
      repeatCalendar: repeatCal,
      repeatMonth: ev.repeatMonth ?? md.month,
      repeatDay: ev.repeatDay ?? md.day,
      repeatIsLeap: ev.repeatIsLeap !== undefined ? Boolean(ev.repeatIsLeap) : md.isLeap,
    });
  };

  const openNewTodo = () => {
    setEditor({
      mode: "todo",
      text: "",
      group: "must",
      dateKey: calendar.selectedDateKey,
      note: "",
    });
  };

  const openEditTodo = (td: TodoItem) => {
    setEditor({
      mode: "todo",
      id: td.id,
      text: td.text,
      group: td.group,
      dateKey: td.dateKey ?? "",
      note: td.note ?? "",
    });
  };

  const handleSubmitEditor = (e: React.FormEvent) => {
    e.preventDefault();
    if (!editor) return;
    if (editor.mode === "event") {
      if (!editor.title.trim()) return;
      const isYearly = editor.repeat === "yearly";
      const anchorDate = parseDateKey(editor.dateKey || calendar.selectedDateKey);
      const isGregYearly = isYearly && editor.repeatCalendar === "gregory";
      const repeatMonth = isYearly
        ? isGregYearly
          ? anchorDate.getMonth() + 1
          : Math.max(1, Math.min(13, editor.repeatMonth || 1))
        : undefined;
      const repeatDay = isYearly
        ? isGregYearly
          ? anchorDate.getDate()
          : Math.max(1, Math.min(31, editor.repeatDay || 1))
        : undefined;
      const isChineseRepeat =
        isYearly && (editor.repeatCalendar === "chinese" || editor.repeatCalendar === "chinese-hant");
      const eventPayload = {
        allDay: editor.allDay,
        note: editor.note,
        repeat: editor.repeat,
        repeatCalendar: isYearly ? editor.repeatCalendar : undefined,
        repeatMonth,
        repeatDay,
        repeatIsLeap: isChineseRepeat ? editor.repeatIsLeap : undefined,
      };
      if (editor.id) {
        updateCalendarEvent(editor.id, {
          title: editor.title,
          dateKey: editor.dateKey || calendar.selectedDateKey,
          time: editor.time,
          ...eventPayload,
        });
      } else {
        addCalendarEvent(
          editor.dateKey || calendar.selectedDateKey,
          editor.time,
          editor.title,
          eventPayload,
        );
      }
      if (!isYearly && editor.dateKey && editor.dateKey !== calendar.selectedDateKey) {
        selectCalendarDate(editor.dateKey);
      }
    } else {
      if (!editor.text.trim()) return;
      if (editor.id) {
        updateTodoItem(editor.id, {
          text: editor.text,
          group: editor.group,
          dateKey: editor.dateKey || undefined,
          note: editor.note,
        });
      } else {
        addTodoItem(editor.text, editor.group, {
          dateKey: editor.dateKey || undefined,
          note: editor.note,
        });
      }
    }
    setEditor(null);
  };

  const handleJumpToday = () => {
    setMonthOffset(0);
    setWeekOffset(0);
    jumpCalendarToToday();
  };

  const showEventsSection = calendar.activeTab === "all" || calendar.activeTab === "events";
  const showTodosSection = calendar.activeTab === "all" || calendar.activeTab === "todos";
  const totalDayCount = dayEvents.length + dayTodos.length;

  const renderEventRow = (ev: CalendarEventItem) => {
    const doneToday = isEventDoneOnDate(ev, calendar.selectedDateKey);
    const repeatBadge = formatEventRepeatBadge(ev, resolvedLocale);
    return (
      <div
        key={ev.id}
        className="group flex items-start gap-2 px-2 py-1.5 rounded-[8px] text-[12px] transition-colors hover:bg-[var(--kite-surface-hover)]"
        style={{ background: "var(--kite-row-bg)" }}
      >
        <button
          type="button"
          onClick={() => toggleCalendarEventDone(ev.id, calendar.selectedDateKey)}
          aria-label={isEn ? "Toggle event done" : "切换日程完成状态"}
          className="mt-[3px] w-3.5 h-3.5 rounded-full flex items-center justify-center shrink-0 cursor-pointer transition-colors"
          style={{
            background: doneToday ? "var(--kite-w-calendar)" : "transparent",
            border: doneToday
              ? "1px solid var(--kite-w-calendar)"
              : "1.5px solid var(--kite-w-calendar)",
            color: "#ffffff",
          }}
        >
          {doneToday && <Check className="w-2.5 h-2.5" strokeWidth={3} />}
        </button>
        <div
          className="flex-1 min-w-0 cursor-pointer"
          onClick={() => openEditEvent(ev)}
        >
          <div className="flex items-center gap-1.5">
            <span
              className="kite-tabular text-[10.5px] font-medium shrink-0 px-1 py-[1px] rounded"
              style={{
                color: doneToday ? "var(--kite-text-muted)" : "var(--kite-w-calendar)",
                background: "var(--kite-control-bg)",
              }}
            >
              {ev.allDay ? (isEn ? "All day" : "全天") : ev.time || "09:30"}
            </span>
            <span
              className="truncate flex-1"
              style={{
                color: doneToday ? "var(--kite-text-muted)" : "var(--kite-text-primary)",
                textDecoration: doneToday ? "line-through" : "none",
              }}
            >
              {ev.title}
            </span>
          </div>
          {(repeatBadge || ev.note) && (
            <div className="flex items-center gap-1.5 mt-0.5 min-w-0">
              {repeatBadge && (
                <span
                  className="text-[9.5px] px-1 py-[1px] rounded shrink-0"
                  style={{
                    background: "var(--kite-control-bg)",
                    color: "var(--kite-w-calendar)",
                  }}
                >
                  {repeatBadge}
                </span>
              )}
              {ev.note && (
                <span
                  className="text-[10.5px] truncate"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  {ev.note}
                </span>
              )}
            </div>
          )}
        </div>
        <div className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition-opacity shrink-0">
          <button
            type="button"
            onClick={() => openEditEvent(ev)}
            title={isEn ? "Edit event" : "编辑日程"}
            className="p-0.5 rounded hover:bg-[var(--kite-surface-active)] cursor-pointer"
            style={{ color: "var(--kite-text-muted)" }}
          >
            <Pencil className="w-3 h-3" />
          </button>
          <button
            type="button"
            onClick={() => removeCalendarEvent(ev.id)}
            title={isEn ? "Remove event" : "删除日程"}
            className="p-0.5 rounded hover:bg-[var(--kite-surface-active)] cursor-pointer"
            style={{ color: "var(--kite-text-muted)" }}
          >
            <Trash2 className="w-3 h-3" />
          </button>
        </div>
      </div>
    );
  };

  const renderTodoRow = (td: TodoItem, isUnscheduled = false) => (
    <div
      key={td.id}
      className="group flex items-start gap-2 px-2 py-1.5 rounded-[8px] text-[12px] transition-colors hover:bg-[var(--kite-surface-hover)]"
      style={{ background: "var(--kite-row-bg)" }}
    >
      <button
        type="button"
        onClick={() => toggleTodoItem(td.id)}
        aria-label={isEn ? "Toggle task done" : "切换待办完成状态"}
        className="mt-[2px] w-3.5 h-3.5 rounded-[4px] flex items-center justify-center shrink-0 cursor-pointer transition-colors"
        style={{
          background: td.done ? "var(--kite-w-todo)" : "transparent",
          border: td.done
            ? "1px solid var(--kite-w-todo)"
            : "1.5px solid var(--kite-border-color)",
          color: "#ffffff",
        }}
      >
        {td.done && <Check className="w-2.5 h-2.5" strokeWidth={3} />}
      </button>
      <div
        className="flex-1 min-w-0 cursor-pointer"
        onClick={() => openEditTodo(td)}
      >
        <div className="flex items-center gap-1.5">
          <span
            className="truncate flex-1"
            style={{
              color: td.done ? "var(--kite-text-muted)" : "var(--kite-text-primary)",
              textDecoration: td.done ? "line-through" : "none",
            }}
          >
            {td.text}
          </span>
          <span
            className="px-1 py-[1px] rounded text-[9.5px] font-medium shrink-0"
            style={{
              background: "var(--kite-control-bg)",
              color: td.group === "must" ? "var(--kite-w-todo)" : "var(--kite-text-secondary)",
            }}
          >
            {td.group === "must"
              ? isEn
                ? "Must"
                : "必做"
              : isEn
                ? "Work"
                : "推进"}
          </span>
        </div>
        {td.note && (
          <div
            className="text-[10.5px] mt-0.5 truncate"
            style={{ color: "var(--kite-text-muted)" }}
          >
            {td.note}
          </div>
        )}
      </div>
      <div className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition-opacity shrink-0">
        {isUnscheduled && (
          <button
            type="button"
            onClick={() => updateTodoItem(td.id, { dateKey: calendar.selectedDateKey })}
            title={isEn ? "Assign to selected day" : "排到当前日期"}
            className="p-0.5 rounded hover:bg-[var(--kite-surface-active)] cursor-pointer"
            style={{ color: "var(--kite-w-todo)" }}
          >
            <CalendarPlus className="w-3 h-3" />
          </button>
        )}
        <button
          type="button"
          onClick={() => openEditTodo(td)}
          title={isEn ? "Edit task" : "编辑待办"}
          className="p-0.5 rounded hover:bg-[var(--kite-surface-active)] cursor-pointer"
          style={{ color: "var(--kite-text-muted)" }}
        >
          <Pencil className="w-3 h-3" />
        </button>
        <button
          type="button"
          onClick={() => removeTodoItem(td.id)}
          title={isEn ? "Remove task" : "删除待办"}
          className="p-0.5 rounded hover:bg-[var(--kite-surface-active)] cursor-pointer"
          style={{ color: "var(--kite-text-muted)" }}
        >
          <Trash2 className="w-3 h-3" />
        </button>
      </div>
    </div>
  );

  return (
    <div className="flex flex-col flex-1 min-h-0">
      {/* 顶部年月标题 + 副历法切换 + 翻页 */}
      <div className="flex items-center justify-between gap-1.5 mb-1.5 shrink-0">
        <span
          className="text-[12.5px] font-semibold truncate shrink-0"
          style={{ color: "var(--kite-text-primary)" }}
        >
          {headerTitle}
        </span>

        <div className="flex items-center gap-0.5 shrink-0">
          <div
            className="inline-flex items-center gap-1 h-6 pl-1.5 pr-1 rounded-[7px]"
            style={{
              background: "var(--kite-control-bg)",
              border: "var(--kite-border-width) solid var(--kite-border-soft)",
            }}
            title={isEn ? "Secondary calendar" : "选择副历法（参考 Windows 内置日历）"}
          >
            <Globe className="w-3 h-3 shrink-0" style={{ color: "var(--kite-text-muted)" }} />
            <select
              aria-label={isEn ? "Secondary calendar" : "副历法"}
              value={calendar.secondaryCalendar}
              onChange={(e) => setSecondaryCalendar(e.target.value as SecondaryCalendarId)}
              className="bg-transparent outline-none text-[10.5px] cursor-pointer max-w-[132px]"
              style={{ color: "var(--kite-text-secondary)" }}
            >
              {CALENDAR_SYSTEM_OPTIONS.map((opt) => (
                <option
                  key={opt.id}
                  value={opt.id}
                  style={{ background: "var(--kite-popover-bg)", color: "var(--kite-text-primary)" }}
                >
                  {isEn ? opt.labelEn : opt.labelZh}
                </option>
              ))}
            </select>
          </div>

          <button
            type="button"
            onClick={() =>
              calendar.monthExpanded
                ? setMonthOffset((m) => m - 1)
                : setWeekOffset((w) => w - 1)
            }
            aria-label={
              calendar.monthExpanded
                ? isEn
                  ? "Previous month"
                  : "上个月"
                : isEn
                  ? "Previous week"
                  : "上一周"
            }
            className="p-1 rounded hover:bg-[var(--kite-surface-hover)] cursor-pointer"
            style={{ color: "var(--kite-text-secondary)" }}
          >
            <ChevronLeft className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() =>
              calendar.monthExpanded
                ? setMonthOffset((m) => m + 1)
                : setWeekOffset((w) => w + 1)
            }
            aria-label={
              calendar.monthExpanded
                ? isEn
                  ? "Next month"
                  : "下个月"
                : isEn
                  ? "Next week"
                  : "下一周"
            }
            className="p-1 rounded hover:bg-[var(--kite-surface-hover)] cursor-pointer"
            style={{ color: "var(--kite-text-secondary)" }}
          >
            <ChevronRight className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* 主体可滚动区域：包含周/月视图、详情、分段、列表与内联表单，避免任意高度/缩放下压扁表单或遮挡底部按钮 */}
      <div className="flex-1 min-h-0 overflow-y-auto overflow-x-hidden kite-clean-scroll pr-0.5 pb-1">
      {/* 周视图 / 月视图 */}
      {!calendar.monthExpanded ? (
        <div className="grid grid-cols-7 gap-1 shrink-0">
          {weekDays.map((d, idx) => {
            const selected = calendar.selectedDateKey === d.dateKey;
            const meta = weekMetas[idx];
            const stat = dayStats.get(d.dateKey);
            const hasEvent = (stat?.events ?? 0) > 0;
            const hasActiveTodo = (stat?.activeTodos ?? 0) > 0;
            return (
              <button
                key={d.dateKey}
                type="button"
                onClick={() => selectCalendarDate(d.dateKey)}
                className="flex flex-col items-center py-1.5 px-0.5 rounded-[10px] transition-colors cursor-pointer min-w-0"
                style={{
                  background: selected
                    ? "var(--kite-day-active-bg)"
                    : d.isToday
                      ? "var(--kite-accent-soft)"
                      : "var(--kite-row-bg)",
                  color: selected ? "#ffffff" : "var(--kite-text-primary)",
                }}
              >
                <span
                  className="text-[9.5px] leading-none"
                  style={{
                    color: selected ? "rgba(255,255,255,0.85)" : "var(--kite-text-muted)",
                  }}
                >
                  {isEn ? d.labelEn : d.labelZh}
                </span>
                <span className="kite-tabular text-[13.5px] font-semibold leading-tight mt-0.5">
                  {d.dayNum}
                </span>
                {meta.cellLabel && (
                  <span
                    className="text-[9.5px] leading-tight mt-0.5 max-w-full truncate px-0.5"
                    style={{
                      color: getCellLabelColor(meta.cellLabelKind, selected),
                      fontWeight: meta.cellLabelKind !== "normal" ? 600 : 400,
                    }}
                  >
                    {meta.cellLabel}
                  </span>
                )}
                <span className="mt-0.5 flex items-center gap-[3px] h-1.5">
                  {hasEvent && (
                    <span
                      className="w-1.5 h-1.5 rounded-full"
                      style={{
                        background: selected ? "#ffffff" : "var(--kite-w-calendar)",
                      }}
                    />
                  )}
                  {hasActiveTodo && (
                    <span
                      className="w-1.5 h-1.5 rounded-full"
                      style={{
                        background: selected ? "rgba(255,255,255,0.85)" : "var(--kite-w-todo)",
                      }}
                    />
                  )}
                </span>
              </button>
            );
          })}
        </div>
      ) : (
        <div className="grid grid-cols-7 gap-[2px] text-center shrink-0">
          {(isEn
            ? ["M", "T", "W", "T", "F", "S", "S"]
            : ["一", "二", "三", "四", "五", "六", "日"]
          ).map((w, idx) => (
            <span
              key={idx}
              className="text-[10px] leading-none py-0.5 font-medium"
              style={{ color: "var(--kite-text-muted)" }}
            >
              {w}
            </span>
          ))}
          {monthCells.map((cell) => {
            if (cell.day === null || !cell.date) return <span key={cell.key} />;
            const selected = calendar.selectedDateKey === cell.key;
            const meta = monthMetas.get(cell.key);
            const stat = dayStats.get(cell.key);
            const hasEvent = (stat?.events ?? 0) > 0;
            const hasActiveTodo = (stat?.activeTodos ?? 0) > 0;
            return (
              <button
                key={cell.key}
                type="button"
                onClick={() => selectCalendarDate(cell.key)}
                className="relative h-[32px] rounded-[6px] flex flex-col items-center justify-center cursor-pointer transition-colors hover:bg-[var(--kite-surface-hover)] min-w-0 px-0.5"
                style={{
                  background: selected
                    ? "var(--kite-day-active-bg)"
                    : cell.isToday
                      ? "var(--kite-accent-soft)"
                      : "transparent",
                  color: selected ? "#ffffff" : "var(--kite-text-primary)",
                }}
              >
                <span className="text-[11.5px] font-medium leading-none kite-tabular">
                  {cell.day}
                </span>
                {meta?.cellLabel && (
                  <span
                    className="text-[9px] leading-tight mt-[2px] max-w-full truncate"
                    style={{
                      color: getCellLabelColor(meta.cellLabelKind, selected),
                      fontWeight: meta.cellLabelKind !== "normal" ? 600 : 400,
                    }}
                  >
                    {meta.cellLabel}
                  </span>
                )}
                {(hasEvent || hasActiveTodo) && (
                  <span className="absolute bottom-[2px] flex items-center gap-[2px]">
                    {hasEvent && (
                      <span
                        className="w-1 h-1 rounded-full"
                        style={{
                          background: selected ? "#ffffff" : "var(--kite-w-calendar)",
                        }}
                      />
                    )}
                    {hasActiveTodo && (
                      <span
                        className="w-1 h-1 rounded-full"
                        style={{
                          background: selected ? "rgba(255,255,255,0.85)" : "var(--kite-w-todo)",
                        }}
                      />
                    )}
                  </span>
                )}
              </button>
            );
          })}
        </div>
      )}

      {/* 选中日期详情条：公历 + 副历法全称 + 节日/节气徽章 */}
      <div
        className="mt-1.5 px-2.5 py-1 rounded-[9px] shrink-0"
        style={{
          background: "var(--kite-row-bg)",
          border: "var(--kite-border-width) solid var(--kite-border-soft)",
        }}
      >
        <div className="flex items-center justify-between gap-2 min-w-0">
          <span
            className="text-[11.5px] font-semibold shrink-0"
            style={{ color: "var(--kite-text-primary)" }}
          >
            {selectedDateTitle}
          </span>
          {selectedMeta.secondaryFull && (
            <span
              className="text-[10.5px] truncate"
              style={{ color: "var(--kite-text-secondary)" }}
            >
              {selectedMeta.secondaryFull}
            </span>
          )}
        </div>
        {selectedMeta.festivals.length > 0 && (
          <div className="mt-1 flex items-center gap-1 flex-wrap">
            {selectedMeta.festivals.map((fest, i) => (
              <span
                key={`${fest.name}_${i}`}
                className="px-1.5 py-[1px] rounded text-[10px] font-medium"
                style={{
                  background: "var(--kite-control-bg)",
                  color:
                    fest.kind === "holiday"
                      ? "var(--kite-w-pomodoro)"
                      : fest.kind === "solar_term"
                        ? "var(--kite-w-todo)"
                        : "var(--kite-w-calendar)",
                }}
              >
                {fest.name}
              </span>
            ))}
          </div>
        )}
      </div>

      {/* 一体化视图分段条：全部 / 日程 / 待办 */}
      <div className="mt-1.5 flex items-center justify-between gap-2 shrink-0">
        <div className="kite-seg-wrap inline-flex items-center p-[2px] text-[10.5px] kite-tabular">
          {(
            [
              {
                key: "all" as const,
                label: isEn ? `All ${totalDayCount}` : `全部 ${totalDayCount}`,
              },
              {
                key: "events" as const,
                label: isEn ? `Events ${dayEvents.length}` : `日程 ${dayEvents.length}`,
              },
              {
                key: "todos" as const,
                label: isEn ? `Tasks ${dayTodos.length}` : `待办 ${dayTodos.length}`,
              },
            ]
          ).map((tab) => {
            const active = calendar.activeTab === tab.key;
            return (
              <button
                key={tab.key}
                type="button"
                onClick={() => setCalendarTab(tab.key)}
                className={[
                  "px-2 py-0.5 rounded-[5px] transition-colors cursor-pointer whitespace-nowrap",
                  active ? "kite-tab-active" : "",
                ].join(" ")}
                style={active ? undefined : { color: "var(--kite-text-secondary)" }}
              >
                {tab.label}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-1.5 text-[10.5px] shrink-0">
          {isNotToday && (
            <button
              type="button"
              onClick={handleJumpToday}
              className="hover:underline cursor-pointer"
              style={{ color: "var(--kite-accent)" }}
            >
              {isEn ? "Today" : "今天"}
            </button>
          )}
          <button
            type="button"
            onClick={toggleCalendarMonthExpanded}
            className="inline-flex items-center gap-0.5 hover:underline cursor-pointer"
            style={{ color: "var(--kite-text-secondary)" }}
          >
            {calendar.monthExpanded
              ? isEn
                ? "Week"
                : "收起月历"
              : isEn
                ? "Month"
                : "展开月历"}
            {calendar.monthExpanded ? (
              <ChevronUp className="w-3 h-3" />
            ) : (
              <ChevronDown className="w-3 h-3" />
            )}
          </button>
        </div>
      </div>

      {/* 日程与待办列表及内联表单 */}
      <div className="mt-1.5 space-y-1.5">
        {showEventsSection && dayEvents.length > 0 && (
          <div className="space-y-1">
            {calendar.activeTab === "all" && (
              <div
                className="flex items-center justify-between px-1 text-[10px] font-medium"
                style={{ color: "var(--kite-w-calendar)" }}
              >
                <span>{isEn ? "Events" : "日程"}</span>
                <span className="kite-tabular">{dayEvents.length}</span>
              </div>
            )}
            {dayEvents.map(renderEventRow)}
          </div>
        )}

        {showTodosSection && dayTodos.length > 0 && (
          <div className="space-y-1">
            {calendar.activeTab === "all" && (
              <div
                className="flex items-center justify-between px-1 text-[10px] font-medium"
                style={{ color: "var(--kite-w-todo)" }}
              >
                <span>{isEn ? "Tasks" : "待办"}</span>
                <span className="kite-tabular">
                  {dayTodos.filter((t) => t.done).length}/{dayTodos.length}
                </span>
              </div>
            )}
            {dayTodos.map((td) => renderTodoRow(td, false))}
          </div>
        )}

        {!editor &&
          ((calendar.activeTab === "all" && totalDayCount === 0) ||
            (calendar.activeTab === "events" && dayEvents.length === 0) ||
            (calendar.activeTab === "todos" && dayTodos.length === 0)) && (
          <div
            className="text-[11px] py-2.5 text-center"
            style={{ color: "var(--kite-text-muted)" }}
          >
            {calendar.activeTab === "events"
              ? isEn
                ? "No events for selected day"
                : "当日暂无日程安排"
              : calendar.activeTab === "todos"
                ? isEn
                  ? "No tasks for selected day"
                  : "当日暂无待办事项"
                : isEn
                  ? "Nothing scheduled for this day"
                  : "当日暂无日程与待办"}
          </div>
        )}

        {/* 未排期待办折叠区 */}
        {showTodosSection && unscheduledTodos.length > 0 && (
          <div
            className="pt-1 border-t"
            style={{ borderColor: "var(--kite-border-soft)" }}
          >
            <button
              type="button"
              onClick={() => setShowUnscheduled((v) => !v)}
              className="w-full flex items-center justify-between px-1 py-0.5 text-[10.5px] cursor-pointer hover:underline"
              style={{ color: "var(--kite-text-muted)" }}
            >
              <span>
                {isEn
                  ? `Unscheduled tasks (${unscheduledTodos.length})`
                  : `未排期待办（${unscheduledTodos.length}）`}
              </span>
              {showUnscheduled ? (
                <ChevronUp className="w-3 h-3" />
              ) : (
                <ChevronDown className="w-3 h-3" />
              )}
            </button>
            {showUnscheduled && (
              <div className="mt-1 space-y-1">
                {unscheduledTodos.map((td) => renderTodoRow(td, true))}
              </div>
            )}
          </div>
        )}
      {/* 内联新建 / 编辑表单（放在滚动容器内，确保任何窗口高度下都可完整查看并提交） */}
      {editor && (
        <form
          ref={editorFormRef}
          className="mt-1.5 p-2 rounded-[10px] space-y-1.5"
          style={{
            background: "var(--kite-row-bg)",
            border: `1px solid ${
              editor.mode === "event" ? "var(--kite-w-calendar)" : "var(--kite-w-todo)"
            }`,
          }}
          onSubmit={handleSubmitEditor}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              setEditor(null);
            }
          }}
        >
          <div className="flex items-center justify-between text-[10.5px] font-medium">
            <span
              style={{
                color: editor.mode === "event" ? "var(--kite-w-calendar)" : "var(--kite-w-todo)",
              }}
            >
              {editor.mode === "event"
                ? editor.id
                  ? isEn
                    ? "Edit Event"
                    : "编辑日程"
                  : isEn
                    ? "New Event"
                    : "新建日程"
                : editor.id
                  ? isEn
                    ? "Edit Task"
                    : "编辑待办"
                  : isEn
                    ? "New Task"
                    : "新建待办"}
            </span>
            <button
              type="button"
              onClick={() => setEditor(null)}
              className="p-0.5 rounded hover:bg-[var(--kite-surface-hover)] cursor-pointer"
              style={{ color: "var(--kite-text-muted)" }}
            >
              <X className="w-3 h-3" />
            </button>
          </div>

          <input
            autoFocus
            value={editor.mode === "event" ? editor.title : editor.text}
            onChange={(e) =>
              setEditor((cur) =>
                !cur
                  ? null
                  : cur.mode === "event"
                    ? { ...cur, title: e.target.value }
                    : { ...cur, text: e.target.value },
              )
            }
            placeholder={
              editor.mode === "event"
                ? isEn
                  ? "Event title..."
                  : "输入日程标题..."
                : isEn
                  ? "Task title..."
                  : "输入待办内容..."
            }
            className="w-full h-7 px-2 rounded-[7px] text-[11.5px] outline-none"
            style={{
              background: "var(--kite-input-bg)",
              color: "var(--kite-text-primary)",
              border: "var(--kite-border-width) solid var(--kite-border-soft)",
            }}
          />

          <div className="flex items-center gap-1.5 flex-wrap">
            <input
              type="date"
              value={editor.dateKey}
              onChange={(e) =>
                setEditor((cur) => (cur ? { ...cur, dateKey: e.target.value } : null))
              }
              aria-label={isEn ? "Date" : "日期"}
              className="h-6 px-1.5 rounded-[6px] text-[10.5px] outline-none kite-tabular"
              style={{
                background: "var(--kite-input-bg)",
                color: "var(--kite-text-primary)",
                border: "var(--kite-border-width) solid var(--kite-border-soft)",
              }}
            />

            {editor.mode === "event" ? (
              <>
                <label
                  className="inline-flex items-center gap-1 text-[10.5px] cursor-pointer select-none"
                  style={{ color: "var(--kite-text-secondary)" }}
                >
                  <input
                    type="checkbox"
                    checked={editor.allDay}
                    onChange={(e) =>
                      setEditor((cur) =>
                        cur && cur.mode === "event" ? { ...cur, allDay: e.target.checked } : cur,
                      )
                    }
                  />
                  {isEn ? "All day" : "全天"}
                </label>
                {!editor.allDay && (
                  <input
                    type="time"
                    value={editor.time}
                    onChange={(e) =>
                      setEditor((cur) =>
                        cur && cur.mode === "event" ? { ...cur, time: e.target.value } : cur,
                      )
                    }
                    aria-label={isEn ? "Time" : "时间"}
                    className="h-6 px-1.5 rounded-[6px] text-[10.5px] outline-none kite-tabular"
                    style={{
                      background: "var(--kite-input-bg)",
                      color: "var(--kite-text-primary)",
                      border: "var(--kite-border-width) solid var(--kite-border-soft)",
                    }}
                  />
                )}
              </>
            ) : (
              <>
                <button
                  type="button"
                  onClick={() =>
                    setEditor((cur) =>
                      cur && cur.mode === "todo"
                        ? { ...cur, group: cur.group === "must" ? "work" : "must" }
                        : cur,
                    )
                  }
                  className="h-6 px-2 rounded-[6px] text-[10.5px] font-medium cursor-pointer"
                  style={{
                    background: "var(--kite-control-bg)",
                    color:
                      editor.group === "must"
                        ? "var(--kite-w-todo)"
                        : "var(--kite-text-secondary)",
                  }}
                >
                  {editor.group === "must"
                    ? isEn
                      ? "Must"
                      : "必做"
                    : isEn
                      ? "Work"
                      : "推进"}
                </button>
                {editor.dateKey && (
                  <button
                    type="button"
                    onClick={() =>
                      setEditor((cur) =>
                        cur && cur.mode === "todo" ? { ...cur, dateKey: "" } : cur,
                      )
                    }
                    className="h-6 px-1.5 rounded-[6px] text-[10px] hover:underline cursor-pointer"
                    style={{ color: "var(--kite-text-muted)" }}
                  >
                    {isEn ? "Unschedule" : "设为未排期"}
                  </button>
                )}
              </>
            )}
          </div>

          <input
            value={editor.note}
            onChange={(e) =>
              setEditor((cur) => (cur ? { ...cur, note: e.target.value } : null))
            }
            placeholder={isEn ? "Optional note..." : "备注（可选）"}
            className="w-full h-6 px-2 rounded-[6px] text-[10.5px] outline-none"
            style={{
              background: "var(--kite-input-bg)",
              color: "var(--kite-text-secondary)",
              border: "var(--kite-border-width) solid var(--kite-border-soft)",
            }}
          />

          {editor.mode === "event" && (
            <div className="space-y-1.5 pt-0.5">
              <div className="flex items-center gap-1.5 flex-wrap">
                <span
                  className="text-[10.5px] shrink-0"
                  style={{ color: "var(--kite-text-muted)" }}
                >
                  {isEn ? "Repeat" : "重复"}
                </span>
                <select
                  aria-label={isEn ? "Repeat frequency" : "重复频率"}
                  value={editor.repeat}
                  onChange={(e) => {
                    const nextRule = e.target.value as EventRepeatRule;
                    setEditor((cur) => {
                      if (!cur || cur.mode !== "event") return cur;
                      if (nextRule === "yearly") {
                        const anchor = parseDateKey(cur.dateKey || calendar.selectedDateKey);
                        const md = getCalendarMonthDay(anchor, cur.repeatCalendar) ?? {
                          month: anchor.getMonth() + 1,
                          day: anchor.getDate(),
                          isLeap: false,
                        };
                        return {
                          ...cur,
                          repeat: nextRule,
                          repeatMonth: md.month,
                          repeatDay: md.day,
                          repeatIsLeap: md.isLeap,
                        };
                      }
                      return { ...cur, repeat: nextRule };
                    });
                  }}
                  className="h-6 px-1.5 rounded-[6px] text-[10.5px] outline-none cursor-pointer"
                  style={{
                    background: "var(--kite-input-bg)",
                    color: "var(--kite-text-primary)",
                    border: "var(--kite-border-width) solid var(--kite-border-soft)",
                  }}
                >
                  <option value="none" style={{ background: "var(--kite-popover-bg)" }}>
                    {isEn ? "Does not repeat" : "不重复"}
                  </option>
                  <option value="daily" style={{ background: "var(--kite-popover-bg)" }}>
                    {isEn ? "Daily" : "每天"}
                  </option>
                  <option value="weekly" style={{ background: "var(--kite-popover-bg)" }}>
                    {isEn ? "Weekly" : "每周"}
                  </option>
                  <option value="monthly" style={{ background: "var(--kite-popover-bg)" }}>
                    {isEn ? "Monthly" : "每月"}
                  </option>
                  <option value="yearly" style={{ background: "var(--kite-popover-bg)" }}>
                    {isEn ? "Yearly (multi-calendar)" : "每年（支持多历法）"}
                  </option>
                </select>

                {editor.repeat === "yearly" && (
                  <select
                    aria-label={isEn ? "Repeat calendar" : "年度历法"}
                    value={editor.repeatCalendar}
                    onChange={(e) => {
                      const nextCal = e.target.value as RepeatCalendarId;
                      setEditor((cur) => {
                        if (!cur || cur.mode !== "event") return cur;
                        const anchor = parseDateKey(cur.dateKey || calendar.selectedDateKey);
                        const md = getCalendarMonthDay(anchor, nextCal) ?? {
                          month: anchor.getMonth() + 1,
                          day: anchor.getDate(),
                          isLeap: false,
                        };
                        return {
                          ...cur,
                          repeatCalendar: nextCal,
                          repeatMonth: md.month,
                          repeatDay: md.day,
                          repeatIsLeap: md.isLeap,
                        };
                      });
                    }}
                    className="h-6 px-1.5 rounded-[6px] text-[10.5px] outline-none cursor-pointer max-w-[138px]"
                    style={{
                      background: "var(--kite-input-bg)",
                      color: "var(--kite-text-primary)",
                      border: "var(--kite-border-width) solid var(--kite-border-soft)",
                    }}
                  >
                    {REPEAT_CALENDAR_OPTIONS.map((opt) => (
                      <option
                        key={opt.id}
                        value={opt.id}
                        style={{ background: "var(--kite-popover-bg)" }}
                      >
                        {isEn ? opt.labelEn : opt.labelZh}
                      </option>
                    ))}
                  </select>
                )}
              </div>

              {editor.repeat === "yearly" && editor.repeatCalendar !== "gregory" && (
                <div className="flex items-center gap-1.5 flex-wrap">
                  {editor.repeatCalendar === "chinese" ||
                  editor.repeatCalendar === "chinese-hant" ? (
                    <>
                      <select
                        aria-label={isEn ? "Lunar month" : "农历月份"}
                        value={editor.repeatMonth}
                        onChange={(e) => {
                          const m = Number(e.target.value);
                          setEditor((cur) =>
                            cur && cur.mode === "event" ? { ...cur, repeatMonth: m } : cur,
                          );
                        }}
                        className="h-6 px-1.5 rounded-[6px] text-[10.5px] outline-none cursor-pointer"
                        style={{
                          background: "var(--kite-input-bg)",
                          color: "var(--kite-text-primary)",
                          border: "var(--kite-border-width) solid var(--kite-border-soft)",
                        }}
                      >
                        {(editor.repeatCalendar === "chinese-hant"
                          ? LUNAR_MONTH_NAMES_HANT
                          : LUNAR_MONTH_NAMES_ZH
                        )
                          .slice(1)
                          .map((name, idx) => (
                            <option
                              key={idx + 1}
                              value={idx + 1}
                              style={{ background: "var(--kite-popover-bg)" }}
                            >
                              {name}
                            </option>
                          ))}
                      </select>

                      <select
                        aria-label={isEn ? "Lunar day" : "农历日期"}
                        value={Math.min(30, Math.max(1, editor.repeatDay))}
                        onChange={(e) => {
                          const d = Number(e.target.value);
                          setEditor((cur) =>
                            cur && cur.mode === "event" ? { ...cur, repeatDay: d } : cur,
                          );
                        }}
                        className="h-6 px-1.5 rounded-[6px] text-[10.5px] outline-none cursor-pointer"
                        style={{
                          background: "var(--kite-input-bg)",
                          color: "var(--kite-text-primary)",
                          border: "var(--kite-border-width) solid var(--kite-border-soft)",
                        }}
                      >
                        {Array.from({ length: 30 }, (_, idx) => idx + 1).map((dayNum) => (
                          <option
                            key={dayNum}
                            value={dayNum}
                            style={{ background: "var(--kite-popover-bg)" }}
                          >
                            {formatLunarDayCn(dayNum)}
                          </option>
                        ))}
                      </select>

                      <label
                        className="inline-flex items-center gap-1 text-[10px] cursor-pointer select-none"
                        style={{ color: "var(--kite-text-secondary)" }}
                      >
                        <input
                          type="checkbox"
                          checked={editor.repeatIsLeap}
                          onChange={(e) =>
                            setEditor((cur) =>
                              cur && cur.mode === "event"
                                ? { ...cur, repeatIsLeap: e.target.checked }
                                : cur,
                            )
                          }
                        />
                        {editor.repeatCalendar === "chinese-hant" ? "閏月" : isEn ? "Leap" : "闰月"}
                      </label>
                    </>
                  ) : (
                    <>
                      <label
                        className="inline-flex items-center gap-1 text-[10.5px]"
                        style={{ color: "var(--kite-text-secondary)" }}
                      >
                        <span>{isEn ? "M" : "月"}</span>
                        <input
                          type="number"
                          min={1}
                          max={13}
                          value={editor.repeatMonth}
                          onChange={(e) =>
                            setEditor((cur) =>
                              cur && cur.mode === "event"
                                ? { ...cur, repeatMonth: Number(e.target.value) || 1 }
                                : cur,
                            )
                          }
                          className="w-11 h-6 px-1.5 rounded-[6px] text-[10.5px] outline-none kite-tabular"
                          style={{
                            background: "var(--kite-input-bg)",
                            color: "var(--kite-text-primary)",
                            border: "var(--kite-border-width) solid var(--kite-border-soft)",
                          }}
                        />
                      </label>
                      <label
                        className="inline-flex items-center gap-1 text-[10.5px]"
                        style={{ color: "var(--kite-text-secondary)" }}
                      >
                        <span>{isEn ? "D" : "日"}</span>
                        <input
                          type="number"
                          min={1}
                          max={31}
                          value={editor.repeatDay}
                          onChange={(e) =>
                            setEditor((cur) =>
                              cur && cur.mode === "event"
                                ? { ...cur, repeatDay: Number(e.target.value) || 1 }
                                : cur,
                            )
                          }
                          className="w-11 h-6 px-1.5 rounded-[6px] text-[10.5px] outline-none kite-tabular"
                          style={{
                            background: "var(--kite-input-bg)",
                            color: "var(--kite-text-primary)",
                            border: "var(--kite-border-width) solid var(--kite-border-soft)",
                          }}
                        />
                      </label>
                    </>
                  )}
                </div>
              )}
            </div>
          )}

          <div className="flex items-center justify-end gap-1.5 pt-0.5">
            <button
              type="button"
              onClick={() => setEditor(null)}
              className="px-2.5 h-6 rounded-[6px] text-[11px] hover:bg-[var(--kite-surface-hover)] cursor-pointer"
              style={{ color: "var(--kite-text-secondary)" }}
            >
              {isEn ? "Cancel" : "取消"}
            </button>
            <button
              type="submit"
              className="px-3 h-6 rounded-[6px] text-[11px] font-medium text-white cursor-pointer"
              style={{
                background:
                  editor.mode === "event" ? "var(--kite-w-calendar)" : "var(--kite-w-todo)",
              }}
            >
              {editor.id ? (isEn ? "Save" : "保存") : isEn ? "Add" : "创建"}
            </button>
          </div>
        </form>
      )}
      </div>
      </div>

      {/* 底部创建入口（始终固定在浮层底部） */}
      <div
        className="mt-1.5 pt-1.5 border-t flex items-center justify-between gap-2 shrink-0"
        style={{ borderColor: "var(--kite-border-soft)" }}
      >
        <div className="flex items-center gap-3">
          <button
            type="button"
            onClick={openNewEvent}
            className="inline-flex items-center gap-1 text-[11px] font-medium hover:underline cursor-pointer"
            style={{ color: "var(--kite-w-calendar)" }}
          >
            <Plus className="w-3 h-3" />
            {isEn ? "Event" : "新建日程"}
          </button>
          <button
            type="button"
            onClick={openNewTodo}
            className="inline-flex items-center gap-1 text-[11px] font-medium hover:underline cursor-pointer"
            style={{ color: "var(--kite-w-todo)" }}
          >
            <Plus className="w-3 h-3" />
            {isEn ? "Task" : "新建待办"}
          </button>
        </div>

        <span
          className="text-[10px] kite-tabular"
          style={{ color: "var(--kite-text-muted)" }}
        >
          {isEn
            ? `${dayEvents.length}E · ${dayTodos.filter((t) => !t.done).length}T`
            : `${dayEvents.length}日程 · ${dayTodos.filter((t) => !t.done).length}待办`}
        </span>
      </div>
    </div>
  );
};
