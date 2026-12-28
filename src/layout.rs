//! 统一 DIP 逻辑像素布局计算与命中测试

use crate::apps::{letter_from_index, section_rank};
use crate::model::{AppState, DragSpot, HitTarget, RightTab};

pub const TOPBAR_W: f32 = 1060.0;
pub const TOPBAR_H: f32 = 72.0;
/// WebView2 顶栏宿主窗口（逻辑像素）。D2D 兜底仍用 TOPBAR_W / TOPBAR_H。
pub const TOPBAR_HOST_W: f32 = 772.0; // PANEL_W(740) + 左右各 16px 阴影 padding
pub const TOPBAR_HOST_H: f32 = 660.0;
pub const TOPBAR_CAPSULE_PAD_TOP: f32 = 12.0; // 前端 pt-[12px]
pub const TOPBAR_CAPSULE_H: f32 = 68.0;
pub const WINDOW_GAP: f32 = 14.0;
pub const PANEL_W: f32 = 740.0;
pub const PANEL_H: f32 = 640.0;
/// 每增加一侧大窗口（286px + 12px 间距），主面板与顶栏向外扩宽的逻辑像素
pub const DOCK_COL_EXTRA_W: f32 = 298.0;
/// 顶栏宿主比主面板左右各多出的 16px 阴影留白
pub const TOPBAR_HOST_PAD_X: f32 = 32.0;

#[derive(Clone, Copy, Default)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub const fn new(left: f32, top: f32, width: f32, height: f32) -> Self {
        Self {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn intersects_y(&self, top: f32, bottom: f32) -> bool {
        self.bottom > top && self.top < bottom
    }
}

/// 顶栏布局矩形集合
pub struct TopBarLayout {
    pub search_box: RectF,
    pub search_text: RectF,
    pub ctrl_k_badge: RectF,
    pub clock_rect: RectF,
    pub pomodoro_pill: RectF,
}

pub fn compute_topbar_layout() -> TopBarLayout {
    TopBarLayout {
        search_box: RectF::new(16.0, 14.0, 660.0, 44.0),
        search_text: RectF::new(56.0, 14.0, 558.0, 44.0),
        ctrl_k_badge: RectF::new(622.0, 25.0, 44.0, 22.0),
        clock_rect: RectF::new(720.0, 10.0, 166.0, 52.0),
        pomodoro_pill: RectF::new(900.0, 16.0, 144.0, 40.0),
    }
}

pub fn hit_test_topbar(x: f32, y: f32) -> Option<HitTarget> {
    let l = compute_topbar_layout();
    if l.search_box.contains(x, y) {
        return Some(HitTarget::SearchBox);
    }
    if l.pomodoro_pill.contains(x, y) {
        return Some(HitTarget::PomodoroPill);
    }
    None
}

/// 单个待办条目的布局结果
pub struct TodoItemLayout {
    pub group_idx: usize,
    pub item_idx: usize,
    pub rect: RectF,
    pub checkbox: RectF,
}

/// 单个待办分组标题的布局结果
pub struct TodoGroupLayout {
    pub group_idx: usize,
    pub label_y: f32,
    pub add_btn: RectF,
}

/// 右侧单个分组卡布局结果
pub struct AppGroupLayout {
    pub group_idx: usize,
    pub card: RectF,
    pub items: Vec<(usize, RectF, RectF)>, // (item_idx, hit_rect, icon_rect)
}

/// 瀑布流里的单个未分组图标
pub struct LooseTileLayout {
    pub index: usize,
    pub card: RectF,
    pub icon: RectF,
}

/// 新建分组时的应用勾选层
pub struct PickerLayout {
    pub card: RectF,
    pub search: RectF,
    pub list: RectF,
    pub rows: Vec<(usize, RectF)>,
    pub confirm: RectF,
    pub cancel: RectF,
    pub max_scroll: f32,
}

/// 「全部应用」列表中的一行
pub struct AllAppRowLayout {
    pub app_index: usize,
    pub row: RectF,
    pub icon: RectF,
    pub label: RectF,
    pub pin: RectF,
}

/// 主面板完整布局计算结果
pub struct PanelLayout {
    // 左栏三张卡片
    pub countdown_card: RectF,
    pub countdown_manage_btn: RectF,
    pub countdown_add_btn: RectF,
    pub progress_bar: RectF,
    pub milestone_rects: [RectF; 2],

    pub calendar_card: RectF,
    pub calendar_expand_btn: RectF,
    pub day_cells: Vec<RectF>,

    pub todo_card: RectF,
    pub todo_add_main_btn: RectF,
    pub todo_groups: Vec<TodoGroupLayout>,
    pub todo_items: Vec<TodoItemLayout>,
    pub todo_input: RectF,

    // 右侧顶部与工作区
    pub tab_container: RectF,
    pub tab_pinned: RectF,
    pub tab_all: RectF,
    pub new_group_btn: RectF,
    pub group_settings_btn: RectF,

    pub pinned_groups: Vec<AppGroupLayout>,
    pub pin_viewport: RectF,
    pub pin_max_scroll: f32,
    pub loose_tiles: Vec<LooseTileLayout>,
    pub draft_card: RectF,
    pub draft_name: RectF,
    pub draft_add: RectF,
    pub save_group_btn: RectF,
    pub cancel_group_btn: RectF,
    pub picker: Option<PickerLayout>,

    pub all_viewport: RectF,
    pub all_filters: [RectF; 3],
    pub all_sort_btn: RectF,
    pub all_rows: Vec<AllAppRowLayout>,
    pub all_headers: Vec<(char, RectF)>,
    pub all_letters: Vec<(char, RectF)>,
    pub all_max_scroll: f32,
    /// 字母在内容坐标系中的 y（不含滚动），用于字母条跳转
    pub letter_content_y: Vec<(char, f32)>,

    // 底栏
    pub footer_top: f32,
    pub user_btn: RectF,
    pub footer_widgets: RectF,
    pub tray_area: RectF,
    pub tray_prev_btn: Option<RectF>,
    pub tray_next_btn: Option<RectF>,
    pub tray_items: Vec<(usize, RectF)>,
    pub tray_hidden_left: usize,
    pub tray_hidden_right: usize,
    pub tray_flash_left: bool,
    pub tray_flash_right: bool,
    pub tray_max_scroll: usize,
    pub footer_settings: RectF,
    pub footer_lock: RectF,
    pub footer_power: RectF,
}

pub fn compute_panel_layout(state: &AppState) -> PanelLayout {
    // 左栏
    let left_x = 18.0;
    let left_w = 304.0;

    let countdown_card = RectF::new(left_x, 18.0, left_w, 146.0);
    let countdown_manage_btn = RectF::new(left_x + 218.0, 27.0, 44.0, 22.0);
    let countdown_add_btn = RectF::new(left_x + 268.0, 27.0, 22.0, 22.0);
    let progress_bar = RectF::new(left_x + 14.0, 96.0, left_w - 28.0, 6.0);
    let chip_w = (left_w - 28.0 - 8.0) / 2.0;
    let milestone_rects = [
        RectF::new(left_x + 14.0, 122.0, chip_w, 26.0),
        RectF::new(left_x + 14.0 + chip_w + 8.0, 122.0, chip_w, 26.0),
    ];

    let calendar_card = RectF::new(left_x, 176.0, left_w, 122.0);
    let calendar_expand_btn = RectF::new(left_x + 202.0, 185.0, 88.0, 22.0);
    let mut day_cells = Vec::with_capacity(7);
    let cal_inner_w = left_w - 24.0;
    let day_gap = 4.0;
    let day_w = (cal_inner_w - day_gap * 6.0) / 7.0;
    for i in 0..7 {
        let dx = left_x + 12.0 + i as f32 * (day_w + day_gap);
        day_cells.push(RectF::new(dx, 220.0, day_w, 64.0));
    }

    let todo_card = RectF::new(left_x, 310.0, left_w, 264.0);
    let todo_add_main_btn = RectF::new(left_x + 268.0, 319.0, 22.0, 22.0);
    let todo_input = RectF::new(left_x + 14.0, 530.0, left_w - 28.0, 32.0);

    // 动态分配待办列表区域（最多排布到输入框上方 522.0）
    let mut todo_groups = Vec::new();
    let mut todo_items = Vec::new();
    let mut cur_y = 350.0;
    let max_todo_y = 522.0;

    for (gi, g) in state.todo_groups.iter().enumerate() {
        if cur_y + 22.0 > max_todo_y {
            break;
        }
        todo_groups.push(TodoGroupLayout {
            group_idx: gi,
            label_y: cur_y,
            add_btn: RectF::new(left_x + 86.0, cur_y + 1.0, 18.0, 18.0),
        });
        cur_y += 24.0;

        for (ii, _) in g.items.iter().enumerate() {
            if cur_y + 25.0 > max_todo_y {
                break;
            }
            let row_rect = RectF::new(left_x + 10.0, cur_y, left_w - 20.0, 24.0);
            let cb_rect = RectF::new(left_x + 16.0, cur_y + 5.0, 14.0, 14.0);
            todo_items.push(TodoItemLayout {
                group_idx: gi,
                item_idx: ii,
                rect: row_rect,
                checkbox: cb_rect,
            });
            cur_y += 26.0;
        }
        cur_y += 4.0;
    }

    // 右侧顶部控制行
    let panel_w = state.panel_width.max(PANEL_W);
    let right_x = 338.0;
    let right_w = panel_w - right_x - 18.0;
    let tab_container = RectF::new(right_x, 18.0, 162.0, 32.0);
    let tab_pinned = RectF::new(right_x + 3.0, 21.0, 77.0, 26.0);
    let tab_all = RectF::new(right_x + 82.0, 21.0, 77.0, 26.0);
    let drafting = state.draft.is_some() && state.right_tab == RightTab::Pinned;
    let new_group_btn = if drafting {
        RectF::default()
    } else {
        RectF::new(panel_w - 148.0, 18.0, 92.0, 32.0)
    };
    let group_settings_btn = if drafting {
        RectF::default()
    } else {
        RectF::new(panel_w - 50.0, 18.0, 32.0, 32.0)
    };
    let save_group_btn = if drafting {
        RectF::new(panel_w - 210.0, 18.0, 108.0, 32.0)
    } else {
        RectF::default()
    };
    let cancel_group_btn = if drafting {
        RectF::new(panel_w - 94.0, 18.0, 76.0, 32.0)
    } else {
        RectF::default()
    };

    // 右侧应用区
    let mut pinned_groups = Vec::new();
    let mut pin_viewport = RectF::default();
    let mut pin_max_scroll = 0.0;
    let mut loose_tiles = Vec::new();
    let mut draft_card = RectF::default();
    let mut draft_name = RectF::default();
    let mut draft_add = RectF::default();
    let mut picker = None;
    let mut all_viewport = RectF::default();
    let mut all_filters = [RectF::default(); 3];
    let mut all_sort_btn = RectF::default();
    let mut all_rows = Vec::new();
    let mut all_headers = Vec::new();
    let mut all_letters = Vec::new();
    let mut all_max_scroll = 0.0;
    let mut letter_content_y = Vec::new();

    if state.right_tab == RightTab::Pinned {
        let built = place_pinned(state, right_x, right_w);
        pin_viewport = built.viewport;
        pin_max_scroll = built.max_scroll;
        pinned_groups = built.groups;
        loose_tiles = built.loose;
        draft_card = built.draft_card;
        draft_name = built.draft_name;
        draft_add = built.draft_add;
        picker = built.picker;
    } else {
        let built = build_all_apps_layout(state, right_x);
        all_viewport = built.viewport;
        all_filters = built.filters;
        all_sort_btn = built.sort_btn;
        all_rows = built.rows;
        all_headers = built.headers;
        all_letters = built.letters;
        all_max_scroll = built.max_scroll;
        letter_content_y = built.letter_content_y;
    }

    // 底栏
    let footer_top = PANEL_H - 54.0;
    let user_btn = RectF::new(18.0, footer_top + 10.0, 96.0, 34.0);
    let footer_widgets = RectF::new(122.0, footer_top + 10.0, 74.0, 34.0);
    let tray_left = 208.0;
    let tray_right = panel_w - 138.0;
    let tray_area = RectF::new(tray_left, footer_top + 6.0, (tray_right - tray_left).max(0.0), 42.0);
    let total_apps = state.running_apps.len();
    let step = 38.0;
    let icon_w = 32.0;
    let avail_w = (tray_right - tray_left).max(0.0);
    let cap_no_arrows = if avail_w >= icon_w {
        (((avail_w - icon_w) / step).floor() as usize) + 1
    } else {
        0
    };
    let overflow = total_apps > cap_no_arrows;
    let (tray_prev_btn, tray_next_btn, visible_start, visible_end, tray_max_scroll, tray_items) =
        if !overflow {
            let mut items = Vec::with_capacity(total_apps);
            let mut tx = tray_left + 6.0;
            for idx in 0..total_apps {
                items.push((idx, RectF::new(tx, footer_top + 11.0, icon_w, icon_w)));
                tx += step;
            }
            (None, None, 0, total_apps, 0, items)
        } else {
            let arrow_w = 22.0;
            let arrow_gap = 6.0;
            let prev_btn = RectF::new(tray_left, footer_top + 11.0, arrow_w, icon_w);
            let next_btn = RectF::new(tray_right - arrow_w, footer_top + 11.0, arrow_w, icon_w);
            let inner_left = prev_btn.right + arrow_gap;
            let inner_right = next_btn.left - arrow_gap;
            let inner_w = (inner_right - inner_left).max(0.0);
            let cap = if inner_w >= icon_w {
                ((((inner_w - icon_w) / step).floor() as usize) + 1).max(1)
            } else {
                1
            };
            let max_scroll = total_apps.saturating_sub(cap);
            let start = state.tray_scroll.min(max_scroll);
            let end = (start + cap).min(total_apps);
            let mut items = Vec::with_capacity(end - start);
            let mut tx = inner_left;
            for idx in start..end {
                items.push((idx, RectF::new(tx, footer_top + 11.0, icon_w, icon_w)));
                tx += step;
            }
            (Some(prev_btn), Some(next_btn), start, end, max_scroll, items)
        };
    let tray_hidden_left = visible_start;
    let tray_hidden_right = total_apps.saturating_sub(visible_end);
    let tray_flash_left = state.running_apps[..visible_start]
        .iter()
        .any(|a| a.is_flashing);
    let tray_flash_right = state.running_apps[visible_end..]
        .iter()
        .any(|a| a.is_flashing);
    let footer_settings = RectF::new(panel_w - 126.0, footer_top + 11.0, 32.0, 32.0);
    let footer_lock = RectF::new(panel_w - 88.0, footer_top + 11.0, 32.0, 32.0);
    let footer_power = RectF::new(panel_w - 50.0, footer_top + 11.0, 32.0, 32.0);

    PanelLayout {
        countdown_card,
        countdown_manage_btn,
        countdown_add_btn,
        progress_bar,
        milestone_rects,
        calendar_card,
        calendar_expand_btn,
        day_cells,
        todo_card,
        todo_add_main_btn,
        todo_groups,
        todo_items,
        todo_input,
        tab_container,
        tab_pinned,
        tab_all,
        new_group_btn,
        group_settings_btn,
        pinned_groups,
        pin_viewport,
        pin_max_scroll,
        loose_tiles,
        draft_card,
        draft_name,
        draft_add,
        save_group_btn,
        cancel_group_btn,
        picker,
        all_viewport,
        all_filters,
        all_sort_btn,
        all_rows,
        all_headers,
        all_letters,
        all_max_scroll,
        letter_content_y,
        footer_top,
        user_btn,
        footer_widgets,
        tray_area,
        tray_prev_btn,
        tray_next_btn,
        tray_items,
        tray_hidden_left,
        tray_hidden_right,
        tray_flash_left,
        tray_flash_right,
        tray_max_scroll,
        footer_settings,
        footer_lock,
        footer_power,
    }
}

pub fn hit_test_panel(state: &AppState, x: f32, y: f32) -> Option<HitTarget> {
    let l = compute_panel_layout(state);

    if l.countdown_manage_btn.contains(x, y) {
        return Some(HitTarget::CountdownManage);
    }
    if l.countdown_add_btn.contains(x, y) {
        return Some(HitTarget::CountdownAdd);
    }
    if l.calendar_expand_btn.contains(x, y) {
        return Some(HitTarget::CalendarExpand);
    }
    for (idx, r) in l.day_cells.iter().enumerate() {
        if r.contains(x, y) {
            return Some(HitTarget::CalendarDay(idx));
        }
    }
    if l.todo_add_main_btn.contains(x, y) {
        return Some(HitTarget::TodoAddMain);
    }
    for g in &l.todo_groups {
        if g.add_btn.contains(x, y) {
            return Some(HitTarget::TodoAddGroup(g.group_idx));
        }
    }
    for it in &l.todo_items {
        if it.rect.contains(x, y) {
            return Some(HitTarget::TodoItem(it.group_idx, it.item_idx));
        }
    }
    if l.todo_input.contains(x, y) {
        return Some(HitTarget::TodoNewInput);
    }

    if l.tab_pinned.contains(x, y) {
        return Some(HitTarget::TabPinned);
    }
    if l.tab_all.contains(x, y) {
        return Some(HitTarget::TabAllApps);
    }
    if state.right_tab == RightTab::Pinned {
        if let Some(picker) = &l.picker {
            if picker.search.contains(x, y) {
                return Some(HitTarget::PickerSearch);
            }
            if picker.confirm.contains(x, y) {
                return Some(HitTarget::PickerConfirm);
            }
            if picker.cancel.contains(x, y) {
                return Some(HitTarget::PickerCancel);
            }
            if picker.list.contains(x, y) {
                for (idx, row) in &picker.rows {
                    if row.contains(x, y) {
                        return Some(HitTarget::PickerRow(*idx));
                    }
                }
            }
            if picker.card.contains(x, y) {
                return Some(HitTarget::PickerChrome);
            }
            if l.pin_viewport.contains(x, y) {
                return Some(HitTarget::PickerDismiss);
            }
        }
        if l.save_group_btn.width() > 1.0 && l.save_group_btn.contains(x, y) {
            return Some(HitTarget::SaveGroup);
        }
        if l.cancel_group_btn.width() > 1.0 && l.cancel_group_btn.contains(x, y) {
            return Some(HitTarget::CancelGroup);
        }
        if l.new_group_btn.width() > 1.0 && l.new_group_btn.contains(x, y) {
            return Some(HitTarget::NewGroupBtn);
        }
        if l.group_settings_btn.width() > 1.0 && l.group_settings_btn.contains(x, y) {
            return Some(HitTarget::GroupSettingsBtn);
        }
        if l.draft_name.width() > 1.0 && l.draft_name.contains(x, y) {
            return Some(HitTarget::DraftName);
        }
        if l.draft_add.width() > 1.0 && l.draft_add.contains(x, y) {
            return Some(HitTarget::DraftAdd);
        }
        if l.pin_viewport.contains(x, y) {
            for g in &l.pinned_groups {
                for (ii, hit_r, _) in &g.items {
                    if hit_r.contains(x, y) {
                        return Some(HitTarget::AppItem(g.group_idx, *ii));
                    }
                }
            }
            for tile in &l.loose_tiles {
                if tile.card.contains(x, y) {
                    return Some(HitTarget::LoosePin(tile.index));
                }
            }
        }
    } else {
        for (i, r) in l.all_filters.iter().enumerate() {
            if r.contains(x, y) {
                let filter = match i {
                    0 => crate::model::AllAppFilter::All,
                    1 => crate::model::AllAppFilter::Recent,
                    _ => crate::model::AllAppFilter::System,
                };
                return Some(HitTarget::FilterChip(filter));
            }
        }
        if l.all_sort_btn.contains(x, y) {
            return Some(HitTarget::AllAppSort);
        }
        for (i, r) in l.all_letters.iter().enumerate() {
            if r.1.contains(x, y) {
                return Some(HitTarget::AllAppLetter(i as u8));
            }
        }
        if l.all_viewport.contains(x, y) {
            for row in &l.all_rows {
                if !row.row.intersects_y(l.all_viewport.top, l.all_viewport.bottom) {
                    continue;
                }
                let pinned = state
                    .installed_apps
                    .get(row.app_index)
                    .map(|a| state.is_pinned(&a.lnk_path))
                    .unwrap_or(false);
                let pin_visible = pinned
                    || state.hover_panel == Some(HitTarget::AllAppRow(row.app_index))
                    || state.hover_panel == Some(HitTarget::AllAppPin(row.app_index));
                if pin_visible && row.pin.contains(x, y) {
                    return Some(HitTarget::AllAppPin(row.app_index));
                }
                if row.row.contains(x, y) {
                    return Some(HitTarget::AllAppRow(row.app_index));
                }
            }
        }
    }

    if l.user_btn.contains(x, y) {
        return Some(HitTarget::FooterUser);
    }
    if l.footer_widgets.contains(x, y) {
        return Some(HitTarget::FooterWidgets);
    }
    if let Some(prev) = l.tray_prev_btn {
        if prev.contains(x, y) {
            return Some(HitTarget::TrayScrollPrev);
        }
    }
    if let Some(next) = l.tray_next_btn {
        if next.contains(x, y) {
            return Some(HitTarget::TrayScrollNext);
        }
    }
    for &(idx, r) in &l.tray_items {
        if r.contains(x, y) {
            return Some(HitTarget::TrayItem(idx));
        }
    }
    if l.footer_settings.contains(x, y) {
        return Some(HitTarget::FooterSettings);
    }
    if l.footer_lock.contains(x, y) {
        return Some(HitTarget::FooterLock);
    }
    if l.footer_power.contains(x, y) {
        return Some(HitTarget::FooterPower);
    }

    None
}

struct PinnedBuilt {
    viewport: RectF,
    max_scroll: f32,
    groups: Vec<AppGroupLayout>,
    loose: Vec<LooseTileLayout>,
    draft_card: RectF,
    draft_name: RectF,
    draft_add: RectF,
    picker: Option<PickerLayout>,
}

fn place_pinned(state: &AppState, right_x: f32, right_w: f32) -> PinnedBuilt {
    let footer_top = PANEL_H - 54.0;
    let viewport = RectF::new(right_x, 60.0, right_w, footer_top - 68.0);
    let col_gap = 14.0;
    let col_w = (right_w - col_gap * 2.0) / 3.0;
    let mut col_y = [0.0_f32; 3];

    let mut seat = |height: f32| -> (usize, f32) {
        let col = (0..3)
            .min_by(|&a, &b| col_y[a].partial_cmp(&col_y[b]).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(0);
        let y = col_y[col];
        col_y[col] = y + height + 14.0;
        (col, y)
    };

    let scroll = state.pin_scroll;
    let mut groups = Vec::new();
    for (gi, g) in state.app_groups.iter().enumerate() {
        let cols = g.cols_per_row.max(1);
        let rows = ((g.items.len().max(1) + cols - 1) / cols).max(1);
        let header_h = 40.0;
        let cell_h = 84.0;
        let card_h = header_h + (rows as f32) * cell_h + 10.0;
        let (col, cy) = seat(card_h);
        let gx = right_x + col as f32 * (col_w + col_gap);
        let gy = viewport.top + cy - scroll;
        let card = RectF::new(gx, gy, col_w, card_h);
        let inner_x = gx + 12.0;
        let inner_w = col_w - 24.0;
        let cell_w = inner_w / cols as f32;
        let mut item_rects = Vec::with_capacity(g.items.len());
        for (ii, _) in g.items.iter().enumerate() {
            let r = ii / cols;
            let c = ii % cols;
            let cx = inner_x + c as f32 * cell_w;
            let iy = gy + header_h + r as f32 * cell_h;
            let hit_rect = RectF::new(cx + 2.0, iy, cell_w - 4.0, cell_h - 4.0);
            let icon_size = 46.0;
            let icon_rect = RectF::new(cx + (cell_w - icon_size) / 2.0, iy + 4.0, icon_size, icon_size);
            item_rects.push((ii, hit_rect, icon_rect));
        }
        groups.push(AppGroupLayout {
            group_idx: gi,
            card,
            items: item_rects,
        });
    }

    let loose_h = 108.0;
    let mut loose = Vec::new();
    for li in 0..state.loose_pins.len() {
        let (col, cy) = seat(loose_h);
        let gx = right_x + col as f32 * (col_w + col_gap);
        let gy = viewport.top + cy - scroll;
        let card = RectF::new(gx, gy, col_w, loose_h);
        let icon = RectF::new(gx + (col_w - 46.0) / 2.0, gy + 16.0, 46.0, 46.0);
        loose.push(LooseTileLayout {
            index: li,
            card,
            icon,
        });
    }

    let mut draft_card = RectF::default();
    let mut draft_name = RectF::default();
    let mut draft_add = RectF::default();
    if state.draft.is_some() {
        let card_h = 176.0;
        let (col, cy) = seat(card_h);
        let gx = right_x + col as f32 * (col_w + col_gap);
        let gy = viewport.top + cy - scroll;
        draft_card = RectF::new(gx, gy, col_w, card_h);
        draft_name = RectF::new(gx + 12.0, gy + 40.0, col_w - 24.0, 32.0);
        draft_add = RectF::new(gx + 12.0, gy + 82.0, col_w - 24.0, 78.0);
    }

    drop(seat);
    let content_h = col_y[0].max(col_y[1]).max(col_y[2]);
    let max_scroll = (content_h - viewport.height()).max(0.0);
    let picker = build_picker(state, right_x, right_w);

    PinnedBuilt {
        viewport,
        max_scroll,
        groups,
        loose,
        draft_card,
        draft_name,
        draft_add,
        picker,
    }
}

fn picker_indices(state: &AppState) -> Vec<usize> {
    let q = state
        .draft
        .as_ref()
        .map(|d| d.picker_query.trim().to_lowercase())
        .unwrap_or_default();
    state
        .installed_apps
        .iter()
        .enumerate()
        .filter(|(_, app)| {
            q.is_empty()
                || app.name.to_lowercase().contains(&q)
                || app.target.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

fn build_picker(state: &AppState, right_x: f32, right_w: f32) -> Option<PickerLayout> {
    let draft = state.draft.as_ref()?;
    if !draft.picker_open {
        return None;
    }
    let w = 360.0;
    let h = 420.0;
    let left = right_x + (right_w - w) * 0.5;
    let top = 96.0;
    let card = RectF::new(left, top, w, h);
    let search = RectF::new(left + 16.0, top + 48.0, w - 32.0, 32.0);
    let list = RectF::new(left + 16.0, top + 90.0, w - 32.0, h - 154.0);
    let confirm = RectF::new(left + w - 132.0, top + h - 48.0, 116.0, 32.0);
    let cancel = RectF::new(left + w - 214.0, top + h - 48.0, 72.0, 32.0);
    let indices = picker_indices(state);
    let row_h = 34.0;
    let mut rows = Vec::new();
    for (i, idx) in indices.iter().enumerate() {
        let y = list.top + i as f32 * row_h - draft.picker_scroll;
        let row = RectF::new(list.left, y, list.width(), row_h - 2.0);
        if row.bottom > list.top && row.top < list.bottom {
            rows.push((*idx, row));
        }
    }
    let max_scroll = (indices.len() as f32 * row_h - list.height()).max(0.0);
    Some(PickerLayout {
        card,
        search,
        list,
        rows,
        confirm,
        cancel,
        max_scroll,
    })
}

pub fn pin_drop_spot(state: &AppState, x: f32, y: f32) -> DragSpot {
    let l = compute_panel_layout(state);
    if state.right_tab != RightTab::Pinned {
        return DragSpot::Outside;
    }
    if l.draft_card.width() > 1.0 && l.draft_card.contains(x, y) {
        return DragSpot::Draft;
    }
    for g in &l.pinned_groups {
        if g.card.contains(x, y) && l.pin_viewport.contains(x, y) {
            return DragSpot::Group(g.group_idx);
        }
    }
    if l.pin_viewport.contains(x, y) {
        return DragSpot::Loose;
    }
    DragSpot::Outside
}

struct AllAppsBuilt {
    viewport: RectF,
    filters: [RectF; 3],
    sort_btn: RectF,
    rows: Vec<AllAppRowLayout>,
    headers: Vec<(char, RectF)>,
    letters: Vec<(char, RectF)>,
    max_scroll: f32,
    letter_content_y: Vec<(char, f32)>,
}

const ALL_ROW_H: f32 = 42.0;
const ALL_ROW_GAP: f32 = 6.0;
const ALL_HEAD_H: f32 = 22.0;
const ALL_SEC_GAP: f32 = 12.0;

fn build_all_apps_layout(state: &AppState, right_x: f32) -> AllAppsBuilt {
    let panel_w = state.panel_width.max(PANEL_W);
    let filters = [
        RectF::new(right_x, 56.0, 56.0, 28.0),
        RectF::new(right_x + 64.0, 56.0, 88.0, 28.0),
        RectF::new(right_x + 160.0, 56.0, 88.0, 28.0),
    ];
    let sort_btn = RectF::new(panel_w - 136.0, 56.0, 118.0, 28.0);
    let viewport = RectF::new(right_x, 96.0, panel_w - right_x - 36.0, PANEL_H - 54.0 - 8.0 - 96.0);

    let indices = state.visible_installed_indices();
    let mut groups: Vec<(char, Vec<usize>)> = Vec::new();
    for idx in indices {
        let Some(app) = state.installed_apps.get(idx) else {
            continue;
        };
        if groups.last().map(|(c, _)| *c) == Some(app.section) {
            groups.last_mut().unwrap().1.push(idx);
        } else {
            groups.push((app.section, vec![idx]));
        }
    }

    let heights: Vec<f32> = groups
        .iter()
        .map(|(_, items)| {
            let rows = items.len() as f32;
            ALL_HEAD_H + rows * ALL_ROW_H + (rows - 1.0).max(0.0) * ALL_ROW_GAP + ALL_SEC_GAP
        })
        .collect();
    let total_h: f32 = heights.iter().copied().sum();
    let mut acc = 0.0;
    let mut split = groups.len();
    for (i, h) in heights.iter().enumerate() {
        if i > 0 && acc >= total_h * 0.5 {
            split = i;
            break;
        }
        acc += h;
    }
    if groups.len() <= 1 {
        split = groups.len();
    }

    let gap = 10.0;
    let col_w = ((viewport.width() - gap) / 2.0).max(120.0);
    let mut rows = Vec::new();
    let mut headers = Vec::new();
    let mut letter_content_y = Vec::new();
    let left_h = place_column(
        &groups[..split],
        viewport.left,
        col_w,
        viewport.top,
        state.all_scroll,
        &mut rows,
        &mut headers,
        &mut letter_content_y,
    );
    let right_h = place_column(
        &groups[split..],
        viewport.left + col_w + gap,
        col_w,
        viewport.top,
        state.all_scroll,
        &mut rows,
        &mut headers,
        &mut letter_content_y,
    );
    let content_h = left_h.max(right_h);
    let max_scroll = (content_h - viewport.height()).max(0.0);

    let mut letters = Vec::with_capacity(27);
    let cell_h = viewport.height() / 27.0;
    for i in 0..27u8 {
        let ch = letter_from_index(i);
        letters.push((
            ch,
            RectF::new(panel_w - 28.0, viewport.top + i as f32 * cell_h, 22.0, cell_h),
        ));
    }

    AllAppsBuilt {
        viewport,
        filters,
        sort_btn,
        rows,
        headers,
        letters,
        max_scroll,
        letter_content_y,
    }
}

fn place_column(
    groups: &[(char, Vec<usize>)],
    col_x: f32,
    col_w: f32,
    viewport_top: f32,
    scroll: f32,
    rows: &mut Vec<AllAppRowLayout>,
    headers: &mut Vec<(char, RectF)>,
    letter_content_y: &mut Vec<(char, f32)>,
) -> f32 {
    let mut y = 0.0;
    for (letter, idxs) in groups {
        letter_content_y.push((*letter, y));
        let hy = viewport_top + y - scroll;
        headers.push((*letter, RectF::new(col_x + 2.0, hy, 36.0, ALL_HEAD_H)));
        y += ALL_HEAD_H;
        for (n, idx) in idxs.iter().enumerate() {
            let ry = viewport_top + y - scroll;
            let row = RectF::new(col_x, ry, col_w, ALL_ROW_H);
            let icon = RectF::new(row.left + 8.0, row.top + 7.0, 28.0, 28.0);
            let pin = RectF::new(row.right - 72.0, row.top + 8.0, 62.0, 26.0);
            let label = RectF::new(
                icon.right + 10.0,
                row.top,
                pin.left - icon.right - 16.0,
                ALL_ROW_H,
            );
            rows.push(AllAppRowLayout {
                app_index: *idx,
                row,
                icon,
                label,
                pin,
            });
            y += ALL_ROW_H;
            if n + 1 != idxs.len() {
                y += ALL_ROW_GAP;
            }
        }
        y += ALL_SEC_GAP;
    }
    y
}

/// 字母索引点击后应滚到的偏移
pub fn scroll_for_letter(state: &AppState, letter: char) -> f32 {
    let layout = compute_panel_layout(state);
    if layout.letter_content_y.is_empty() {
        return 0.0;
    }
    let rank = section_rank(letter);
    let y = if let Some((_, cy)) = layout
        .letter_content_y
        .iter()
        .find(|(c, _)| section_rank(*c) >= rank)
    {
        *cy
    } else {
        layout
            .letter_content_y
            .last()
            .map(|(_, cy)| *cy)
            .unwrap_or(0.0)
    };
    y.clamp(0.0, layout.all_max_scroll)
}
