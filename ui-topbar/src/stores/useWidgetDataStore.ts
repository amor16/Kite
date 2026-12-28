import { useSyncExternalStore } from "react";
import {
  formatCalendarMonthDayLabel,
  getCalendarMonthDay,
  isValidRepeatCalendar,
  isValidSecondaryCalendar,
  type RepeatCalendarId,
  type SecondaryCalendarId,
} from "../lib/calendarSystems";

const STORAGE_KEY = "kite.widgets.data.v1";

export type CalendarTab = "all" | "events" | "todos";
export type EventRepeatRule = "none" | "daily" | "weekly" | "monthly" | "yearly";

export interface MilestoneItem {
  id: string;
  label: string;
  days: number;
  kind: "pink" | "amber";
  /** 目标或起始日期 YYYY-MM-DD（配置后按当日动态计算「还有 X 天 / 已过 X 天」） */
  targetDate?: string;
}

export interface CalendarEventItem {
  id: string;
  dateKey: string; // YYYY-MM-DD（起始/锚点日期）
  time: string; // HH:mm，全天事件为空串或忽略
  title: string;
  allDay?: boolean;
  note?: string;
  done?: boolean;
  /** 重复规则：不重复 / 每天 / 每周 / 每月 / 每年 */
  repeat?: EventRepeatRule;
  /** 按哪种历法匹配「每年」（仅 repeat === "yearly" 生效，默认 "gregory"） */
  repeatCalendar?: RepeatCalendarId;
  /** 每年重复时的目标月份（如农历 2） */
  repeatMonth?: number;
  /** 每年重复时的目标日期（如农历初二为 2） */
  repeatDay?: number;
  /** 针对农历闰月的标记 */
  repeatIsLeap?: boolean;
  /** 重复日程按天记录完成态（YYYY-MM-DD） */
  completedDates?: string[];
}

export interface TodoItem {
  id: string;
  group: "must" | "work";
  text: string;
  done: boolean;
  /** 绑定日期 YYYY-MM-DD；为空表示未排期/随时待办 */
  dateKey?: string;
  note?: string;
}

export interface ClipboardItem {
  id: string;
  text: string;
  timestamp: number;
}

export interface SmtcSession {
  id: string;
  label: string;
  title: string;
  artist: string;
  isPlaying: boolean;
  iconUrl?: string | null;
}

export interface AvailableAppItem {
  id: string;
  name: string;
  path: string;
  iconUrl?: string | null;
}

export interface SysmonData {
  cpuPercent: number;
  memUsedGb: number;
  memTotalGb: number;
  memPercent: number;
  freqGhz: string;
  cores: number;
  upSpeed: string;
  downSpeed: string;
  argusInstalled: boolean;
}

export interface WifiNetworkItem {
  ssid: string;
  signal: number;
  secured: boolean;
  connected: boolean;
  hasProfile: boolean;
  auth: string;
}

export interface BluetoothDeviceItem {
  id: string;
  name: string;
  connected: boolean;
  kind: "audio" | "mouse" | "keyboard" | "phone" | "computer" | "peripheral" | "other";
  isLe: boolean;
}

export interface ControlsData {
  brightness: number;
  brightnessSupported: boolean;
  volume: number;
  muted: boolean;
  wifi: boolean;
  wifiSupported: boolean;
  wifiConnected: boolean;
  wifiSsid: string | null;
  wifiSignal: number;
  bluetooth: boolean;
  bluetoothSupported: boolean;
  dnd: boolean;
  keepAwake: boolean;
  hasBattery: boolean;
  batteryPercent: number;
  batteryCharging: boolean;
  batteryPlugged: boolean;
  batterySaver: boolean;
  batteryRemainingMin: number | null;
}

export interface WidgetDataSnapshot {
  countdown: {
    offWorkHour: number;
    offWorkMinute: number;
    milestones: MilestoneItem[];
  };
  calendar: {
    selectedDateKey: string;
    monthExpanded: boolean;
    secondaryCalendar: SecondaryCalendarId;
    activeTab: CalendarTab;
    events: CalendarEventItem[];
  };
  todos: TodoItem[];
  scratchpad: {
    text: string;
  };
  clipboard: {
    items: ClipboardItem[];
    pinnedTexts: string[];
  };
  music: {
    connected: boolean;
    hasSession: boolean;
    isCached: boolean;
    sourceLabel: string;
    sourceAppPath: string | null;
    launchStatus: "" | "starting" | "no_smtc";
    sessions: SmtcSession[];
    activeSessionId: string | null;
    title: string;
    artist: string;
    album: string;
    coverUrl: string | null;
    isPlaying: boolean;
    positionSec: number;
    durationSec: number;
    volume: number;
    muted: boolean;
    shuffle: boolean;
    repeatMode: "none" | "list" | "track";
  };
  availableApps: AvailableAppItem[];
  sysmon: SysmonData;
  weather: {
    city: string;
    temp: number;
    condition: string;
    aqi: number;
    aqiLabel: string;
    humidity: number;
    wind: string;
    hourly: { hour: string; temp: number; icon: "sun" | "cloud" | "moon" }[];
  };
  controls: ControlsData;
  wifiNetworks: {
    items: WifiNetworkItem[];
    loading: boolean;
    busySsid: string | null;
    error: string | null;
  };
  bluetoothDevices: {
    items: BluetoothDeviceItem[];
    loading: boolean;
  };
  translate: {
    direction: "en2zh" | "zh2en";
    input: string;
    output: string;
  };
}

function todayKey(d = new Date()): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

function createDefaultData(): WidgetDataSnapshot {
  const today = todayKey();
  return {
    countdown: {
      offWorkHour: 18,
      offWorkMinute: 0,
      milestones: [],
    },
    calendar: {
      selectedDateKey: today,
      monthExpanded: false,
      secondaryCalendar: "chinese",
      activeTab: "all",
      events: [],
    },
    todos: [],
    scratchpad: {
      text: "",
    },
    clipboard: {
      items: [],
      pinnedTexts: [],
    },
    music: {
      connected: false,
      hasSession: false,
      isCached: false,
      sourceLabel: "",
      sourceAppPath: null,
      launchStatus: "",
      sessions: [],
      activeSessionId: null,
      title: "",
      artist: "",
      album: "",
      coverUrl: null,
      isPlaying: false,
      positionSec: 0,
      durationSec: 0,
      volume: 50,
      muted: false,
      shuffle: false,
      repeatMode: "none",
    },
    availableApps: [],
    sysmon: {
      cpuPercent: 0,
      memUsedGb: 0,
      memTotalGb: 0,
      memPercent: 0,
      freqGhz: "—",
      cores: 0,
      upSpeed: "0 KB/s",
      downSpeed: "0 KB/s",
      argusInstalled: false,
    },
    weather: {
      city: "本地",
      temp: 16,
      condition: "晴朗",
      aqi: 38,
      aqiLabel: "良",
      humidity: 46,
      wind: "东北风 2级",
      hourly: [
        { hour: "14时", temp: 17, icon: "sun" },
        { hour: "16时", temp: 16, icon: "sun" },
        { hour: "18时", temp: 13, icon: "moon" },
        { hour: "20时", temp: 11, icon: "moon" },
      ],
    },
    controls: {
      brightness: 80,
      brightnessSupported: false,
      volume: 50,
      muted: false,
      wifi: false,
      wifiSupported: false,
      wifiConnected: false,
      wifiSsid: null,
      wifiSignal: 0,
      bluetooth: false,
      bluetoothSupported: false,
      dnd: false,
      keepAwake: false,
      hasBattery: false,
      batteryPercent: 100,
      batteryCharging: false,
      batteryPlugged: true,
      batterySaver: false,
      batteryRemainingMin: null,
    },
    wifiNetworks: {
      items: [],
      loading: false,
      busySsid: null,
      error: null,
    },
    bluetoothDevices: {
      items: [],
      loading: false,
    },
    translate: {
      direction: "en2zh",
      input: "debounce",
      output: "防抖动 (v. / n.)",
    },
  };
}

function parseKeyToLocalDate(dateKey: string): Date | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateKey);
  if (!match) return null;
  const y = Number(match[1]);
  const m = Number(match[2]);
  const d = Number(match[3]);
  const dt = new Date(y, m - 1, d, 12, 0, 0);
  if (dt.getFullYear() !== y || dt.getMonth() !== m - 1 || dt.getDate() !== d) {
    return null;
  }
  return dt;
}

const VALID_REPEAT_RULES = new Set<EventRepeatRule>([
  "none",
  "daily",
  "weekly",
  "monthly",
  "yearly",
]);

function normalizeRepeatRule(rule: unknown): EventRepeatRule {
  return typeof rule === "string" && VALID_REPEAT_RULES.has(rule as EventRepeatRule)
    ? (rule as EventRepeatRule)
    : "none";
}

/** 判断某日程在指定日期（YYYY-MM-DD）是否出现 */
export function doesEventOccurOnDate(ev: CalendarEventItem, targetDateKey: string): boolean {
  const repeat = normalizeRepeatRule(ev.repeat);
  if (repeat === "none") {
    return ev.dateKey === targetDateKey;
  }
  const target = parseKeyToLocalDate(targetDateKey);
  if (!target) return false;

  if (repeat === "yearly") {
    const calId: RepeatCalendarId = isValidRepeatCalendar(ev.repeatCalendar)
      ? ev.repeatCalendar
      : "gregory";
    const anchor = parseKeyToLocalDate(ev.dateKey);
    const fallbackAnchor = anchor ? getCalendarMonthDay(anchor, calId) : null;
    const expectedMonth = ev.repeatMonth ?? fallbackAnchor?.month;
    const expectedDay = ev.repeatDay ?? fallbackAnchor?.day;
    const expectedLeap =
      ev.repeatIsLeap !== undefined ? Boolean(ev.repeatIsLeap) : Boolean(fallbackAnchor?.isLeap);
    if (!expectedMonth || !expectedDay) return ev.dateKey === targetDateKey;
    const cur = getCalendarMonthDay(target, calId);
    if (!cur) return false;
    if (calId === "chinese" || calId === "chinese-hant") {
      return (
        cur.month === expectedMonth &&
        cur.day === expectedDay &&
        cur.isLeap === expectedLeap
      );
    }
    return cur.month === expectedMonth && cur.day === expectedDay;
  }

  // daily / weekly / monthly：自起始日期（含）起重复
  if (targetDateKey < ev.dateKey) return false;
  const anchor = parseKeyToLocalDate(ev.dateKey);
  if (!anchor) return false;

  if (repeat === "daily") return true;
  if (repeat === "weekly") return target.getDay() === anchor.getDay();
  if (repeat === "monthly") return target.getDate() === anchor.getDate();
  return false;
}

/** 判断日程在指定日期是否已完成 */
export function isEventDoneOnDate(ev: CalendarEventItem, dateKey: string): boolean {
  const repeat = normalizeRepeatRule(ev.repeat);
  if (repeat === "none") return Boolean(ev.done);
  return Array.isArray(ev.completedDates) && ev.completedDates.includes(dateKey);
}

/** 生成日程列表里的简洁重复标签 */
export function formatEventRepeatBadge(
  ev: CalendarEventItem,
  locale: "zh-CN" | "en",
): string | null {
  const repeat = normalizeRepeatRule(ev.repeat);
  if (repeat === "none") return null;
  const isEn = locale === "en";
  if (repeat === "daily") return isEn ? "Daily" : "每天";
  if (repeat === "weekly") {
    const anchor = parseKeyToLocalDate(ev.dateKey);
    const wZh = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
    const wEn = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    return anchor
      ? isEn
        ? `Weekly · ${wEn[anchor.getDay()]}`
        : `每${wZh[anchor.getDay()]}`
      : isEn
        ? "Weekly"
        : "每周";
  }
  if (repeat === "monthly") {
    const anchor = parseKeyToLocalDate(ev.dateKey);
    return anchor
      ? isEn
        ? `Monthly · ${anchor.getDate()}`
        : `每月${anchor.getDate()}日`
      : isEn
        ? "Monthly"
        : "每月";
  }
  const calId: RepeatCalendarId = isValidRepeatCalendar(ev.repeatCalendar)
    ? ev.repeatCalendar
    : "gregory";
  const anchor = parseKeyToLocalDate(ev.dateKey);
  const fallback = anchor ? getCalendarMonthDay(anchor, calId) : null;
  const m = ev.repeatMonth ?? fallback?.month;
  const d = ev.repeatDay ?? fallback?.day;
  const isLeap = ev.repeatIsLeap !== undefined ? Boolean(ev.repeatIsLeap) : Boolean(fallback?.isLeap);
  if (!m || !d) return isEn ? "Yearly" : "每年";
  const label = formatCalendarMonthDayLabel(calId, m, d, isLeap, locale);
  return isEn ? `Yearly · ${label}` : `每年 ${label}`;
}

function sanitizeEventItem(ev: CalendarEventItem): CalendarEventItem {
  const repeat = normalizeRepeatRule(ev.repeat);
  const repeatCalendar: RepeatCalendarId | undefined =
    repeat === "yearly"
      ? isValidRepeatCalendar(ev.repeatCalendar)
        ? ev.repeatCalendar
        : "gregory"
      : undefined;
  const anchor = parseKeyToLocalDate(ev.dateKey);
  const fallback =
    repeat === "yearly" && repeatCalendar && anchor
      ? getCalendarMonthDay(anchor, repeatCalendar)
      : null;
  return {
    ...ev,
    allDay: Boolean(ev.allDay),
    done: Boolean(ev.done),
    note: typeof ev.note === "string" && ev.note ? ev.note : undefined,
    repeat: repeat === "none" ? undefined : repeat,
    repeatCalendar,
    repeatMonth:
      repeat === "yearly"
        ? typeof ev.repeatMonth === "number" && ev.repeatMonth >= 1
          ? ev.repeatMonth
          : fallback?.month
        : undefined,
    repeatDay:
      repeat === "yearly"
        ? typeof ev.repeatDay === "number" && ev.repeatDay >= 1
          ? ev.repeatDay
          : fallback?.day
        : undefined,
    repeatIsLeap:
      repeat === "yearly" && (repeatCalendar === "chinese" || repeatCalendar === "chinese-hant")
        ? ev.repeatIsLeap !== undefined
          ? Boolean(ev.repeatIsLeap)
          : Boolean(fallback?.isLeap)
        : undefined,
    completedDates:
      repeat !== "none" && Array.isArray(ev.completedDates)
        ? ev.completedDates.filter((k): k is string => typeof k === "string" && k.length > 0)
        : undefined,
  };
}

function mergeCalendarState(
  base: WidgetDataSnapshot["calendar"],
  incoming?: Partial<WidgetDataSnapshot["calendar"]>,
): WidgetDataSnapshot["calendar"] {
  if (!incoming) return base;
  const nextSecondary = isValidSecondaryCalendar(incoming.secondaryCalendar)
    ? incoming.secondaryCalendar
    : base.secondaryCalendar;
  const nextTab: CalendarTab =
    incoming.activeTab === "all" || incoming.activeTab === "events" || incoming.activeTab === "todos"
      ? incoming.activeTab
      : base.activeTab;
  const nextEvents = Array.isArray(incoming.events)
    ? incoming.events.map(sanitizeEventItem)
    : base.events;
  return {
    ...base,
    ...incoming,
    secondaryCalendar: nextSecondary,
    activeTab: nextTab,
    events: nextEvents,
  };
}

function mergeTodosState(base: TodoItem[], incoming?: unknown): TodoItem[] {
  if (!Array.isArray(incoming)) return base;
  return incoming
    .filter((t): t is TodoItem => Boolean(t && typeof t === "object" && "id" in t && "text" in t))
    .map((t) => ({
      id: String(t.id),
      group: t.group === "work" ? "work" : "must",
      text: String(t.text),
      done: Boolean(t.done),
      dateKey: typeof t.dateKey === "string" && t.dateKey ? t.dateKey : undefined,
      note: typeof t.note === "string" && t.note ? t.note : undefined,
    }));
}

function loadSaved(): WidgetDataSnapshot {
  const def = createDefaultData();
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return def;
    const parsed = JSON.parse(raw) as Partial<WidgetDataSnapshot>;
    return {
      ...def,
      ...parsed,
      countdown: { ...def.countdown, ...(parsed.countdown ?? {}) },
      calendar: mergeCalendarState(def.calendar, parsed.calendar),
      todos: mergeTodosState(def.todos, parsed.todos),
      scratchpad: { ...def.scratchpad, ...(parsed.scratchpad ?? {}) },
      clipboard: { ...def.clipboard, ...(parsed.clipboard ?? {}) },
      controls: { ...def.controls, ...(parsed.controls ?? {}) },
      translate: { ...def.translate, ...(parsed.translate ?? {}) },
    };
  } catch {
    return def;
  }
}

let state: WidgetDataSnapshot = loadSaved();
const listeners = new Set<() => void>();

function emit() {
  for (const fn of listeners) fn();
}

function persistAndSync(next: WidgetDataSnapshot, broadcast = true) {
  state = next;
  // 仅持久化用户配置/内容类字段，不把高频系统指标写入 localStorage
  const toSave = {
    countdown: next.countdown,
    calendar: next.calendar,
    todos: next.todos,
    scratchpad: next.scratchpad,
    clipboard: { ...next.clipboard, items: next.clipboard.items.slice(0, 15) },
    controls: { dnd: next.controls.dnd },
    translate: next.translate,
  };
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(toSave));
  } catch {
    // 忽略
  }
  if (broadcast) {
    window.chrome?.webview?.postMessage({
      type: "widget_sync",
      channel: "data",
      data: toSave,
    });
  }
  emit();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function getSnapshot(): WidgetDataSnapshot {
  return state;
}

// ===== 倒计时与纪念日 =====
export function setOffWorkTime(hour: number, minute: number) {
  persistAndSync({
    ...state,
    countdown: { ...state.countdown, offWorkHour: hour, offWorkMinute: minute },
  });
}

export function addMilestone(
  label: string,
  days: number,
  kind: "pink" | "amber",
  targetDate?: string,
) {
  const trimmed = label.trim();
  if (!trimmed) return;
  const cleanDate = targetDate?.trim() || undefined;
  const item: MilestoneItem = {
    id: `ms_${Date.now()}`,
    label: trimmed,
    days,
    kind,
    ...(cleanDate ? { targetDate: cleanDate } : {}),
  };
  persistAndSync({
    ...state,
    countdown: {
      ...state.countdown,
      milestones: [...state.countdown.milestones, item],
    },
  });
}

export function removeMilestone(id: string) {
  persistAndSync({
    ...state,
    countdown: {
      ...state.countdown,
      milestones: state.countdown.milestones.filter((m) => m.id !== id),
    },
  });
}

// ===== 日历（一体化日程 + 待办 + 多历法）=====
export function selectCalendarDate(dateKey: string) {
  persistAndSync({
    ...state,
    calendar: { ...state.calendar, selectedDateKey: dateKey },
  });
}

export function toggleCalendarMonthExpanded() {
  persistAndSync({
    ...state,
    calendar: { ...state.calendar, monthExpanded: !state.calendar.monthExpanded },
  });
}

export function setSecondaryCalendar(secondaryCalendar: SecondaryCalendarId) {
  if (!isValidSecondaryCalendar(secondaryCalendar)) return;
  persistAndSync({
    ...state,
    calendar: { ...state.calendar, secondaryCalendar },
  });
}

export function setCalendarTab(activeTab: CalendarTab) {
  if (state.calendar.activeTab === activeTab) return;
  persistAndSync({
    ...state,
    calendar: { ...state.calendar, activeTab },
  });
}

export function addCalendarEvent(
  dateKey: string,
  time: string,
  title: string,
  options?: {
    allDay?: boolean;
    note?: string;
    repeat?: EventRepeatRule;
    repeatCalendar?: RepeatCalendarId;
    repeatMonth?: number;
    repeatDay?: number;
    repeatIsLeap?: boolean;
  },
) {
  const clean = title.trim();
  if (!clean) return;
  const allDay = Boolean(options?.allDay);
  const note = options?.note?.trim() || undefined;
  const id = `ev_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
  const item = sanitizeEventItem({
    id,
    dateKey,
    time: allDay ? "" : time.trim() || "09:30",
    title: clean,
    allDay,
    note,
    done: false,
    repeat: options?.repeat,
    repeatCalendar: options?.repeatCalendar,
    repeatMonth: options?.repeatMonth,
    repeatDay: options?.repeatDay,
    repeatIsLeap: options?.repeatIsLeap,
  });
  persistAndSync({
    ...state,
    calendar: {
      ...state.calendar,
      events: [...state.calendar.events, item],
    },
  });
}

export function updateCalendarEvent(
  id: string,
  patch: Partial<
    Pick<
      CalendarEventItem,
      | "dateKey"
      | "time"
      | "title"
      | "allDay"
      | "note"
      | "done"
      | "repeat"
      | "repeatCalendar"
      | "repeatMonth"
      | "repeatDay"
      | "repeatIsLeap"
    >
  >,
) {
  persistAndSync({
    ...state,
    calendar: {
      ...state.calendar,
      events: state.calendar.events.map((ev) => {
        if (ev.id !== id) return ev;
        const nextTitle = patch.title !== undefined ? patch.title.trim() || ev.title : ev.title;
        const nextAllDay = patch.allDay !== undefined ? Boolean(patch.allDay) : Boolean(ev.allDay);
        const nextTime = nextAllDay
          ? ""
          : patch.time !== undefined
            ? patch.time.trim() || "09:30"
            : ev.time || "09:30";
        const nextNote =
          patch.note !== undefined ? patch.note.trim() || undefined : ev.note;
        const nextRepeat = patch.repeat !== undefined ? patch.repeat : ev.repeat;
        return sanitizeEventItem({
          ...ev,
          dateKey: patch.dateKey ?? ev.dateKey,
          title: nextTitle,
          allDay: nextAllDay,
          time: nextTime,
          note: nextNote,
          done: patch.done !== undefined ? Boolean(patch.done) : Boolean(ev.done),
          repeat: nextRepeat,
          repeatCalendar:
            "repeatCalendar" in patch ? patch.repeatCalendar : ev.repeatCalendar,
          repeatMonth: "repeatMonth" in patch ? patch.repeatMonth : ev.repeatMonth,
          repeatDay: "repeatDay" in patch ? patch.repeatDay : ev.repeatDay,
          repeatIsLeap: "repeatIsLeap" in patch ? patch.repeatIsLeap : ev.repeatIsLeap,
        });
      }),
    },
  });
}

export function toggleCalendarEventDone(id: string, dateKey?: string) {
  persistAndSync({
    ...state,
    calendar: {
      ...state.calendar,
      events: state.calendar.events.map((ev) => {
        if (ev.id !== id) return ev;
        const repeat = normalizeRepeatRule(ev.repeat);
        if (repeat === "none") {
          return { ...ev, done: !ev.done };
        }
        const key = dateKey || state.calendar.selectedDateKey;
        const prev = Array.isArray(ev.completedDates) ? ev.completedDates : [];
        const exists = prev.includes(key);
        return {
          ...ev,
          completedDates: exists ? prev.filter((k) => k !== key) : [...prev, key],
        };
      }),
    },
  });
}

export function removeCalendarEvent(id: string) {
  persistAndSync({
    ...state,
    calendar: {
      ...state.calendar,
      events: state.calendar.events.filter((e) => e.id !== id),
    },
  });
}

export function jumpCalendarToToday() {
  persistAndSync({
    ...state,
    calendar: { ...state.calendar, selectedDateKey: todayKey() },
  });
}

// ===== 待办（已并入日历组件统一管理）=====
export function toggleTodoItem(id: string) {
  persistAndSync({
    ...state,
    todos: state.todos.map((t) => (t.id === id ? { ...t, done: !t.done } : t)),
  });
}

export function addTodoItem(
  text: string,
  group: "must" | "work" = "must",
  options?: { dateKey?: string; note?: string },
) {
  const clean = text.trim();
  if (!clean) return;
  const dateKey = options?.dateKey?.trim() || undefined;
  const note = options?.note?.trim() || undefined;
  const id = `td_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
  persistAndSync({
    ...state,
    todos: [...state.todos, { id, group, text: clean, done: false, dateKey, note }],
  });
}

export function updateTodoItem(
  id: string,
  patch: Partial<Pick<TodoItem, "text" | "group" | "done" | "dateKey" | "note">>,
) {
  persistAndSync({
    ...state,
    todos: state.todos.map((t) => {
      if (t.id !== id) return t;
      const nextText = patch.text !== undefined ? patch.text.trim() || t.text : t.text;
      const nextDateKey =
        "dateKey" in patch ? patch.dateKey?.trim() || undefined : t.dateKey;
      const nextNote = "note" in patch ? patch.note?.trim() || undefined : t.note;
      return {
        ...t,
        text: nextText,
        group: patch.group ?? t.group,
        done: patch.done !== undefined ? Boolean(patch.done) : t.done,
        dateKey: nextDateKey,
        note: nextNote,
      };
    }),
  });
}

export function removeTodoItem(id: string) {
  persistAndSync({
    ...state,
    todos: state.todos.filter((t) => t.id !== id),
  });
}

// ===== 速记 =====
export function setScratchpadText(text: string) {
  persistAndSync({
    ...state,
    scratchpad: { text },
  });
}

// ===== 剪贴板 =====
export function togglePinClipboardText(text: string) {
  const exists = state.clipboard.pinnedTexts.includes(text);
  const pinnedTexts = exists
    ? state.clipboard.pinnedTexts.filter((t) => t !== text)
    : [text, ...state.clipboard.pinnedTexts];
  persistAndSync({
    ...state,
    clipboard: { ...state.clipboard, pinnedTexts },
  });
}

export function copyClipboardText(text: string) {
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "clipboard_copy",
    text,
  });
  navigator.clipboard?.writeText?.(text).catch(() => {});
}

// ===== 音乐播放器 =====
export function setAvailableApps(apps: AvailableAppItem[]) {
  state = { ...state, availableApps: apps };
  emit();
}

export function sendMusicCommand(command: "play_pause" | "prev" | "next") {
  const m = state.music;
  if (command === "play_pause" && m.hasSession) {
    state = { ...state, music: { ...m, isPlaying: !m.isPlaying } };
    emit();
  }
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_command",
    command,
  });
}

export function selectMusicApp(app: { id?: string; name: string; path: string }) {
  const m = state.music;
  const sameSource = m.sourceLabel === app.name || m.sourceAppPath === app.path;
  state = {
    ...state,
    music: {
      ...m,
      hasSession: false,
      activeSessionId: null,
      isPlaying: false,
      isCached: true,
      sourceLabel: app.name,
      sourceAppPath: app.path,
      title: sameSource ? m.title : "",
      artist: sameSource ? m.artist : "",
      album: sameSource ? m.album : "",
      coverUrl: sameSource ? m.coverUrl : null,
      positionSec: sameSource ? m.positionSec : 0,
      durationSec: sameSource ? m.durationSec : 0,
    },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_select_app",
    text: app.path,
    command: app.name,
  });
}

export function launchMusicSource() {
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_launch_source",
  });
}

export function openMusicSource() {
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_open_source",
  });
}

export function openMusicGuideUrl(url: string) {
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_open_guide_url",
    text: url,
  });
}

export function selectMusicSession(sessionId: string) {
  const found = state.music.sessions.find((s) => s.id === sessionId);
  if (found) {
    state = {
      ...state,
      music: {
        ...state.music,
        activeSessionId: found.id,
        title: found.title || state.music.title,
        artist: found.artist || state.music.artist,
        isPlaying: found.isPlaying,
      },
    };
    emit();
  }
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_select_session",
    sessionId,
  });
}

export function seekMusic(positionSec: number) {
  const clamped = Math.max(0, Math.round(positionSec));
  state = {
    ...state,
    music: { ...state.music, positionSec: clamped },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_seek",
    value: clamped,
  });
}

export function setMusicVolume(volume: number) {
  const clamped = Math.max(0, Math.min(100, Math.round(volume)));
  state = { ...state, music: { ...state.music, volume: clamped, muted: clamped === 0 } };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_volume",
    value: clamped,
  });
}

export function toggleMusicMute() {
  state = { ...state, music: { ...state.music, muted: !state.music.muted } };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_toggle_mute",
  });
}

export function toggleMusicShuffle() {
  state = {
    ...state,
    music: { ...state.music, shuffle: !state.music.shuffle },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_toggle_shuffle",
  });
}

export function cycleMusicRepeat() {
  const cur = state.music.repeatMode;
  const next: "none" | "list" | "track" =
    cur === "none" ? "list" : cur === "list" ? "track" : "none";
  state = {
    ...state,
    music: { ...state.music, repeatMode: next },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "smtc_cycle_repeat",
  });
}

export function openArgus() {
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "open_argus",
  });
}

// ===== 快捷控制（真实系统调用 + Kite 本地勿扰） =====
export function setSystemBrightness(val: number) {
  const clamped = Math.max(0, Math.min(100, Math.round(val)));
  state = { ...state, controls: { ...state.controls, brightness: clamped } };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_set_brightness",
    value: clamped,
  });
}

export function setSystemVolume(val: number) {
  const clamped = Math.max(0, Math.min(100, Math.round(val)));
  state = {
    ...state,
    controls: {
      ...state.controls,
      volume: clamped,
      muted: clamped === 0 ? true : false,
    },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_set_volume",
    value: clamped,
  });
}

export function toggleSystemMute() {
  state = { ...state, controls: { ...state.controls, muted: !state.controls.muted } };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_toggle_mute",
  });
}

export function setSystemWifi(on: boolean) {
  state = {
    ...state,
    controls: {
      ...state.controls,
      wifi: on,
      ...(on ? {} : { wifiConnected: false, wifiSsid: null, wifiSignal: 0 }),
    },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_set_wifi",
    value: on ? 1 : 0,
  });
}

export function setSystemBluetooth(on: boolean) {
  state = { ...state, controls: { ...state.controls, bluetooth: on } };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_set_bluetooth",
    value: on ? 1 : 0,
  });
}

export function setSystemKeepAwake(on: boolean) {
  state = { ...state, controls: { ...state.controls, keepAwake: on } };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_set_keep_awake",
    value: on ? 1 : 0,
  });
}

export function toggleLocalDnd() {
  const nextDnd = !state.controls.dnd;
  persistAndSync({
    ...state,
    controls: { ...state.controls, dnd: nextDnd },
  });
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_set_dnd",
    value: nextDnd ? 1 : 0,
  });
}

export function openSystemSettings(
  target: "notifications" | "wifi" | "bluetooth" | "sound" | "display" | "battery",
) {
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_open_settings",
    command: target,
  });
}

export function refreshWifiNetworks() {
  state = {
    ...state,
    wifiNetworks: { ...state.wifiNetworks, loading: true, error: null },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "wifi_refresh",
  });
}

export function connectWifiNetwork(ssid: string, password?: string) {
  state = {
    ...state,
    wifiNetworks: { ...state.wifiNetworks, busySsid: ssid, error: null },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "wifi_connect",
    text: ssid,
    ...(password ? { command: password } : {}),
  });
}

export function disconnectWifiNetwork() {
  state = {
    ...state,
    wifiNetworks: { ...state.wifiNetworks, busySsid: "__disconnect__", error: null },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "wifi_disconnect",
  });
}

export function refreshBluetoothDevices() {
  state = {
    ...state,
    bluetoothDevices: { ...state.bluetoothDevices, loading: true },
  };
  emit();
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "bluetooth_refresh",
  });
}

// ===== 快捷翻译 =====
const DICT_EN2ZH: Record<string, string> = {
  debounce: "防抖动 (v. / n.)",
  throttle: "节流 (v. / n.)",
  closure: "闭包 (n.)",
  latency: "延迟 (n.)",
  concurrent: "并发的 (adj.)",
  hydration: "水合 / 注水激活 (n.)",
  capsule: "胶囊 / 悬浮药丸 (n.)",
  widget: "微件 / 桌面组件 (n.)",
  clipboard: "剪贴板 (n.)",
  async: "异步的 (adj.)",
};

const DICT_ZH2EN: Record<string, string> = {
  防抖: "debounce (v. / n.)",
  节流: "throttle (v. / n.)",
  灵动岛: "Dynamic Island",
  剪贴板: "Clipboard",
  异步: "asynchronous (adj.)",
  组件: "widget / component",
};

export function translateQuick(input: string, direction = state.translate.direction) {
  const clean = input.trim();
  let output = "";
  if (clean) {
    const key = clean.toLowerCase();
    if (direction === "en2zh") {
      output = DICT_EN2ZH[key] ?? `「${clean}」· 本地词典暂无精确释义（支持常用开发术语）`;
    } else {
      output = DICT_ZH2EN[clean] ?? `"${clean}" · Local glossary match pending`;
    }
  }
  persistAndSync({
    ...state,
    translate: { direction, input, output },
  });
}

export function toggleTranslateDirection() {
  const nextDir = state.translate.direction === "en2zh" ? "zh2en" : "en2zh";
  translateQuick(state.translate.input, nextDir);
}

// ===== 接收 Rust 原生与跨 WebView 同步 =====
export function handleWidgetDataHostMessage(msg: Record<string, unknown>) {
  if (msg.type === "widget_sync" && msg.channel === "data" && msg.data) {
    const incoming = msg.data as Partial<WidgetDataSnapshot>;
    state = {
      ...state,
      ...incoming,
      countdown: { ...state.countdown, ...(incoming.countdown ?? {}) },
      calendar: mergeCalendarState(state.calendar, incoming.calendar),
      todos: mergeTodosState(state.todos, incoming.todos),
      scratchpad: { ...state.scratchpad, ...(incoming.scratchpad ?? {}) },
      clipboard: { ...state.clipboard, ...(incoming.clipboard ?? {}) },
      controls: { ...state.controls, ...(incoming.controls ?? {}) },
      translate: { ...state.translate, ...(incoming.translate ?? {}) },
    };
    emit();
    return;
  }

  if (msg.type === "clipboard_update" && Array.isArray(msg.items)) {
    const items = msg.items as ClipboardItem[];
    if (items.length > 0) {
      state = {
        ...state,
        clipboard: { ...state.clipboard, items },
      };
      emit();
    }
    return;
  }

  if (msg.type === "sysmon_update") {
    state = {
      ...state,
      sysmon: {
        ...state.sysmon,
        cpuPercent: typeof msg.cpuPercent === "number" ? msg.cpuPercent : state.sysmon.cpuPercent,
        memUsedGb: typeof msg.memUsedGb === "number" ? msg.memUsedGb : state.sysmon.memUsedGb,
        memTotalGb: typeof msg.memTotalGb === "number" ? msg.memTotalGb : state.sysmon.memTotalGb,
        memPercent: typeof msg.memPercent === "number" ? msg.memPercent : state.sysmon.memPercent,
        cores: typeof msg.cores === "number" ? msg.cores : state.sysmon.cores,
        freqGhz: typeof msg.freqGhz === "string" ? msg.freqGhz : state.sysmon.freqGhz,
        upSpeed: typeof msg.upSpeed === "string" ? msg.upSpeed : state.sysmon.upSpeed,
        downSpeed: typeof msg.downSpeed === "string" ? msg.downSpeed : state.sysmon.downSpeed,
        argusInstalled:
          typeof msg.argusInstalled === "boolean"
            ? msg.argusInstalled
            : state.sysmon.argusInstalled,
      },
    };
    emit();
    return;
  }

  if (msg.type === "controls_update") {
    const c = state.controls;
    state = {
      ...state,
      controls: {
        ...c,
        brightness: typeof msg.brightness === "number" ? msg.brightness : c.brightness,
        brightnessSupported:
          typeof msg.brightnessSupported === "boolean"
            ? msg.brightnessSupported
            : c.brightnessSupported,
        volume: typeof msg.volume === "number" ? msg.volume : c.volume,
        muted: typeof msg.muted === "boolean" ? msg.muted : c.muted,
        wifi: typeof msg.wifi === "boolean" ? msg.wifi : c.wifi,
        wifiSupported:
          typeof msg.wifiSupported === "boolean" ? msg.wifiSupported : c.wifiSupported,
        wifiConnected:
          typeof msg.wifiConnected === "boolean" ? msg.wifiConnected : c.wifiConnected,
        wifiSsid:
          typeof msg.wifiSsid === "string"
            ? msg.wifiSsid
            : msg.wifiSsid === null
              ? null
              : c.wifiSsid,
        wifiSignal: typeof msg.wifiSignal === "number" ? msg.wifiSignal : c.wifiSignal,
        bluetooth: typeof msg.bluetooth === "boolean" ? msg.bluetooth : c.bluetooth,
        bluetoothSupported:
          typeof msg.bluetoothSupported === "boolean"
            ? msg.bluetoothSupported
            : c.bluetoothSupported,
        keepAwake: typeof msg.keepAwake === "boolean" ? msg.keepAwake : c.keepAwake,
        hasBattery: typeof msg.hasBattery === "boolean" ? msg.hasBattery : c.hasBattery,
        batteryPercent:
          typeof msg.batteryPercent === "number" ? msg.batteryPercent : c.batteryPercent,
        batteryCharging:
          typeof msg.batteryCharging === "boolean" ? msg.batteryCharging : c.batteryCharging,
        batteryPlugged:
          typeof msg.batteryPlugged === "boolean" ? msg.batteryPlugged : c.batteryPlugged,
        batterySaver:
          typeof msg.batterySaver === "boolean" ? msg.batterySaver : c.batterySaver,
        batteryRemainingMin:
          typeof msg.batteryRemainingMin === "number" ? msg.batteryRemainingMin : null,
      },
    };
    emit();
    return;
  }

  if (msg.type === "wifi_networks_update" && Array.isArray(msg.items)) {
    const items = msg.items as WifiNetworkItem[];
    const connected = items.find((n) => n.connected);
    state = {
      ...state,
      controls: {
        ...state.controls,
        wifiConnected: Boolean(connected),
        wifiSsid: connected ? connected.ssid : null,
        wifiSignal: connected ? connected.signal : 0,
      },
      wifiNetworks: {
        items,
        loading: false,
        busySsid: null,
        error: typeof msg.error === "string" ? msg.error : null,
      },
    };
    emit();
    return;
  }

  if (msg.type === "wifi_action_result") {
    const ok = Boolean(msg.ok);
    const err = typeof msg.error === "string" ? msg.error : null;
    state = {
      ...state,
      wifiNetworks: {
        ...state.wifiNetworks,
        busySsid: ok ? state.wifiNetworks.busySsid : null,
        error: ok ? null : err,
      },
    };
    emit();
    return;
  }

  if (msg.type === "bluetooth_devices_update" && Array.isArray(msg.items)) {
    state = {
      ...state,
      bluetoothDevices: {
        items: msg.items as BluetoothDeviceItem[],
        loading: false,
      },
    };
    emit();
    return;
  }

  if (msg.type === "smtc_update") {
    const sessions = Array.isArray(msg.sessions) ? (msg.sessions as SmtcSession[]) : [];
    const hasSession = Boolean(msg.hasSession) && sessions.length > 0;
    const isCached = Boolean(msg.isCached);
    const repeatMode =
      msg.repeatMode === "list" || msg.repeatMode === "track" ? msg.repeatMode : "none";
    const incomingTitle = typeof msg.title === "string" ? msg.title : "";
    const incomingSourceLabel = typeof msg.sourceLabel === "string" ? msg.sourceLabel : "";
    const incomingSourceAppPath =
      typeof msg.sourceAppPath === "string" && msg.sourceAppPath.length > 0
        ? msg.sourceAppPath
        : null;
    const launchStatus: "" | "starting" | "no_smtc" =
      msg.launchStatus === "starting" || msg.launchStatus === "no_smtc"
        ? msg.launchStatus
        : "";
    const sourceChanged =
      incomingSourceLabel.length > 0 &&
      state.music.sourceLabel.length > 0 &&
      incomingSourceLabel !== state.music.sourceLabel;

    state = {
      ...state,
      music: {
        ...state.music,
        connected: true,
        hasSession,
        isCached: hasSession ? false : isCached || Boolean(incomingTitle || incomingSourceAppPath),
        sourceLabel: incomingSourceLabel || state.music.sourceLabel,
        sourceAppPath: incomingSourceAppPath ?? (sourceChanged ? null : state.music.sourceAppPath),
        launchStatus: hasSession ? "" : launchStatus,
        sessions,
        activeSessionId:
          typeof msg.activeSessionId === "string"
            ? msg.activeSessionId
            : hasSession
              ? sessions[0]?.id ?? null
              : null,
        title: sourceChanged || hasSession || isCached ? incomingTitle : state.music.title,
        artist:
          sourceChanged || hasSession || isCached
            ? typeof msg.artist === "string"
              ? msg.artist
              : ""
            : state.music.artist,
        album:
          sourceChanged || hasSession || isCached
            ? typeof msg.album === "string"
              ? msg.album
              : ""
            : state.music.album,
        coverUrl:
          sourceChanged || hasSession || isCached
            ? typeof msg.coverUrl === "string" && msg.coverUrl
              ? msg.coverUrl
              : null
            : state.music.coverUrl,
        isPlaying: hasSession ? Boolean(msg.isPlaying) : false,
        positionSec:
          (sourceChanged || hasSession || isCached) && typeof msg.positionSec === "number"
            ? msg.positionSec
            : state.music.positionSec,
        durationSec:
          (sourceChanged || hasSession || isCached) && typeof msg.durationSec === "number"
            ? msg.durationSec
            : state.music.durationSec,
        shuffle: Boolean(msg.shuffle),
        repeatMode,
        volume: typeof msg.volume === "number" ? msg.volume : state.music.volume,
        muted: typeof msg.muted === "boolean" ? msg.muted : state.music.muted,
      },
    };
    emit();
  }
}

export function initWidgetDataStorageSync(): () => void {
  if (typeof window === "undefined") return () => {};
  const onStorage = (e: StorageEvent) => {
    if (e.key !== STORAGE_KEY || !e.newValue) return;
    try {
      const parsed = JSON.parse(e.newValue) as Partial<WidgetDataSnapshot>;
      state = {
        ...state,
        ...parsed,
        countdown: { ...state.countdown, ...(parsed.countdown ?? {}) },
        calendar: mergeCalendarState(state.calendar, parsed.calendar),
        todos: mergeTodosState(state.todos, parsed.todos),
        scratchpad: { ...state.scratchpad, ...(parsed.scratchpad ?? {}) },
        clipboard: { ...state.clipboard, ...(parsed.clipboard ?? {}) },
        controls: { ...state.controls, ...(parsed.controls ?? {}) },
        translate: { ...state.translate, ...(parsed.translate ?? {}) },
      };
      emit();
    } catch {
      // 忽略
    }
  };
  window.addEventListener("storage", onStorage);
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "controls_set_dnd",
    value: state.controls.dnd ? 1 : 0,
  });
  window.chrome?.webview?.postMessage({
    type: "widget_action",
    action: "widget_request_state",
  });
  return () => window.removeEventListener("storage", onStorage);
}

export function useWidgetDataStore() {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
