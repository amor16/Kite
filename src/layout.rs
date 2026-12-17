//! 统一 DIP 逻辑像素布局计算与命中测试

use crate::model::{AppState, HitTarget, RightTab};

pub const TOPBAR_W: f32 = 1060.0;
pub const TOPBAR_H: f32 = 72.0;
pub const WINDOW_GAP: f32 = 14.0;
pub const PANEL_W: f32 = 1060.0;
pub const PANEL_H: f32 = 640.0;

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
    pub all_app_items: Vec<(usize, usize, usize, RectF, RectF)>, // (flat_idx, gi, ii, hit_rect, icon_rect)

    // 底栏
    pub footer_top: f32,
    pub user_btn: RectF,
    pub tray_items: Vec<RectF>,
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
    let calendar_expand_btn = RectF::new(left_x + 210.0, 185.0, 80.0, 22.0);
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
    let right_x = 338.0;
    let right_w = PANEL_W - right_x - 18.0; // 704.0
    let tab_container = RectF::new(right_x, 18.0, 162.0, 32.0);
    let tab_pinned = RectF::new(right_x + 3.0, 21.0, 77.0, 26.0);
    let tab_all = RectF::new(right_x + 82.0, 21.0, 77.0, 26.0);
    let new_group_btn = RectF::new(PANEL_W - 148.0, 18.0, 92.0, 32.0);
    let group_settings_btn = RectF::new(PANEL_W - 50.0, 18.0, 32.0, 32.0);

    // 右侧应用区
    let mut pinned_groups = Vec::new();
    let mut all_app_items = Vec::new();

    if state.right_tab == RightTab::Pinned {
        let col_gap = 14.0;
        let col_w = (right_w - col_gap * 2.0) / 3.0;
        let mut col_y = [64.0_f32; 3];

        for (gi, g) in state.app_groups.iter().enumerate() {
            let col = g.col.min(2);
            let gx = right_x + col as f32 * (col_w + col_gap);
            let gy = col_y[col];

            let cols = g.cols_per_row.max(1);
            let rows = (g.items.len() + cols - 1) / cols;
            let header_h = 40.0;
            let cell_h = 84.0;
            let card_h = header_h + (rows as f32) * cell_h + 10.0;

            let card = RectF::new(gx, gy, col_w, card_h);
            let inner_x = gx + 12.0;
            let inner_w = col_w - 24.0;
            let cell_w = inner_w / cols as f32;

            let mut item_rects = Vec::with_capacity(g.items.len());
            for (ii, _) in g.items.iter().enumerate() {
                let r = ii / cols;
                let c = ii % cols;
                let cx = inner_x + c as f32 * cell_w;
                let cy = gy + header_h + r as f32 * cell_h;
                let hit_rect = RectF::new(cx + 2.0, cy, cell_w - 4.0, cell_h - 4.0);
                let icon_size = 46.0;
                let icon_x = cx + (cell_w - icon_size) / 2.0;
                let icon_y = cy + 4.0;
                let icon_rect = RectF::new(icon_x, icon_y, icon_size, icon_size);
                item_rects.push((ii, hit_rect, icon_rect));
            }

            pinned_groups.push(AppGroupLayout {
                group_idx: gi,
                card,
                items: item_rects,
            });
            col_y[col] += card_h + 14.0;
        }
    } else {
        let flat = state.all_apps_flat();
        let cols = 7usize;
        let cell_w = right_w / cols as f32;
        let cell_h = 92.0;
        let start_y = 66.0;
        for (flat_idx, (gi, ii, _)) in flat.into_iter().enumerate() {
            let r = flat_idx / cols;
            let c = flat_idx % cols;
            if r >= 5 {
                break;
            }
            let cx = right_x + c as f32 * cell_w;
            let cy = start_y + r as f32 * cell_h;
            let hit_rect = RectF::new(cx + 4.0, cy, cell_w - 8.0, cell_h - 6.0);
            let icon_size = 48.0;
            let icon_rect = RectF::new(cx + (cell_w - icon_size) / 2.0, cy + 6.0, icon_size, icon_size);
            all_app_items.push((flat_idx, gi, ii, hit_rect, icon_rect));
        }
    }

    // 底栏
    let footer_top = PANEL_H - 54.0;
    let user_btn = RectF::new(18.0, footer_top + 10.0, 96.0, 34.0);
    let mut tray_items = Vec::with_capacity(state.running_apps.len());
    let mut tx = 142.0;
    let max_tx = PANEL_W - 146.0;
    for _ in 0..state.running_apps.len() {
        if tx + 32.0 > max_tx {
            break;
        }
        tray_items.push(RectF::new(tx, footer_top + 11.0, 32.0, 32.0));
        tx += 38.0;
    }
    let footer_settings = RectF::new(PANEL_W - 126.0, footer_top + 11.0, 32.0, 32.0);
    let footer_lock = RectF::new(PANEL_W - 88.0, footer_top + 11.0, 32.0, 32.0);
    let footer_power = RectF::new(PANEL_W - 50.0, footer_top + 11.0, 32.0, 32.0);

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
        all_app_items,
        footer_top,
        user_btn,
        tray_items,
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
    if l.new_group_btn.contains(x, y) {
        return Some(HitTarget::NewGroupBtn);
    }
    if l.group_settings_btn.contains(x, y) {
        return Some(HitTarget::GroupSettingsBtn);
    }

    for g in &l.pinned_groups {
        for (ii, hit_r, _) in &g.items {
            if hit_r.contains(x, y) {
                return Some(HitTarget::AppItem(g.group_idx, *ii));
            }
        }
    }
    for (flat_idx, _, _, hit_r, _) in &l.all_app_items {
        if hit_r.contains(x, y) {
            return Some(HitTarget::AllAppItem(*flat_idx));
        }
    }

    if l.user_btn.contains(x, y) {
        return Some(HitTarget::FooterUser);
    }
    for (idx, r) in l.tray_items.iter().enumerate() {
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
