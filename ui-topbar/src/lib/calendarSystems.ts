/**
 * 多国历法、中国农历、二十四节气与内置节日计算模块（零依赖、完全离线）
 *
 * 设计说明：
 * - 副历法换算基于 WebView2 / Chromium 内置 `Intl.DateTimeFormat`（ICU 数据）。
 * - 中国农历精确解析 `yearName` / `month` / `day`，并转换为「初一/十七/闰六月」等传统称呼。
 * - 二十四节气使用寿星天文定气 `C` 常数公式（覆盖 1900–2099 年）。
 * - 节日参考 Windows 内置日历的常见公历固定节日、星期推算节日、传统农历节日与节气；
 *   不接入在线/动态法定调休数据。
 */

export type SecondaryCalendarId =
  | "none"
  | "chinese"
  | "chinese-hant"
  | "japanese"
  | "islamic-umalqura"
  | "hebrew"
  | "persian"
  | "buddhist"
  | "indian"
  | "dangi"
  | "roc"
  | "coptic"
  | "ethiopic";

export interface CalendarSystemOption {
  id: SecondaryCalendarId;
  intlCalendar?: string;
  labelZh: string;
  labelEn: string;
  shortZh: string;
  shortEn: string;
}

export const CALENDAR_SYSTEM_OPTIONS: readonly CalendarSystemOption[] = [
  { id: "none", labelZh: "不显示副历法", labelEn: "None", shortZh: "仅公历", shortEn: "Off" },
  {
    id: "chinese",
    intlCalendar: "chinese",
    labelZh: "中国农历（简体）",
    labelEn: "Chinese Lunar (Simplified)",
    shortZh: "农历",
    shortEn: "Lunar",
  },
  {
    id: "chinese-hant",
    intlCalendar: "chinese",
    labelZh: "中國農曆（繁體）",
    labelEn: "Chinese Lunar (Traditional)",
    shortZh: "農曆",
    shortEn: "Lunar-T",
  },
  {
    id: "japanese",
    intlCalendar: "japanese",
    labelZh: "日本和历",
    labelEn: "Japanese",
    shortZh: "和历",
    shortEn: "JP",
  },
  {
    id: "islamic-umalqura",
    intlCalendar: "islamic-umalqura",
    labelZh: "伊斯兰历（Um Al Qura）",
    labelEn: "Hijri (Umm al-Qura)",
    shortZh: "伊斯兰历",
    shortEn: "Hijri",
  },
  {
    id: "hebrew",
    intlCalendar: "hebrew",
    labelZh: "希伯来历",
    labelEn: "Hebrew",
    shortZh: "希伯来历",
    shortEn: "Hebrew",
  },
  {
    id: "persian",
    intlCalendar: "persian",
    labelZh: "波斯历（Solar Hijri）",
    labelEn: "Persian (Solar Hijri)",
    shortZh: "波斯历",
    shortEn: "Persian",
  },
  {
    id: "buddhist",
    intlCalendar: "buddhist",
    labelZh: "佛历（泰国）",
    labelEn: "Buddhist",
    shortZh: "佛历",
    shortEn: "Buddhist",
  },
  {
    id: "indian",
    intlCalendar: "indian",
    labelZh: "印度国历（Saka）",
    labelEn: "Indian National",
    shortZh: "印度历",
    shortEn: "Saka",
  },
  {
    id: "dangi",
    intlCalendar: "dangi",
    labelZh: "朝鲜历（Dangi）",
    labelEn: "Korean (Dangi)",
    shortZh: "朝鲜历",
    shortEn: "Dangi",
  },
  {
    id: "roc",
    intlCalendar: "roc",
    labelZh: "民国纪年",
    labelEn: "Minguo (ROC)",
    shortZh: "民国",
    shortEn: "ROC",
  },
  {
    id: "coptic",
    intlCalendar: "coptic",
    labelZh: "科普特历",
    labelEn: "Coptic",
    shortZh: "科普特",
    shortEn: "Coptic",
  },
  {
    id: "ethiopic",
    intlCalendar: "ethiopic",
    labelZh: "埃塞俄比亚历",
    labelEn: "Ethiopic",
    shortZh: "埃塞历",
    shortEn: "Ethiopic",
  },
] as const;

const VALID_CALENDAR_IDS = new Set<string>(CALENDAR_SYSTEM_OPTIONS.map((o) => o.id));

export function isValidSecondaryCalendar(id: unknown): id is SecondaryCalendarId {
  return typeof id === "string" && VALID_CALENDAR_IDS.has(id);
}

export function getCalendarSystemOption(id: SecondaryCalendarId): CalendarSystemOption {
  return CALENDAR_SYSTEM_OPTIONS.find((o) => o.id === id) ?? CALENDAR_SYSTEM_OPTIONS[1];
}

// ===== 格式化器缓存 =====
const formatterCache = new Map<string, Intl.DateTimeFormat | null>();

function getFormatter(localeTag: string, options: Intl.DateTimeFormatOptions): Intl.DateTimeFormat | null {
  const key = `${localeTag}|${JSON.stringify(options)}`;
  if (formatterCache.has(key)) return formatterCache.get(key) ?? null;
  try {
    const fmt = new Intl.DateTimeFormat(localeTag, options);
    formatterCache.set(key, fmt);
    return fmt;
  } catch {
    formatterCache.set(key, null);
    return null;
  }
}

// ===== 中国农历工具 =====
const STEMS = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
const BRANCHES = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
const ZODIAC_ZH = ["鼠", "牛", "虎", "兔", "龙", "蛇", "马", "羊", "猴", "鸡", "狗", "猪"];
const ZODIAC_HANT = ["鼠", "牛", "虎", "兔", "龍", "蛇", "馬", "羊", "猴", "雞", "狗", "豬"];
const ZODIAC_EN = [
  "Rat",
  "Ox",
  "Tiger",
  "Rabbit",
  "Dragon",
  "Snake",
  "Horse",
  "Goat",
  "Monkey",
  "Rooster",
  "Dog",
  "Pig",
];

const CN_DIGIT = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];

const MONTH_NAME_MAP: Record<string, number> = {
  正月: 1,
  一月: 1,
  二月: 2,
  三月: 3,
  四月: 4,
  五月: 5,
  六月: 6,
  七月: 7,
  八月: 8,
  九月: 9,
  十月: 10,
  十一月: 11,
  冬月: 11,
  十二月: 12,
  腊月: 12,
  臘月: 12,
};

export type RepeatCalendarId = "gregory" | Exclude<SecondaryCalendarId, "none">;

export interface CalendarMonthDay {
  month: number;
  day: number;
  isLeap: boolean;
}

export const REPEAT_CALENDAR_OPTIONS: readonly {
  id: RepeatCalendarId;
  labelZh: string;
  labelEn: string;
  shortZh: string;
  shortEn: string;
}[] = [
  { id: "gregory", labelZh: "公历", labelEn: "Gregorian", shortZh: "公历", shortEn: "Greg" },
  ...CALENDAR_SYSTEM_OPTIONS.filter(
    (o): o is CalendarSystemOption & { id: Exclude<SecondaryCalendarId, "none"> } =>
      o.id !== "none",
  ).map((o) => ({
    id: o.id,
    labelZh: o.labelZh,
    labelEn: o.labelEn,
    shortZh: o.shortZh,
    shortEn: o.shortEn,
  })),
] as const;

const VALID_REPEAT_CALENDAR_IDS = new Set<string>(REPEAT_CALENDAR_OPTIONS.map((o) => o.id));

export function isValidRepeatCalendar(id: unknown): id is RepeatCalendarId {
  return typeof id === "string" && VALID_REPEAT_CALENDAR_IDS.has(id);
}

export function getRepeatCalendarOption(id: RepeatCalendarId) {
  return REPEAT_CALENDAR_OPTIONS.find((o) => o.id === id) ?? REPEAT_CALENDAR_OPTIONS[0];
}

export const LUNAR_MONTH_NAMES_ZH = [
  "",
  "正月",
  "二月",
  "三月",
  "四月",
  "五月",
  "六月",
  "七月",
  "八月",
  "九月",
  "十月",
  "十一月",
  "腊月",
] as const;

export const LUNAR_MONTH_NAMES_HANT = [
  "",
  "正月",
  "二月",
  "三月",
  "四月",
  "五月",
  "六月",
  "七月",
  "八月",
  "九月",
  "十月",
  "十一月",
  "臘月",
] as const;

const LUNAR_MONTH_ZH = LUNAR_MONTH_NAMES_ZH;
const LUNAR_MONTH_HANT = LUNAR_MONTH_NAMES_HANT;

export function formatLunarDayCn(day: number): string {
  if (day <= 10) return `初${CN_DIGIT[day]}`;
  if (day < 20) return `十${CN_DIGIT[day - 10]}`;
  if (day === 20) return "二十";
  if (day < 30) return `廿${CN_DIGIT[day - 20]}`;
  return "三十";
}

export interface LunarDateInfo {
  relatedYear: number;
  yearName: string; // 如 "丙午"
  zodiacZh: string; // 如 "马"
  zodiacHant: string; // 如 "馬"
  zodiacEn: string; // 如 "Horse"
  month: number; // 1..12
  isLeap: boolean;
  monthLabelZh: string; // 如 "腊月"、"闰六月"
  monthLabelHant: string; // 如 "臘月"、"閏六月"
  day: number; // 1..30
  dayLabelCn: string; // 如 "十七"
  isEve: boolean; // 是否为除夕
}

export function getChineseLunarInfo(date: Date): LunarDateInfo | null {
  const fmt = getFormatter("zh-CN-u-ca-chinese", {
    year: "numeric",
    month: "long",
    day: "numeric",
  });
  if (!fmt) return null;

  // 固定使用本地中午，避免夏令时或时区边界造成跳日
  const safe = new Date(date.getFullYear(), date.getMonth(), date.getDate(), 12, 0, 0);
  const parts = fmt.formatToParts(safe);
  const partMap: Record<string, string> = {};
  for (const p of parts) {
    partMap[p.type] = p.value;
  }

  const rawMonth = partMap.month ?? "";
  const isLeap = rawMonth.startsWith("闰") || rawMonth.startsWith("閏");
  const cleanMonth = isLeap ? rawMonth.slice(1) : rawMonth;
  const monthNum = MONTH_NAME_MAP[cleanMonth] ?? (parseInt(cleanMonth, 10) || 1);
  const dayNum = parseInt(partMap.day ?? "1", 10) || 1;
  const yearName = partMap.yearName ?? "";
  const relatedYear = parseInt(partMap.relatedYear ?? String(date.getFullYear()), 10) || date.getFullYear();

  let branchIdx = -1;
  if (yearName.length >= 2) {
    branchIdx = BRANCHES.indexOf(yearName[1]);
  }
  if (branchIdx < 0) {
    // 兜底用年份推算生肖（1984 为甲子鼠年）
    branchIdx = ((relatedYear - 4) % 12 + 12) % 12;
  }
  const stemIdx = ((relatedYear - 4) % 10 + 10) % 10;
  const resolvedYearName = yearName || `${STEMS[stemIdx]}${BRANCHES[branchIdx]}`;

  const monthLabelZh = `${isLeap ? "闰" : ""}${LUNAR_MONTH_ZH[monthNum] ?? cleanMonth}`;
  const monthLabelHant = `${isLeap ? "閏" : ""}${LUNAR_MONTH_HANT[monthNum] ?? cleanMonth}`;

  // 判断除夕：明天为正月初一（非闰月）
  let isEve = false;
  if (!isLeap && monthNum === 12 && (dayNum === 29 || dayNum === 30)) {
    const tomorrow = new Date(date.getFullYear(), date.getMonth(), date.getDate() + 1, 12, 0, 0);
    const tParts = fmt.formatToParts(tomorrow);
    const tMonth = tParts.find((p) => p.type === "month")?.value ?? "";
    const tDay = tParts.find((p) => p.type === "day")?.value ?? "";
    if (tMonth === "正月" && tDay === "1") {
      isEve = true;
    }
  }

  return {
    relatedYear,
    yearName: resolvedYearName,
    zodiacZh: ZODIAC_ZH[branchIdx],
    zodiacHant: ZODIAC_HANT[branchIdx],
    zodiacEn: ZODIAC_EN[branchIdx],
    month: monthNum,
    isLeap,
    monthLabelZh,
    monthLabelHant,
    day: dayNum,
    dayLabelCn: formatLunarDayCn(dayNum),
    isEve,
  };
}

// ===== 二十四节气（寿星天文定气 C 常数，1900–2099）=====
const SOLAR_TERMS_ZH = [
  "小寒",
  "大寒",
  "立春",
  "雨水",
  "惊蛰",
  "春分",
  "清明",
  "谷雨",
  "立夏",
  "小满",
  "芒种",
  "夏至",
  "小暑",
  "大暑",
  "立秋",
  "处暑",
  "白露",
  "秋分",
  "寒露",
  "霜降",
  "立冬",
  "小雪",
  "大雪",
  "冬至",
] as const;

const SOLAR_TERMS_HANT = [
  "小寒",
  "大寒",
  "立春",
  "雨水",
  "驚蟄",
  "春分",
  "清明",
  "穀雨",
  "立夏",
  "小滿",
  "芒種",
  "夏至",
  "小暑",
  "大暑",
  "立秋",
  "處暑",
  "白露",
  "秋分",
  "寒露",
  "霜降",
  "立冬",
  "小雪",
  "大雪",
  "冬至",
] as const;

const SOLAR_TERMS_EN = [
  "Minor Cold",
  "Major Cold",
  "Start of Spring",
  "Rain Water",
  "Awakening of Insects",
  "Spring Equinox",
  "Qingming",
  "Grain Rain",
  "Start of Summer",
  "Grain Full",
  "Grain in Ear",
  "Summer Solstice",
  "Minor Heat",
  "Major Heat",
  "Start of Autumn",
  "End of Heat",
  "White Dew",
  "Autumn Equinox",
  "Cold Dew",
  "Frost's Descent",
  "Start of Winter",
  "Minor Snow",
  "Major Snow",
  "Winter Solstice",
] as const;

const TERM_C_20 = [
  6.11, 20.84, 4.6295, 19.4599, 6.3826, 21.4155, 5.59, 20.888, 6.318, 21.86, 6.5, 22.2,
  7.928, 23.65, 8.35, 23.95, 8.44, 23.822, 9.098, 24.218, 8.218, 23.08, 7.9, 22.6,
];

const TERM_C_21 = [
  5.4055, 20.12, 3.87, 18.73, 5.63, 20.646, 4.81, 20.1, 5.52, 21.04, 5.678, 21.37,
  7.108, 22.83, 7.5, 23.13, 7.646, 23.042, 8.318, 23.438, 7.438, 22.36, 7.18, 21.94,
];

// 寿星公式少数年份±1天偏差修正表（key: `${year}-${termIdx}`，value: 日期偏移）
const TERM_DAY_OVERRIDES: Record<string, number> = {
  "1982-0": 1,
  "2019-0": -1,
  "2082-1": 1,
  "2026-3": -1,
  "2084-5": 1,
  "1911-7": 1,
  "2008-9": 1,
  "1902-11": 1,
  "1928-11": 1,
  "1925-13": 1,
  "2016-13": 1,
  "1922-14": 1,
  "2002-15": 1,
  "1927-17": 1,
  "1942-17": 1,
  "2089-19": 1,
  "2089-20": 1,
  "1978-21": 1,
  "1954-22": 1,
  "1918-23": -1,
  "2021-23": -1,
};

function getSolarTermDay(year: number, termIdx: number): number | null {
  if (year < 1900 || year > 2099) return null;
  const c = year >= 2000 ? TERM_C_21[termIdx] : TERM_C_20[termIdx];
  const y = year % 100;
  // 世纪闰年补偿：1900/2000 等特殊情况使用 Y-1 调整小寒/大寒/立春/雨水
  const leapAdjust =
    termIdx <= 3 ? Math.floor((y - 1) / 4) : Math.floor(y / 4);
  const rawDay = Math.floor(y * 0.2422 + c) - leapAdjust;
  const delta = TERM_DAY_OVERRIDES[`${year}-${termIdx}`] ?? 0;
  return rawDay + delta;
}

export interface SolarTermInfo {
  index: number;
  zh: string;
  hant: string;
  en: string;
}

export function getSolarTerm(date: Date): SolarTermInfo | null {
  const year = date.getFullYear();
  const month = date.getMonth(); // 0..11
  const day = date.getDate();
  const idxA = month * 2;
  const idxB = month * 2 + 1;
  if (day === getSolarTermDay(year, idxA)) {
    return {
      index: idxA,
      zh: SOLAR_TERMS_ZH[idxA],
      hant: SOLAR_TERMS_HANT[idxA],
      en: SOLAR_TERMS_EN[idxA],
    };
  }
  if (day === getSolarTermDay(year, idxB)) {
    return {
      index: idxB,
      zh: SOLAR_TERMS_ZH[idxB],
      hant: SOLAR_TERMS_HANT[idxB],
      en: SOLAR_TERMS_EN[idxB],
    };
  }
  return null;
}

// ===== 节日定义（参考 Windows 内置日历常见节日，无动态调休）=====
export interface CalendarFestival {
  name: string;
  shortName: string;
  kind: "holiday" | "solar_term" | "observance";
}

const GREGORIAN_FESTIVALS: Record<string, { zh: string; shortZh: string; hant: string; en: string; shortEn: string; kind: "holiday" | "observance" }> = {
  "1-1": { zh: "元旦", shortZh: "元旦", hant: "元旦", en: "New Year's Day", shortEn: "NYD", kind: "holiday" },
  "2-14": { zh: "情人节", shortZh: "情人节", hant: "情人節", en: "Valentine's Day", shortEn: "V-Day", kind: "observance" },
  "3-8": { zh: "妇女节", shortZh: "妇女节", hant: "婦女節", en: "Women's Day", shortEn: "Women", kind: "observance" },
  "3-12": { zh: "植树节", shortZh: "植树节", hant: "植樹節", en: "Arbor Day", shortEn: "Arbor", kind: "observance" },
  "4-1": { zh: "愚人节", shortZh: "愚人节", hant: "愚人節", en: "April Fools'", shortEn: "Fools'", kind: "observance" },
  "5-1": { zh: "劳动节", shortZh: "劳动节", hant: "勞動節", en: "Labour Day", shortEn: "Labour", kind: "holiday" },
  "5-4": { zh: "青年节", shortZh: "青年节", hant: "青年節", en: "Youth Day", shortEn: "Youth", kind: "observance" },
  "6-1": { zh: "儿童节", shortZh: "儿童节", hant: "兒童節", en: "Children's Day", shortEn: "Kids", kind: "observance" },
  "7-1": { zh: "建党节", shortZh: "建党节", hant: "建黨節", en: "CPC Founding", shortEn: "CPC", kind: "observance" },
  "8-1": { zh: "建军节", shortZh: "建军节", hant: "建軍節", en: "Army Day", shortEn: "Army", kind: "observance" },
  "9-10": { zh: "教师节", shortZh: "教师节", hant: "教師節", en: "Teachers' Day", shortEn: "Teach", kind: "observance" },
  "10-1": { zh: "国庆节", shortZh: "国庆节", hant: "國慶節", en: "National Day", shortEn: "Nat'l", kind: "holiday" },
  "10-31": { zh: "万圣节", shortZh: "万圣节", hant: "萬聖節", en: "Halloween", shortEn: "Hallow", kind: "observance" },
  "12-24": { zh: "平安夜", shortZh: "平安夜", hant: "平安夜", en: "Christmas Eve", shortEn: "XmasE", kind: "observance" },
  "12-25": { zh: "圣诞节", shortZh: "圣诞节", hant: "聖誕節", en: "Christmas", shortEn: "Xmas", kind: "holiday" },
};

const LUNAR_FESTIVALS: Record<string, { zh: string; shortZh: string; hant: string; en: string; shortEn: string; kind: "holiday" | "observance" }> = {
  "1-1": { zh: "春节", shortZh: "春节", hant: "春節", en: "Spring Festival", shortEn: "CNY", kind: "holiday" },
  "1-15": { zh: "元宵节", shortZh: "元宵", hant: "元宵節", en: "Lantern Festival", shortEn: "Lantern", kind: "observance" },
  "2-2": { zh: "龙抬头", shortZh: "龙抬头", hant: "龍抬頭", en: "Dragon Head Day", shortEn: "Dragon", kind: "observance" },
  "5-5": { zh: "端午节", shortZh: "端午", hant: "端午節", en: "Dragon Boat", shortEn: "Duanwu", kind: "holiday" },
  "7-7": { zh: "七夕节", shortZh: "七夕", hant: "七夕節", en: "Qixi Festival", shortEn: "Qixi", kind: "observance" },
  "7-15": { zh: "中元节", shortZh: "中元", hant: "中元節", en: "Ghost Festival", shortEn: "Ghost", kind: "observance" },
  "8-15": { zh: "中秋节", shortZh: "中秋", hant: "中秋節", en: "Mid-Autumn", shortEn: "Moon", kind: "holiday" },
  "9-9": { zh: "重阳节", shortZh: "重阳", hant: "重陽節", en: "Double Ninth", shortEn: "9th", kind: "observance" },
  "12-8": { zh: "腊八节", shortZh: "腊八", hant: "臘八節", en: "Laba Festival", shortEn: "Laba", kind: "observance" },
  "12-23": { zh: "小年", shortZh: "小年", hant: "小年", en: "Kitchen God Day", shortEn: "Xiaonian", kind: "observance" },
};

function nthWeekdayOfMonth(date: Date): { month: number; weekday: number; nth: number } {
  return {
    month: date.getMonth() + 1,
    weekday: date.getDay(), // 0=周日
    nth: Math.floor((date.getDate() - 1) / 7) + 1,
  };
}

export interface DayCalendarMeta {
  /** 月历/周历格子里的副标题（优先节日 > 节气 > 月初月名 > 副历法日） */
  cellLabel: string;
  /** 格子副标题语义类型，决定高亮色 */
  cellLabelKind: "holiday" | "solar_term" | "observance" | "month_start" | "normal";
  /** 选中日期详情条显示的副历法全称（无副历法时为空串） */
  secondaryFull: string;
  /** 当日全部节日与节气列表 */
  festivals: CalendarFestival[];
}

function getOtherCalendarShort(
  date: Date,
  calId: SecondaryCalendarId,
  locale: "zh-CN" | "en",
): { short: string; full: string; isMonthStart: boolean } {
  const opt = getCalendarSystemOption(calId);
  if (!opt.intlCalendar) {
    return { short: "", full: "", isMonthStart: false };
  }
  const safe = new Date(date.getFullYear(), date.getMonth(), date.getDate(), 12, 0, 0);
  const lang = locale === "en" ? "en-US" : "zh-CN";
  const shortFmt = getFormatter(`${lang}-u-ca-${opt.intlCalendar}`, {
    month: "short",
    day: "numeric",
  });
  const fullFmt = getFormatter(`${lang}-u-ca-${opt.intlCalendar}`, {
    year: "numeric",
    month: "long",
    day: "numeric",
  });
  if (!shortFmt || !fullFmt) {
    return { short: "", full: "", isMonthStart: false };
  }

  const parts = shortFmt.formatToParts(safe);
  const dayStr = parts.find((p) => p.type === "day")?.value ?? "";
  const monthStr = parts.find((p) => p.type === "month")?.value ?? "";
  const dayNum = parseInt(dayStr, 10);
  const isMonthStart = dayNum === 1;

  let short = dayStr;
  if (isMonthStart && monthStr) {
    // 月初显示月份短名（裁剪过长后缀避免拥挤）
    short = monthStr.length > 4 ? monthStr.slice(0, 4) : monthStr;
  } else if (locale === "zh-CN" && calId === "japanese" && isMonthStart) {
    short = monthStr;
  } else if (!short) {
    short = shortFmt.format(safe);
  }

  return {
    short,
    full: fullFmt.format(safe),
    isMonthStart,
  };
}

export function getDayCalendarMeta(
  date: Date,
  secondaryCalendar: SecondaryCalendarId,
  locale: "zh-CN" | "en",
): DayCalendarMeta {
  const isEn = locale === "en";
  const isHant = secondaryCalendar === "chinese-hant";
  const isChineseMode =
    secondaryCalendar === "chinese" || secondaryCalendar === "chinese-hant";

  const festivals: CalendarFestival[] = [];
  const gKey = `${date.getMonth() + 1}-${date.getDate()}`;
  const gFest = GREGORIAN_FESTIVALS[gKey];
  if (gFest) {
    festivals.push({
      name: isEn ? gFest.en : isHant ? gFest.hant : gFest.zh,
      shortName: isEn ? gFest.shortEn : isHant ? gFest.hant : gFest.shortZh,
      kind: gFest.kind,
    });
  }

  // 星期推算节日（母亲节 / 父亲节 / 感恩节）
  const { month: mNum, weekday, nth } = nthWeekdayOfMonth(date);
  if (mNum === 5 && weekday === 0 && nth === 2) {
    festivals.push({
      name: isEn ? "Mother's Day" : isHant ? "母親節" : "母亲节",
      shortName: isEn ? "Mom" : isHant ? "母親節" : "母亲节",
      kind: "observance",
    });
  } else if (mNum === 6 && weekday === 0 && nth === 3) {
    festivals.push({
      name: isEn ? "Father's Day" : isHant ? "父親節" : "父亲节",
      shortName: isEn ? "Dad" : isHant ? "父親節" : "父亲节",
      kind: "observance",
    });
  } else if (mNum === 11 && weekday === 4 && nth === 4 && isEn) {
    festivals.push({
      name: "Thanksgiving",
      shortName: "Thanks",
      kind: "observance",
    });
  }

  // 农历信息（在中国农历模式或需要计算传统节日时读取）
  const lunar = getChineseLunarInfo(date);
  const solarTerm = getSolarTerm(date);

  if (lunar && (isChineseMode || !isEn)) {
    if (lunar.isEve) {
      festivals.push({
        name: isEn ? "Chinese New Year's Eve" : "除夕",
        shortName: isEn ? "Eve" : "除夕",
        kind: "holiday",
      });
    } else if (!lunar.isLeap) {
      const lFest = LUNAR_FESTIVALS[`${lunar.month}-${lunar.day}`];
      if (lFest) {
        festivals.push({
          name: isEn ? lFest.en : isHant ? lFest.hant : lFest.zh,
          shortName: isEn ? lFest.shortEn : isHant ? lFest.hant.replace(/節$/, "") : lFest.shortZh,
          kind: lFest.kind,
        });
      }
    }
  }

  if (solarTerm && (isChineseMode || !isEn)) {
    festivals.push({
      name: isEn ? solarTerm.en : isHant ? solarTerm.hant : solarTerm.zh,
      shortName: isEn ? solarTerm.en.slice(0, 6) : isHant ? solarTerm.hant : solarTerm.zh,
      kind: solarTerm.index === 6 ? "holiday" : "solar_term",
    });
  }

  // 计算副历法显示文本
  let secondaryFull = "";
  let baseCellLabel = "";
  let baseIsMonthStart = false;

  if (isChineseMode && lunar) {
    const mLabel = isHant ? lunar.monthLabelHant : lunar.monthLabelZh;
    const zodiac = isEn ? lunar.zodiacEn : isHant ? lunar.zodiacHant : lunar.zodiacZh;
    secondaryFull = isEn
      ? `${lunar.yearName} (${zodiac}) · ${lunar.monthLabelZh}${lunar.dayLabelCn}`
      : `${lunar.yearName}年（${zodiac}）${mLabel}${lunar.dayLabelCn}`;
    if (lunar.day === 1) {
      baseCellLabel = mLabel;
      baseIsMonthStart = true;
    } else {
      baseCellLabel = lunar.dayLabelCn;
    }
  } else if (secondaryCalendar !== "none") {
    const other = getOtherCalendarShort(date, secondaryCalendar, locale);
    secondaryFull = other.full;
    baseCellLabel = other.short;
    baseIsMonthStart = other.isMonthStart;
  }

  // 决定格子内副标题（仅在开启副历法时显示普通日期，但节日/节气按优先级醒目显示）
  let cellLabel = baseCellLabel;
  let cellLabelKind: DayCalendarMeta["cellLabelKind"] = baseIsMonthStart
    ? "month_start"
    : "normal";

  const topHoliday = festivals.find((f) => f.kind === "holiday");
  const topTerm = festivals.find((f) => f.kind === "solar_term");
  const topObs = festivals.find((f) => f.kind === "observance");

  if (topHoliday) {
    cellLabel = topHoliday.shortName;
    cellLabelKind = "holiday";
  } else if (topTerm) {
    cellLabel = topTerm.shortName;
    cellLabelKind = "solar_term";
  } else if (topObs && (secondaryCalendar === "none" || isChineseMode || !isEn)) {
    cellLabel = topObs.shortName;
    cellLabelKind = "observance";
  }

  return {
    cellLabel,
    cellLabelKind,
    secondaryFull,
    festivals,
  };
}

// ===== 重复日程多历法月日提取与缓存 =====
const calMonthDayCache = new Map<string, CalendarMonthDay | null>();

export function getCalendarMonthDay(
  date: Date,
  calId: RepeatCalendarId,
): CalendarMonthDay | null {
  const y = date.getFullYear();
  const m = date.getMonth() + 1;
  const d = date.getDate();
  if (calId === "gregory") {
    return { month: m, day: d, isLeap: false };
  }
  const cacheKey = `${y}-${m}-${d}|${calId}`;
  if (calMonthDayCache.has(cacheKey)) {
    return calMonthDayCache.get(cacheKey) ?? null;
  }

  let res: CalendarMonthDay | null = null;
  if (calId === "chinese" || calId === "chinese-hant") {
    const lunar = getChineseLunarInfo(date);
    if (lunar) {
      res = { month: lunar.month, day: lunar.day, isLeap: lunar.isLeap };
    }
  } else {
    const opt = getCalendarSystemOption(calId);
    if (opt.intlCalendar) {
      // 使用 zh-CN + -nu-latn：包括希伯来历在内的全部 ICU 历法都会返回纯阿拉伯数字 month/day
      const fmt = getFormatter(`zh-CN-u-ca-${opt.intlCalendar}-nu-latn`, {
        month: "numeric",
        day: "numeric",
      });
      if (fmt) {
        const safe = new Date(y, m - 1, d, 12, 0, 0);
        const parts = fmt.formatToParts(safe);
        const monthVal = parseInt(parts.find((p) => p.type === "month")?.value ?? "", 10);
        const dayVal = parseInt(parts.find((p) => p.type === "day")?.value ?? "", 10);
        if (monthVal >= 1 && dayVal >= 1) {
          res = { month: monthVal, day: dayVal, isLeap: false };
        }
      }
    }
  }

  if (calMonthDayCache.size > 4000) {
    calMonthDayCache.clear();
  }
  calMonthDayCache.set(cacheKey, res);
  return res;
}

export function formatCalendarMonthDayLabel(
  calId: RepeatCalendarId,
  month: number,
  day: number,
  isLeap: boolean,
  locale: "zh-CN" | "en",
): string {
  const isEn = locale === "en";
  if (calId === "gregory") {
    return isEn ? `${month}/${day}` : `${month}月${day}日`;
  }
  if (calId === "chinese" || calId === "chinese-hant") {
    const isHant = calId === "chinese-hant";
    const mNames = isHant ? LUNAR_MONTH_NAMES_HANT : LUNAR_MONTH_NAMES_ZH;
    const leapPrefix = isLeap ? (isHant ? "閏" : "闰") : "";
    if (isEn) {
      return `Lunar ${isLeap ? "Leap " : ""}${month}/${day}`;
    }
    return `${isHant ? "農曆" : "农历"}${leapPrefix}${mNames[month] ?? `${month}月`}${formatLunarDayCn(day)}`;
  }
  const opt = getRepeatCalendarOption(calId);
  return isEn ? `${opt.shortEn} ${month}/${day}` : `${opt.shortZh}${month}/${day}`;
}
