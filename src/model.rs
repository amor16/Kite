//! 首页状态模型：时间、倒计时、番茄钟、日历、待办、应用分区与底栏数据

use std::time::Instant;

use windows::Win32::Foundation::SYSTEMTIME;
use crate::tray::collect_running_apps;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// 当前聚焦的文本输入区域
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActiveInput {
    None,
    Search,
    NewTodo,
}

/// 右侧主区域页签
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RightTab {
    Pinned,
    AllApps,
}

/// 界面可交互命中目标
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HitTarget {
    SearchBox,
    PomodoroPill,
    CountdownManage,
    CountdownAdd,
    CalendarExpand,
    CalendarDay(usize),
    TodoAddMain,
    TodoAddGroup(usize),
    TodoItem(usize, usize),
    TodoNewInput,
    TabPinned,
    TabAllApps,
    NewGroupBtn,
    GroupSettingsBtn,
    AppItem(usize, usize), // (group_idx, item_idx)
    AllAppItem(usize),     // 全部应用视图下的扁平索引
    TrayItem(usize),
    FooterUser,
    FooterSettings,
    FooterLock,
    FooterPower,
}

/// 单条待办事项
#[derive(Clone)]
pub struct TodoItem {
    pub title: String,
    pub done: bool,
}

/// 待办分组
#[derive(Clone)]
pub struct TodoGroup {
    pub name: String,
    pub items: Vec<TodoItem>,
}

/// 纪念日徽章
#[derive(Clone)]
pub struct MilestoneBadge {
    pub icon: String,
    pub text: String,
}

/// 日历单日数据
#[derive(Clone)]
pub struct DayCell {
    pub day_num: u16,
    pub week_label: &'static str,
    pub is_today: bool,
    pub has_event: bool,
}

/// 应用图标预设风格
#[derive(Clone, Copy)]
pub enum IconGlyph {
    Vscode,
    Rust,
    Terminal,
    GitKraken,
    GitHub,
    Cursor,
    FolderBlue,
    FolderGreen,
    FolderYellow,
    ChatGpt,
    Claude,
    WeChat,
    Slack,
    Discord,
    Feishu,
    Notion,
    Obsidian,
    Figma,
    Arc,
    Todoist,
    Bilibili,
    Spotify,
}

/// 单个应用或目录项
#[derive(Clone)]
pub struct AppEntry {
    pub name: String,
    pub glyph: IconGlyph,
    pub bg_top: u32,
    pub bg_bottom: u32,
    pub target: String,
}

/// 应用分区
#[derive(Clone)]
pub struct AppGroup {
    pub title: String,
    pub col: usize, // 0, 1, 2 三列瀑布流布局
    pub cols_per_row: usize,
    pub icon_kind: GroupIconKind,
    pub items: Vec<AppEntry>,
}

#[derive(Clone, Copy)]
pub enum GroupIconKind {
    Code,
    Folder,
    Bot,
    Chat,
    Briefcase,
    Music,
}

/// 全部应用状态
pub struct AppState {
    pub active_input: ActiveInput,
    pub search_text: String,
    pub new_todo_text: String,
    pub caret_visible: bool,

    // 时间与倒计时
    pub time_str: String,
    pub date_str: String,
    pub off_work_str: String,
    pub work_progress: f32,
    pub milestones: Vec<MilestoneBadge>,

    // 番茄钟
    pub pomodoro_secs: u32,
    pub pomodoro_running: bool,

    // 日历
    pub week_days: Vec<DayCell>,
    pub selected_day_idx: usize,

    // 待办
    pub todo_groups: Vec<TodoGroup>,

    // 右侧分区
    pub right_tab: RightTab,
    pub app_groups: Vec<AppGroup>,

    // 最小化列表（底栏）
    pub username: String,
    pub running_apps: Vec<crate::tray::RunningAppIcon>,
    pub flash_phase: bool,

    // 交互态
    pub hover_topbar: Option<HitTarget>,
    pub hover_panel: Option<HitTarget>,
    pub toast: Option<(String, Instant)>,
}

impl AppState {
    pub fn new() -> Self {
        let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users".to_string());
        let username = std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string());

        let docs_dir = format!("{}\\Documents", user_profile);
        let downloads_dir = format!("{}\\Downloads", user_profile);
        let code_dir = if std::path::Path::new("D:\\02_Code").exists() {
            "D:\\02_Code".to_string()
        } else {
            user_profile.clone()
        };

        let mut state = Self {
            active_input: ActiveInput::Search,
            search_text: String::new(),
            new_todo_text: String::new(),
            caret_visible: true,

            time_str: "14:42".to_string(),
            date_str: "12月17日 周四".to_string(),
            off_work_str: "03:18".to_string(),
            work_progress: 0.63,
            milestones: vec![
                MilestoneBadge {
                    icon: "♥".to_string(),
                    text: "纪念日 820天".to_string(),
                },
                MilestoneBadge {
                    icon: "★".to_string(),
                    text: "生日还有 18天".to_string(),
                },
            ],

            pomodoro_secs: 24 * 60 + 15,
            pomodoro_running: true,

            week_days: Vec::new(),
            selected_day_idx: 3,

            todo_groups: vec![
                TodoGroup {
                    name: "今日必做".to_string(),
                    items: vec![
                        TodoItem {
                            title: "编写 Rust 键盘钩子模块".to_string(),
                            done: true,
                        },
                        TodoItem {
                            title: "联调 SQLite 本地缓存".to_string(),
                            done: false,
                        },
                        TodoItem {
                            title: "优化 Win32 托盘图标读取".to_string(),
                            done: false,
                        },
                    ],
                },
                TodoGroup {
                    name: "工作推进".to_string(),
                    items: vec![
                        TodoItem {
                            title: "梳理开始菜单接管触发时机".to_string(),
                            done: true,
                        },
                        TodoItem {
                            title: "完善常用应用自定义分组配置".to_string(),
                            done: false,
                        },
                    ],
                },
            ],

            right_tab: RightTab::Pinned,
            app_groups: vec![
                // 列 0
                AppGroup {
                    title: "开发工具".to_string(),
                    col: 0,
                    cols_per_row: 2,
                    icon_kind: GroupIconKind::Code,
                    items: vec![
                        AppEntry {
                            name: "Visual Studio Code".to_string(),
                            glyph: IconGlyph::Vscode,
                            bg_top: 0x203248,
                            bg_bottom: 0x162233,
                            target: "code".to_string(),
                        },
                        AppEntry {
                            name: "Rust".to_string(),
                            glyph: IconGlyph::Rust,
                            bg_top: 0x3D2E25,
                            bg_bottom: 0x241B16,
                            target: "https://www.rust-lang.org".to_string(),
                        },
                        AppEntry {
                            name: "Windows Terminal".to_string(),
                            glyph: IconGlyph::Terminal,
                            bg_top: 0x2D333B,
                            bg_bottom: 0x1D2127,
                            target: "wt.exe".to_string(),
                        },
                        AppEntry {
                            name: "GitKraken".to_string(),
                            glyph: IconGlyph::GitKraken,
                            bg_top: 0x253844,
                            bg_bottom: 0x19252E,
                            target: "https://www.gitkraken.com".to_string(),
                        },
                        AppEntry {
                            name: "GitHub".to_string(),
                            glyph: IconGlyph::GitHub,
                            bg_top: 0x282E38,
                            bg_bottom: 0x181C22,
                            target: "https://github.com".to_string(),
                        },
                        AppEntry {
                            name: "Cursor".to_string(),
                            glyph: IconGlyph::Cursor,
                            bg_top: 0x2B303A,
                            bg_bottom: 0x1B1F26,
                            target: "cursor".to_string(),
                        },
                    ],
                },
                AppGroup {
                    title: "常用目录".to_string(),
                    col: 0,
                    cols_per_row: 3,
                    icon_kind: GroupIconKind::Folder,
                    items: vec![
                        AppEntry {
                            name: "文档".to_string(),
                            glyph: IconGlyph::FolderBlue,
                            bg_top: 0x2A3B52,
                            bg_bottom: 0x1C2738,
                            target: docs_dir,
                        },
                        AppEntry {
                            name: "下载".to_string(),
                            glyph: IconGlyph::FolderGreen,
                            bg_top: 0x1D4A48,
                            bg_bottom: 0x143332,
                            target: downloads_dir,
                        },
                        AppEntry {
                            name: "代码库".to_string(),
                            glyph: IconGlyph::FolderYellow,
                            bg_top: 0x4E4226,
                            bg_bottom: 0x332B19,
                            target: code_dir,
                        },
                    ],
                },
                // 列 1
                AppGroup {
                    title: "AI 助手".to_string(),
                    col: 1,
                    cols_per_row: 2,
                    icon_kind: GroupIconKind::Bot,
                    items: vec![
                        AppEntry {
                            name: "ChatGPT".to_string(),
                            glyph: IconGlyph::ChatGpt,
                            bg_top: 0x27403B,
                            bg_bottom: 0x192B27,
                            target: "https://chatgpt.com".to_string(),
                        },
                        AppEntry {
                            name: "Claude".to_string(),
                            glyph: IconGlyph::Claude,
                            bg_top: 0xB8734B,
                            bg_bottom: 0x8F5333,
                            target: "https://claude.ai".to_string(),
                        },
                    ],
                },
                AppGroup {
                    title: "日常沟通".to_string(),
                    col: 1,
                    cols_per_row: 2,
                    icon_kind: GroupIconKind::Chat,
                    items: vec![
                        AppEntry {
                            name: "微信".to_string(),
                            glyph: IconGlyph::WeChat,
                            bg_top: 0x2BC468,
                            bg_bottom: 0x1A944C,
                            target: "WeChat.exe".to_string(),
                        },
                        AppEntry {
                            name: "Slack".to_string(),
                            glyph: IconGlyph::Slack,
                            bg_top: 0xFFFFFF,
                            bg_bottom: 0xEAEFF6,
                            target: "https://app.slack.com".to_string(),
                        },
                        AppEntry {
                            name: "Discord".to_string(),
                            glyph: IconGlyph::Discord,
                            bg_top: 0x6775F5,
                            bg_bottom: 0x4B57D4,
                            target: "https://discord.com/app".to_string(),
                        },
                        AppEntry {
                            name: "飞书".to_string(),
                            glyph: IconGlyph::Feishu,
                            bg_top: 0xEFF4FC,
                            bg_bottom: 0xDCE8F8,
                            target: "https://www.feishu.cn".to_string(),
                        },
                    ],
                },
                // 列 2
                AppGroup {
                    title: "效率办公".to_string(),
                    col: 2,
                    cols_per_row: 2,
                    icon_kind: GroupIconKind::Briefcase,
                    items: vec![
                        AppEntry {
                            name: "Notion".to_string(),
                            glyph: IconGlyph::Notion,
                            bg_top: 0x353942,
                            bg_bottom: 0x22252C,
                            target: "https://www.notion.so".to_string(),
                        },
                        AppEntry {
                            name: "Obsidian".to_string(),
                            glyph: IconGlyph::Obsidian,
                            bg_top: 0x382D50,
                            bg_bottom: 0x241D36,
                            target: "https://obsidian.md".to_string(),
                        },
                        AppEntry {
                            name: "Figma".to_string(),
                            glyph: IconGlyph::Figma,
                            bg_top: 0x2E313B,
                            bg_bottom: 0x1D1F27,
                            target: "https://www.figma.com".to_string(),
                        },
                        AppEntry {
                            name: "Arc".to_string(),
                            glyph: IconGlyph::Arc,
                            bg_top: 0x4A3A59,
                            bg_bottom: 0x2B2336,
                            target: "https://arc.net".to_string(),
                        },
                        AppEntry {
                            name: "Todoist".to_string(),
                            glyph: IconGlyph::Todoist,
                            bg_top: 0xDE4B3A,
                            bg_bottom: 0xB83225,
                            target: "https://todoist.com".to_string(),
                        },
                    ],
                },
                AppGroup {
                    title: "媒体娱乐".to_string(),
                    col: 2,
                    cols_per_row: 2,
                    icon_kind: GroupIconKind::Music,
                    items: vec![
                        AppEntry {
                            name: "Bilibili".to_string(),
                            glyph: IconGlyph::Bilibili,
                            bg_top: 0xFB7299,
                            bg_bottom: 0xDB4E76,
                            target: "https://www.bilibili.com".to_string(),
                        },
                        AppEntry {
                            name: "Spotify".to_string(),
                            glyph: IconGlyph::Spotify,
                            bg_top: 0x24C85F,
                            bg_bottom: 0x189A46,
                            target: "https://open.spotify.com".to_string(),
                        },
                    ],
                },
            ],

            username,
            running_apps: Vec::new(),
            flash_phase: false,

            hover_topbar: None,
            hover_panel: None,
            toast: None,
        };

        state.refresh_clock_and_calendar();
        state
    }

    /// 刷新当前 Windows 最小化列表
    pub fn refresh_running_apps(&mut self) {
        self.running_apps = collect_running_apps();
    }

    /// 同步最小化列表各应用的消息通知闪烁状态，返回是否有闪烁项
    pub fn sync_flashing_states(&mut self) -> bool {
        let mut any = false;
        for app in &mut self.running_apps {
            let proxy_flash = app
                .tray_hwnd
                .map(|th| crate::tray_proxy::is_item_flashing(th, app.uid))
                .unwrap_or(false);
            app.is_flashing = proxy_flash || crate::tray::is_exe_flashing(&app.exe_path);
            if app.is_flashing {
                any = true;
            }
        }
        any
    }

    /// 刷新当前时间、下班倒计时、工作进度和本周日历
    pub fn refresh_clock_and_calendar(&mut self) {
        let st = unsafe { GetLocalTime() };
        self.time_str = format!("{:02}:{:02}", st.wHour, st.wMinute);

        const WEEK_CN: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        // SYSTEMTIME.wDayOfWeek: 0=周日, 1=周一..6=周六 -> 转为 0=周一..6=周日
        let wd_mon0 = ((st.wDayOfWeek + 6) % 7) as usize;
        self.date_str = format!("{}月{}日 {}", st.wMonth, st.wDay, WEEK_CN[wd_mon0]);

        // 计算距离下班（默认 18:00）
        let now_mins = st.wHour as i32 * 60 + st.wMinute as i32;
        let start_mins = 9 * 60;
        let end_mins = 18 * 60;
        if now_mins < end_mins {
            let rem = end_mins - now_mins;
            self.off_work_str = format!("{:02}:{:02}", rem / 60, rem % 60);
        } else {
            self.off_work_str = "00:00".to_string();
        }
        let ratio = (now_mins - start_mins) as f32 / (end_mins - start_mins) as f32;
        self.work_progress = ratio.clamp(0.0, 1.0);

        // 本周 7 天（仅当未初始化或今日变化时重构，保留用户点击的 selected_day_idx）
        let today_serial = days_from_civil(st.wYear as i32, st.wMonth as u32, st.wDay as u32);
        let monday_serial = today_serial - wd_mon0 as i64;
        let need_rebuild = self.week_days.is_empty()
            || self
                .week_days
                .get(wd_mon0)
                .map(|d| d.day_num != st.wDay || !d.is_today)
                .unwrap_or(true);

        if need_rebuild {
            self.week_days.clear();
            for i in 0..7 {
                let (_, _, d) = civil_from_days(monday_serial + i as i64);
                self.week_days.push(DayCell {
                    day_num: d as u16,
                    week_label: WEEK_CN[i],
                    is_today: i == wd_mon0,
                    has_event: i == wd_mon0 || i == 4,
                });
            }
            self.selected_day_idx = wd_mon0;
        }
    }

    /// 每秒推进番茄钟与清理过期 Toast
    pub fn tick_second(&mut self) {
        if self.pomodoro_running {
            if self.pomodoro_secs > 0 {
                self.pomodoro_secs -= 1;
            } else {
                self.pomodoro_secs = 25 * 60;
                self.pomodoro_running = false;
                self.show_toast("番茄钟完成，已重置为 25:00");
            }
        }
        if let Some((_, ts)) = &self.toast {
            if ts.elapsed().as_secs_f32() >= 2.6 {
                self.toast = None;
            }
        }
    }

    pub fn pomodoro_str(&self) -> String {
        format!("{:02}:{:02}", self.pomodoro_secs / 60, self.pomodoro_secs % 60)
    }

    pub fn todo_counts(&self) -> (usize, usize) {
        let mut done = 0usize;
        let mut total = 0usize;
        for g in &self.todo_groups {
            for it in &g.items {
                total += 1;
                if it.done {
                    done += 1;
                }
            }
        }
        (done, total)
    }

    pub fn toggle_todo(&mut self, gi: usize, ii: usize) {
        if let Some(g) = self.todo_groups.get_mut(gi) {
            if let Some(item) = g.items.get_mut(ii) {
                item.done = !item.done;
            }
        }
    }

    pub fn submit_new_todo(&mut self) -> bool {
        let trimmed = self.new_todo_text.trim().to_string();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(first) = self.todo_groups.first_mut() {
            first.items.push(TodoItem {
                title: trimmed,
                done: false,
            });
        }
        self.new_todo_text.clear();
        self.show_toast("已添加待办到「今日必做」");
        true
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn all_apps_flat(&self) -> Vec<(usize, usize, &AppEntry)> {
        let q = self.search_text.trim().to_lowercase();
        let mut out = Vec::new();
        for (gi, g) in self.app_groups.iter().enumerate() {
            for (ii, item) in g.items.iter().enumerate() {
                if q.is_empty() || item.name.to_lowercase().contains(&q) {
                    out.push((gi, ii, item));
                }
            }
        }
        out
    }

    pub fn matches_search(&self, name: &str) -> bool {
        let q = self.search_text.trim();
        if q.is_empty() {
            return true;
        }
        name.to_lowercase().contains(&q.to_lowercase())
    }
}

/// Howard Hinnant 算法：公历年月日转自 1970-01-01 的天数（纯整数，无外部依赖）
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as i64;
    let m = m as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era as i64 * 146097 + doe - 719468
}

/// Howard Hinnant 算法：天数转公历年月日
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m as u32, d as u32)
}

#[allow(dead_code)]
fn _assert_systemtime_used(_: SYSTEMTIME) {}
