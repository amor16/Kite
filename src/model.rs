//! 首页状态模型：时间、倒计时、番茄钟、日历、待办、应用分区与底栏数据

use std::time::Instant;

use windows::Win32::Foundation::SYSTEMTIME;
use crate::tray::collect_running_apps;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// 界面主题（与前端 ResolvedTheme 对齐）
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeKind {
    Dark,
    Light,
    Bauhaus,
}

impl ThemeKind {
    pub fn from_str(s: &str) -> Self {
        match s {
            "light" => Self::Light,
            "bauhaus" => Self::Bauhaus,
            _ => Self::Dark,
        }
    }
}

/// 界面语言（与前端 ResolvedLocale 对齐）
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LocaleKind {
    ZhCn,
    En,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

impl LocaleKind {
    /// 读取 Windows 当前用户的系统 UI 语言：中文返回 `ZhCn`，其他语言默认返回 `En`。
    pub fn system_default() -> Self {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        const LANG_CHINESE: u16 = 0x0004;
        if (lang_id & 0x03ff) == LANG_CHINESE {
            Self::ZhCn
        } else {
            Self::En
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "zh-CN" | "zh" => Self::ZhCn,
            "en" => Self::En,
            _ => Self::system_default(),
        }
    }
}

/// 当前聚焦的文本输入区域
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActiveInput {
    None,
    Search,
    NewTodo,
    GroupName,
    PickerSearch,
}

/// 右侧主区域页签
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RightTab {
    Pinned,
    AllApps,
}

/// 「全部应用」筛选
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AllAppFilter {
    All,
    Recent,
    System,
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
    FilterChip(AllAppFilter),
    AllAppSort,
    AllAppRow(usize),
    AllAppPin(usize),
    AllAppLetter(u8), // 0..=25 为 A-Z，26 为 '#'
    TrayItem(usize),
    TrayScrollPrev,
    TrayScrollNext,
    FooterUser,
    FooterWidgets,
    FooterSettings,
    FooterLock,
    FooterPower,
    LoosePin(usize),
    DraftName,
    DraftAdd,
    SaveGroup,
    CancelGroup,
    PickerSearch,
    PickerRow(usize),
    PickerConfirm,
    PickerCancel,
    PickerDismiss,
    PickerChrome,
}

/// 长按拖动时，松手落点
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DragSpot {
    Outside,
    Loose,
    Group(usize),
    Draft,
}

/// 从「全部应用」拖出来的图标
pub struct DragGhost {
    pub app_index: usize,
    pub x: f32,
    pub y: f32,
    pub spot: DragSpot,
}

/// 固定分区前端提交的一个分组
pub struct PinLayoutGroup {
    pub name: String,
    pub icon: Option<String>,
    pub apps: Vec<PinLayoutApp>,
}

pub struct PinLayoutApp {
    pub key: String,
    pub name: String,
    pub path: String,
}

/// 正在新建、尚未保存的分组
#[derive(Clone)]
pub struct GroupDraft {
    pub name: String,
    pub checked: Vec<String>,
    pub picker_open: bool,
    pub picker_query: String,
    pub picker_scroll: f32,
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
    pub week_label_en: &'static str,
    pub is_today: bool,
    pub has_event: bool,
}

/// 应用图标预设风格
#[derive(Clone, Copy)]
#[allow(dead_code)]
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
    #[allow(dead_code)]
    pub col: usize, // 瀑布流不再按这个字段分列，保留给存档兼容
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

    // 全部应用（开始菜单扫描）
    pub all_filter: AllAppFilter,
    pub all_sort_az: bool,
    pub all_scroll: f32,
    pub apps_ready: bool,
    pub installed_apps: Vec<crate::apps::InstalledApp>,
    pub start_pins: Vec<crate::pins::StartPin>,
    pub pin_groups: Vec<crate::pins::PinGroup>,
    pub loose_pins: Vec<AppEntry>,
    pub pins_ready: bool,
    /// 已有 Kite 自己的固定存档，或首次导入已完成
    /// 是否已完成首次开始菜单固定项导入（存档 `start-pins.txt` 存在时为 true）
    pub pins_imported: bool,
    /// 首次导入返回空列表、正在等待 `installed_apps` 就绪后填充默认常用应用
    pub pins_awaiting_fallback: bool,
    pub pin_scroll: f32,
    pub draft: Option<GroupDraft>,
    pub drag: Option<DragGhost>,

    // 最小化列表（底栏）
    pub username: String,
    pub running_apps: Vec<crate::tray::RunningAppIcon>,
    pub tray_scroll: usize,
    pub flash_phase: bool,

    // 交互态
    pub hover_topbar: Option<HitTarget>,
    pub hover_panel: Option<HitTarget>,
    pub toast: Option<(String, Instant)>,

    // 外观主题与语言偏好
    pub theme: ThemeKind,
    pub locale: LocaleKind,
    /// 当前主面板逻辑宽度（随左右停靠大窗口向外扩展）
    pub panel_width: f32,
    /// 左下角「组件」快速启动收纳胶囊是否打开
    pub widget_launcher_open: bool,
}

impl AppState {
    pub fn new() -> Self {
        let username = std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string());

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
            all_filter: AllAppFilter::All,
            all_sort_az: true,
            all_scroll: 0.0,
            apps_ready: false,
            installed_apps: Vec::new(),
            start_pins: Vec::new(),
            pin_groups: crate::pins::load_groups(),
            loose_pins: Vec::new(),
            pins_ready: false,
            pins_imported: false,
            pins_awaiting_fallback: false,
            pin_scroll: 0.0,
            draft: None,
            drag: None,
            app_groups: Vec::new(),

                        username,
            running_apps: Vec::new(),
            tray_scroll: 0,
            flash_phase: false,

            hover_topbar: None,
            hover_panel: None,
            toast: None,

            theme: ThemeKind::Dark,
            locale: LocaleKind::system_default(),
            panel_width: crate::layout::PANEL_W,
            widget_launcher_open: false,
        };

        state.refresh_clock_and_calendar();
        if let Some(pins) = crate::pins::load_pins() {
            state.start_pins = pins;
            state.pins_ready = true;
            state.pins_imported = true;
            state.rebuild_pinned_view();
        }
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
        const WEEK_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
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
                    week_label_en: WEEK_EN[i],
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

    pub fn is_pinned(&self, lnk: &str) -> bool {
        let key = crate::pins::lnk_key(lnk);
        self.start_pins.iter().any(|p| p.key == key)
    }

    /// 首次从系统开始菜单导入的固定列表。已经有存档时忽略。
    /// 若系统确实无固定项且应用扫描已就绪，则自动挑选常见已安装应用做兜底。
    pub fn apply_initial_pins(&mut self, mut incoming: Vec<crate::pins::StartPin>) {
        if self.pins_imported {
            return;
        }
        for pin in &self.start_pins {
            if !incoming.iter().any(|p| p.key == pin.key) {
                incoming.push(pin.clone());
            }
        }
        if incoming.is_empty() {
            if !self.apps_ready {
                // 等待应用扫描完成后再做智能默认兜底，避免把空列表永久写死
                self.pins_awaiting_fallback = true;
                crate::log("[pins] initial import empty, awaiting apps scan for fallback");
                return;
            }
            incoming = crate::pins::pick_default_pins(&self.installed_apps);
            crate::log(&format!(
                "[pins] initial import empty, using {} fallback default pins",
                incoming.len()
            ));
            if incoming.is_empty() {
                // 应用列表也为空时不锁死存档，下次启动再试
                return;
            }
        }
        self.pins_awaiting_fallback = false;
        self.pins_imported = true;
        crate::pins::save_pins(&incoming);
        let known: std::collections::HashSet<&str> =
            incoming.iter().map(|p| p.key.as_str()).collect();
        for group in &mut self.pin_groups {
            group.members.retain(|k| known.contains(k.as_str()));
        }
        self.start_pins = incoming;
        self.pins_ready = true;
        crate::pins::save_groups(&self.pin_groups);
        self.rebuild_pinned_view();
        self.clamp_pin_scroll();
    }

    /// 固定到 Kite：只写 Kite 自己的存档。返回是否新加了固定项。
    pub fn add_kite_pin(&mut self, key: &str, name: &str, target: &str) -> bool {
        if self.start_pins.iter().any(|p| p.key == key) {
            return false;
        }
        self.start_pins.push(crate::pins::StartPin {
            key: key.to_string(),
            name: name.to_string(),
            target: target.to_string(),
        });
        self.persist_pins();
        self.pins_ready = true;
        true
    }

    /// 首次导入完成前先只留在内存，导入时会合并进去，避免提前生成存档导致下次启动跳过导入。
    fn persist_pins(&self) {
        if self.pins_imported {
            crate::pins::save_pins(&self.start_pins);
        }
    }

    /// 前端提交的应用逐个固定。返回新加的数量。
    pub fn pin_apps(&mut self, apps: &[PinLayoutApp]) -> usize {
        let mut added = 0;
        for app in apps {
            let path = app.path.trim();
            if path.is_empty() {
                continue;
            }
            let key = if app.key.is_empty() {
                crate::pins::key_for_target(path)
            } else {
                app.key.clone()
            };
            if self.add_kite_pin(&key, &app.name, path) {
                added += 1;
            }
        }
        if added > 0 {
            self.rebuild_pinned_view();
            self.clamp_pin_scroll();
        }
        added
    }

    /// 用固定分区前端整理好的分组整体替换存档；没进任何分组的固定项自然落回固定列表。
    /// 分组里出现的未固定应用会固定到 Kite。
    pub fn apply_pinned_layout(&mut self, groups: Vec<PinLayoutGroup>) {
        let mut seen = std::collections::HashSet::new();
        let mut next = Vec::with_capacity(groups.len());
        for group in groups {
            let mut members = Vec::new();
            for app in group.apps {
                let key = if self.start_pins.iter().any(|p| p.key == app.key) {
                    app.key
                } else {
                    let path = app.path.trim();
                    if path.is_empty() {
                        continue;
                    }
                    let key = crate::pins::key_for_target(path);
                    self.add_kite_pin(&key, &app.name, path);
                    key
                };
                if seen.insert(key.clone()) {
                    members.push(key);
                }
            }
            let name: String = group
                .name
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let name = name.trim();
            next.push(crate::pins::PinGroup {
                name: if name.is_empty() {
                    "未命名分组".to_string()
                } else {
                    name.to_string()
                },
                icon: group.icon.filter(|i| icon_kind_from_key(i).is_some()),
                members,
            });
        }
        self.pin_groups = next;
        crate::pins::save_groups(&self.pin_groups);
        self.rebuild_pinned_view();
        self.clamp_pin_scroll();
    }

    /// 批量取消固定，只改 Kite 自己的存档。
    pub fn unpin_keys(&mut self, keys: &[String]) {
        let before = self.start_pins.len();
        self.start_pins.retain(|p| !keys.contains(&p.key));
        let removed = before - self.start_pins.len();
        if removed == 0 {
            return;
        }
        self.persist_pins();
        for group in &mut self.pin_groups {
            group.members.retain(|m| !keys.contains(m));
        }
        crate::pins::save_groups(&self.pin_groups);
        self.rebuild_pinned_view();
        self.clamp_pin_scroll();
        self.show_toast(format!("已取消固定 {removed} 个应用"));
    }

    /// 把快捷方式放进分组、瀑布流，或正在编辑的新分组；还没固定的会固定到 Kite。
    pub fn place_lnk(&mut self, lnk: &str, name: &str, spot: DragSpot) {
        if spot == DragSpot::Outside {
            return;
        }
        let key = crate::pins::lnk_key(lnk);
        self.add_kite_pin(&key, name, lnk);
        match spot {
            DragSpot::Group(idx) => {
                let title = self
                    .pin_groups
                    .get(idx)
                    .map(|g| g.name.clone())
                    .unwrap_or_else(|| "分组".to_string());
                for (gi, group) in self.pin_groups.iter_mut().enumerate() {
                    group.members.retain(|m| m != &key);
                    if gi == idx {
                        group.members.push(key.clone());
                    }
                }
                self.show_toast(format!("已放入「{title}」"));
            }
            DragSpot::Draft => {
                if let Some(draft) = &mut self.draft {
                    if !draft.checked.iter().any(|k| k == &key) {
                        draft.checked.push(key.clone());
                    }
                    let count = draft.checked.len();
                    self.show_toast(format!("已加入新分组，共 {count} 个"));
                }
            }
            DragSpot::Loose => {
                for group in &mut self.pin_groups {
                    group.members.retain(|m| m != &key);
                }
                self.show_toast(format!("已放在固定页「{name}」"));
            }
            DragSpot::Outside => {}
        }
        crate::pins::save_groups(&self.pin_groups);
        self.rebuild_pinned_view();
    }

    pub fn begin_draft(&mut self) {
        if self.draft.is_none() {
            self.draft = Some(GroupDraft {
                name: String::new(),
                checked: Vec::new(),
                picker_open: false,
                picker_query: String::new(),
                picker_scroll: 0.0,
            });
        }
        self.right_tab = RightTab::Pinned;
        self.active_input = ActiveInput::GroupName;
        self.caret_visible = true;
        self.pin_scroll = 1.0e6;
        self.clamp_pin_scroll();
    }

    pub fn open_draft_picker(&mut self) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        if draft.name.trim().is_empty() {
            self.show_toast("先写下分组名称");
            self.active_input = ActiveInput::GroupName;
            return;
        }
        draft.picker_open = true;
        self.active_input = ActiveInput::PickerSearch;
        self.caret_visible = true;
    }

    pub fn close_draft_picker(&mut self) {
        if let Some(draft) = &mut self.draft {
            draft.picker_open = false;
        }
        self.active_input = ActiveInput::GroupName;
    }

    pub fn toggle_draft_check(&mut self, app_index: usize) {
        let Some(app) = self.installed_apps.get(app_index) else {
            return;
        };
        let key = crate::pins::lnk_key(&app.lnk_path);
        let Some(draft) = &mut self.draft else {
            return;
        };
        if let Some(pos) = draft.checked.iter().position(|k| k == &key) {
            draft.checked.remove(pos);
        } else {
            draft.checked.push(key);
        }
    }

    /// 保存新分组；勾选但还没固定的应用会固定到 Kite。
    pub fn commit_draft(&mut self) {
        let Some(draft) = self.draft.clone() else {
            return;
        };
        let name = draft.name.trim();
        if name.is_empty() {
            self.show_toast("先写下分组名称");
            self.active_input = ActiveInput::GroupName;
            return;
        }
        if self.pin_groups.iter().any(|g| g.name == name) {
            self.show_toast("已经有同名分组");
            return;
        }
        let mut members = Vec::new();
        for key in &draft.checked {
            for group in &mut self.pin_groups {
                group.members.retain(|m| m != key);
            }
            members.push(key.clone());
            if self.start_pins.iter().any(|p| &p.key == key) {
                continue;
            }
            if let Some((app_name, lnk)) = self
                .installed_apps
                .iter()
                .find(|a| &crate::pins::lnk_key(&a.lnk_path) == key)
                .map(|a| (a.name.clone(), a.lnk_path.clone()))
            {
                self.add_kite_pin(key, &app_name, &lnk);
            }
        }
        self.pin_groups.push(crate::pins::PinGroup {
            name: name.to_string(),
            icon: None,
            members,
        });
        self.draft = None;
        self.active_input = ActiveInput::Search;
        crate::pins::save_groups(&self.pin_groups);
        self.rebuild_pinned_view();
        self.pin_scroll = 0.0;
        self.show_toast(format!("已添加分组「{name}」"));
    }

    pub fn cancel_draft(&mut self) {
        self.draft = None;
        self.active_input = ActiveInput::Search;
    }

    pub fn clamp_pin_scroll(&mut self) {
        let max = crate::layout::compute_panel_layout(self).pin_max_scroll;
        self.pin_scroll = self.pin_scroll.clamp(0.0, max);
    }

    fn rebuild_pinned_view(&mut self) {
        if !self.pins_ready {
            self.app_groups.clear();
            self.loose_pins.clear();
            return;
        }
        let grouped: std::collections::HashSet<&str> = self
            .pin_groups
            .iter()
            .flat_map(|g| g.members.iter().map(String::as_str))
            .collect();
        self.loose_pins = self
            .start_pins
            .iter()
            .filter(|p| !grouped.contains(p.key.as_str()))
            .map(|p| self.entry_for_pin(p))
            .collect();
        self.app_groups = self
            .pin_groups
            .iter()
            .enumerate()
            .map(|(i, group)| {
                let items = group
                    .members
                    .iter()
                    .filter_map(|k| self.start_pins.iter().find(|p| &p.key == k))
                    .map(|p| self.entry_for_pin(p))
                    .collect();
                AppGroup {
                    title: group.name.clone(),
                    col: i % 3,
                    cols_per_row: 2,
                    icon_kind: group
                        .icon
                        .as_deref()
                        .and_then(icon_kind_from_key)
                        .unwrap_or_else(|| group_kind(i)),
                    items,
                }
            })
            .collect();
    }

    fn entry_for_pin(&self, pin: &crate::pins::StartPin) -> AppEntry {
        let name = self
            .installed_apps
            .iter()
            .find(|a| crate::pins::lnk_key(&a.lnk_path) == pin.key)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| pin.name.clone());
        AppEntry {
            name,
            glyph: IconGlyph::Cursor,
            bg_top: 0x2C3544,
            bg_bottom: 0x1A212C,
            target: pin.target.clone(),
        }
    }

    /// 当前筛选 + 搜索 + 排序后的已安装应用下标
    pub fn visible_installed_indices(&self) -> Vec<usize> {
        let q = self.search_text.trim().to_lowercase();
        let mut v: Vec<usize> = self
            .installed_apps
            .iter()
            .enumerate()
            .filter(|(_, app)| {
                let pass = match self.all_filter {
                    AllAppFilter::All => !app.system,
                    AllAppFilter::Recent => app.recent && !app.system,
                    AllAppFilter::System => app.system,
                };
                if !pass {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                app.name.to_lowercase().contains(&q)
                    || app.sort_key.contains(&q)
                    || app.target.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        v.sort_by(|&a, &b| {
            let ea = &self.installed_apps[a];
            let eb = &self.installed_apps[b];
            let ord = crate::apps::section_rank(ea.section)
                .cmp(&crate::apps::section_rank(eb.section))
                .then(ea.sort_key.cmp(&eb.sort_key))
                .then(ea.name.to_lowercase().cmp(&eb.name.to_lowercase()));
            if self.all_sort_az {
                ord
            } else {
                ord.reverse()
            }
        });
        v
    }

    pub fn install_scanned_apps(&mut self, apps: Vec<crate::apps::InstalledApp>) -> bool {
        let changed = !self.apps_ready || self.installed_apps != apps;
        self.installed_apps = apps;
        self.apps_ready = true;
        if self.pins_awaiting_fallback && !self.pins_imported {
            self.apply_initial_pins(Vec::new());
            return true;
        }
        if changed {
            self.rebuild_pinned_view();
        }
        changed
    }

    pub fn toggle_pin(&mut self, idx: usize) {
        let Some(app) = self.installed_apps.get(idx) else {
            return;
        };
        let path = app.lnk_path.clone();
        let name = app.name.clone();
        let key = crate::pins::lnk_key(&path);
        if self.start_pins.iter().any(|p| p.key == key) {
            self.unpin_keys(&[key]);
            return;
        }
        self.add_kite_pin(&key, &name, &path);
        self.rebuild_pinned_view();
        self.show_toast(format!("已固定「{name}」"));
    }

    /// 当前视口里还没缓存图标的快捷方式。提取必须发生在 UI RefCell 借用之外。
    pub fn icon_paths_for_viewport(&self, budget: usize) -> Vec<String> {
        if budget == 0 {
            return Vec::new();
        }
        let layout = crate::layout::compute_panel_layout(self);
        let mut out = Vec::new();
        let push_target = |out: &mut Vec<String>, target: &str| {
            if out.len() >= budget || !is_icon_file(target) {
                return;
            }
            if !crate::apps::icon_is_cached(target) {
                out.push(target.to_string());
            }
        };
        if self.right_tab == RightTab::Pinned {
            for tile in &layout.loose_tiles {
                if let Some(entry) = self.loose_pins.get(tile.index) {
                    push_target(&mut out, &entry.target);
                }
            }
            for group in &layout.pinned_groups {
                let Some(g) = self.app_groups.get(group.group_idx) else {
                    continue;
                };
                for (ii, _, _) in &group.items {
                    if let Some(entry) = g.items.get(*ii) {
                        push_target(&mut out, &entry.target);
                    }
                }
            }
            return out;
        }
        if !self.apps_ready {
            return Vec::new();
        }
        for row in &layout.all_rows {
            if out.len() >= budget {
                break;
            }
            if row.row.bottom < layout.all_viewport.top - 8.0
                || row.row.top > layout.all_viewport.bottom + 40.0
            {
                continue;
            }
            let Some(app) = self.installed_apps.get(row.app_index) else {
                continue;
            };
            push_target(&mut out, &app.lnk_path);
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

fn is_icon_file(target: &str) -> bool {
    let lower = target.to_lowercase();
    lower.ends_with(".lnk") || lower.ends_with(".exe")
}

pub fn icon_kind_from_key(key: &str) -> Option<GroupIconKind> {
    Some(match key {
        "code" => GroupIconKind::Code,
        "bot" => GroupIconKind::Bot,
        "message" => GroupIconKind::Chat,
        "briefcase" => GroupIconKind::Briefcase,
        "gamepad" => GroupIconKind::Music,
        "folder" | "grid" => GroupIconKind::Folder,
        _ => return None,
    })
}

fn group_kind(index: usize) -> GroupIconKind {
    const KINDS: [GroupIconKind; 6] = [
        GroupIconKind::Code,
        GroupIconKind::Bot,
        GroupIconKind::Chat,
        GroupIconKind::Briefcase,
        GroupIconKind::Music,
        GroupIconKind::Folder,
    ];
    KINDS[index % KINDS.len()]
}
