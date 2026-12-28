//! Direct2D + DirectWrite 硬件/混合渲染器：配合 Win11 DWM Acrylic 实现半透明玻璃面板

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1LinearGradientBrush,
    ID2D1SolidColorBrush, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES,     D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::apps::section_rank;
use crate::layout::{
    compute_panel_layout, compute_topbar_layout, PanelLayout, RectF, PANEL_H, PANEL_W, TOPBAR_H,
    TOPBAR_W,
};
use crate::model::{
    ActiveInput, AllAppFilter, AppEntry, AppState, GroupIconKind, HitTarget, IconGlyph,
    LocaleKind, RightTab, ThemeKind,
};
use crate::tray::IconRgba;

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn rgba(hex: u32, alpha: f32) -> D2D1_COLOR_F {
    let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (hex & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r, g, b, a: alpha }
}

fn d2d_rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn rounded(r: RectF, rad: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: d2d_rect(r),
        radiusX: rad,
        radiusY: rad,
    }
}

/// 字体样式缓存，避免每帧重复创建 TextFormat
struct TextFormats {
    f10_5: IDWriteTextFormat,
    f11: IDWriteTextFormat,
    f11_center: IDWriteTextFormat,
    f12: IDWriteTextFormat,
    f12_semi: IDWriteTextFormat,
    f12_semi_center: IDWriteTextFormat,
    f12_mono: IDWriteTextFormat,
    f13_semi: IDWriteTextFormat,
    f14: IDWriteTextFormat,
    f14_semi_center: IDWriteTextFormat,
    f16_bold_center: IDWriteTextFormat,
    f24_bold_right: IDWriteTextFormat,
    f26_bold_right: IDWriteTextFormat,
    f11_right: IDWriteTextFormat,
}

impl TextFormats {
    unsafe fn new(dw: &IDWriteFactory) -> windows::core::Result<Self> {
        let make = |size: f32,
                    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
                    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
                    valign: windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT|
         -> windows::core::Result<IDWriteTextFormat> {
            let font_name = wide("Microsoft YaHei UI");
            let locale = wide("zh-CN");
            let fmt = dw.CreateTextFormat(
                PCWSTR(font_name.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale.as_ptr()),
            )?;
            fmt.SetTextAlignment(align)?;
            fmt.SetParagraphAlignment(valign)?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(fmt)
        };

        let make_mono = |size: f32| -> windows::core::Result<IDWriteTextFormat> {
            let font_name = wide("Cascadia Mono");
            let locale = wide("en-US");
            let fmt = dw.CreateTextFormat(
                PCWSTR(font_name.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale.as_ptr()),
            )?;
            fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(fmt)
        };

        Ok(Self {
            f10_5: make(
                10.5,
                DWRITE_FONT_WEIGHT_REGULAR,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f11: make(
                11.0,
                DWRITE_FONT_WEIGHT_REGULAR,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f11_center: make(
                11.0,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f12: make(
                12.0,
                DWRITE_FONT_WEIGHT_REGULAR,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f12_semi: make(
                12.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f12_semi_center: make(
                12.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f12_mono: make_mono(11.5)?,
            f13_semi: make(
                13.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f14: make(
                14.0,
                DWRITE_FONT_WEIGHT_REGULAR,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f14_semi_center: make(
                14.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f16_bold_center: make(
                16.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f24_bold_right: make(
                24.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            f26_bold_right: make(
                26.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            )?,
            f11_right: make(
                11.0,
                DWRITE_FONT_WEIGHT_REGULAR,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
        })
    }
}

#[derive(Clone, Copy)]
struct ColorAlpha {
    hex: u32,
    alpha: f32,
}

impl ColorAlpha {
    const fn new(hex: u32, alpha: f32) -> Self {
        Self { hex, alpha }
    }
}

struct PanelPalette {
    panel_bg: ColorAlpha,
    panel_border: ColorAlpha,
    border_width: f32,
    card_bg: ColorAlpha,
    card_border: ColorAlpha,
    card_radius: f32,
    text_primary: ColorAlpha,
    text_secondary: ColorAlpha,
    text_muted: ColorAlpha,
    icon_muted: ColorAlpha,
    pill_bg: ColorAlpha,
    pill_hover_bg: ColorAlpha,
    pill_border: ColorAlpha,
    pill_text: ColorAlpha,
    input_bg: ColorAlpha,
    input_hover_bg: ColorAlpha,
    input_focus_bg: ColorAlpha,
    input_border: ColorAlpha,
    input_focus_border: ColorAlpha,
    accent: ColorAlpha,
    progress_track: ColorAlpha,
    progress_tick: ColorAlpha,
    progress_from: ColorAlpha,
    progress_to: ColorAlpha,
    milestone_bg: ColorAlpha,
    milestone_border: ColorAlpha,
    milestone_heart: ColorAlpha,
    milestone_star: ColorAlpha,
    day_hover_bg: ColorAlpha,
    day_selected_bg: ColorAlpha,
    day_selected_border: ColorAlpha,
    day_today_accent: ColorAlpha,
    todo_hover_bg: ColorAlpha,
    checkbox_checked_bg: ColorAlpha,
    checkbox_border: ColorAlpha,
    divider: ColorAlpha,
    tray_bg: ColorAlpha,
    tray_hover_bg: ColorAlpha,
    tray_border: ColorAlpha,
    tray_hover_border: ColorAlpha,
    tray_indicator: ColorAlpha,
    power_icon: ColorAlpha,
    tooltip_bg: ColorAlpha,
    tooltip_border: ColorAlpha,
    tooltip_text: ColorAlpha,
    toast_bg: ColorAlpha,
    toast_border: ColorAlpha,
    toast_text: ColorAlpha,
    bauhaus_index: bool,
    bauhaus_index_color: ColorAlpha,
}

impl PanelPalette {
    fn for_theme(theme: ThemeKind) -> Self {
        match theme {
            ThemeKind::Dark => Self {
                panel_bg: ColorAlpha::new(0x131A26, 0.72),
                panel_border: ColorAlpha::new(0xFFFFFF, 0.14),
                border_width: 1.0,
                card_bg: ColorAlpha::new(0xFFFFFF, 0.055),
                card_border: ColorAlpha::new(0xFFFFFF, 0.095),
                card_radius: 12.0,
                text_primary: ColorAlpha::new(0xF4F7FC, 0.98),
                text_secondary: ColorAlpha::new(0xA9B4C6, 0.88),
                text_muted: ColorAlpha::new(0x8E9AAE, 0.78),
                icon_muted: ColorAlpha::new(0xA8B8CE, 0.92),
                pill_bg: ColorAlpha::new(0xFFFFFF, 0.06),
                pill_hover_bg: ColorAlpha::new(0xFFFFFF, 0.14),
                pill_border: ColorAlpha::new(0xFFFFFF, 0.11),
                pill_text: ColorAlpha::new(0xC6D1E2, 0.95),
                input_bg: ColorAlpha::new(0xFFFFFF, 0.04),
                input_hover_bg: ColorAlpha::new(0xFFFFFF, 0.06),
                input_focus_bg: ColorAlpha::new(0xFFFFFF, 0.08),
                input_border: ColorAlpha::new(0xFFFFFF, 0.10),
                input_focus_border: ColorAlpha::new(0x5B9DFF, 0.55),
                accent: ColorAlpha::new(0x4F9CF9, 0.95),
                progress_track: ColorAlpha::new(0xFFFFFF, 0.10),
                progress_tick: ColorAlpha::new(0xFFFFFF, 0.18),
                progress_from: ColorAlpha::new(0x2D88FF, 0.95),
                progress_to: ColorAlpha::new(0x22D59B, 0.95),
                milestone_bg: ColorAlpha::new(0xFFFFFF, 0.06),
                milestone_border: ColorAlpha::new(0xFFFFFF, 0.10),
                milestone_heart: ColorAlpha::new(0xFF6B6B, 0.95),
                milestone_star: ColorAlpha::new(0xF7B731, 0.95),
                day_hover_bg: ColorAlpha::new(0xFFFFFF, 0.08),
                day_selected_bg: ColorAlpha::new(0x2F7CF6, 0.34),
                day_selected_border: ColorAlpha::new(0x5AA0FF, 0.90),
                day_today_accent: ColorAlpha::new(0x5BA0FF, 0.95),
                todo_hover_bg: ColorAlpha::new(0xFFFFFF, 0.06),
                checkbox_checked_bg: ColorAlpha::new(0x52647F, 0.85),
                checkbox_border: ColorAlpha::new(0x7E8CA3, 0.72),
                divider: ColorAlpha::new(0xFFFFFF, 0.10),
                tray_bg: ColorAlpha::new(0xFFFFFF, 0.06),
                tray_hover_bg: ColorAlpha::new(0xFFFFFF, 0.14),
                tray_border: ColorAlpha::new(0xFFFFFF, 0.09),
                tray_hover_border: ColorAlpha::new(0xFFFFFF, 0.22),
                tray_indicator: ColorAlpha::new(0x5AA0FF, 0.95),
                power_icon: ColorAlpha::new(0xEB6B6B, 0.94),
                tooltip_bg: ColorAlpha::new(0x0C121D, 1.0),
                tooltip_border: ColorAlpha::new(0xFFFFFF, 0.22),
                tooltip_text: ColorAlpha::new(0xEFF4FC, 1.0),
                toast_bg: ColorAlpha::new(0x0E1420, 0.92),
                toast_border: ColorAlpha::new(0x67A9FF, 0.50),
                toast_text: ColorAlpha::new(0xF1F5FC, 0.98),
                bauhaus_index: false,
                bauhaus_index_color: ColorAlpha::new(0x52525B, 1.0),
            },
            ThemeKind::Light => Self {
                panel_bg: ColorAlpha::new(0xEEF2F7, 0.94),
                panel_border: ColorAlpha::new(0xDCE2EC, 1.0),
                border_width: 1.0,
                card_bg: ColorAlpha::new(0xFFFFFF, 0.98),
                card_border: ColorAlpha::new(0xDCE2EC, 1.0),
                card_radius: 14.0,
                text_primary: ColorAlpha::new(0x181C24, 0.98),
                text_secondary: ColorAlpha::new(0x525E70, 0.95),
                text_muted: ColorAlpha::new(0x7A8699, 0.90),
                icon_muted: ColorAlpha::new(0x525E70, 0.95),
                pill_bg: ColorAlpha::new(0xF1F5F9, 1.0),
                pill_hover_bg: ColorAlpha::new(0xE2E8F0, 1.0),
                pill_border: ColorAlpha::new(0xDCE2EC, 1.0),
                pill_text: ColorAlpha::new(0x334155, 0.95),
                input_bg: ColorAlpha::new(0xE9EEF5, 1.0),
                input_hover_bg: ColorAlpha::new(0xE2E8F0, 1.0),
                input_focus_bg: ColorAlpha::new(0xFFFFFF, 1.0),
                input_border: ColorAlpha::new(0xDCE2EC, 1.0),
                input_focus_border: ColorAlpha::new(0x2B8AEF, 0.85),
                accent: ColorAlpha::new(0x2B8AEF, 1.0),
                progress_track: ColorAlpha::new(0xE2E8F0, 1.0),
                progress_tick: ColorAlpha::new(0x94A3B8, 0.45),
                progress_from: ColorAlpha::new(0x1D9BF0, 1.0),
                progress_to: ColorAlpha::new(0x2DD4BF, 1.0),
                milestone_bg: ColorAlpha::new(0xF8FAFC, 1.0),
                milestone_border: ColorAlpha::new(0xDCE2EC, 1.0),
                milestone_heart: ColorAlpha::new(0xF45446, 0.96),
                milestone_star: ColorAlpha::new(0xD97706, 0.96),
                day_hover_bg: ColorAlpha::new(0xE2E8F0, 0.85),
                day_selected_bg: ColorAlpha::new(0x2B8AEF, 1.0),
                day_selected_border: ColorAlpha::new(0x2B8AEF, 1.0),
                day_today_accent: ColorAlpha::new(0x2B8AEF, 1.0),
                todo_hover_bg: ColorAlpha::new(0xF1F5F9, 1.0),
                checkbox_checked_bg: ColorAlpha::new(0x2B8AEF, 1.0),
                checkbox_border: ColorAlpha::new(0x94A3B8, 0.90),
                divider: ColorAlpha::new(0xCBD5E1, 0.90),
                tray_bg: ColorAlpha::new(0x0F172A, 0.05),
                tray_hover_bg: ColorAlpha::new(0x0F172A, 0.10),
                tray_border: ColorAlpha::new(0xCBD5E1, 0.90),
                tray_hover_border: ColorAlpha::new(0x94A3B8, 1.0),
                tray_indicator: ColorAlpha::new(0x2B8AEF, 1.0),
                power_icon: ColorAlpha::new(0xF45446, 1.0),
                tooltip_bg: ColorAlpha::new(0xFFFFFF, 1.0),
                tooltip_border: ColorAlpha::new(0xCBD5E1, 1.0),
                tooltip_text: ColorAlpha::new(0x181C24, 1.0),
                toast_bg: ColorAlpha::new(0xFFFFFF, 0.96),
                toast_border: ColorAlpha::new(0x2B8AEF, 0.75),
                toast_text: ColorAlpha::new(0x181C24, 1.0),
                bauhaus_index: false,
                bauhaus_index_color: ColorAlpha::new(0x52525B, 1.0),
            },
            ThemeKind::Bauhaus => Self {
                panel_bg: ColorAlpha::new(0xF6F3EC, 1.0),
                panel_border: ColorAlpha::new(0x18181B, 1.0),
                border_width: 1.5,
                card_bg: ColorAlpha::new(0xFFFFFF, 1.0),
                card_border: ColorAlpha::new(0x18181B, 1.0),
                card_radius: 14.0,
                text_primary: ColorAlpha::new(0x18181B, 1.0),
                text_secondary: ColorAlpha::new(0x3F3F46, 1.0),
                text_muted: ColorAlpha::new(0x71717A, 1.0),
                icon_muted: ColorAlpha::new(0x18181B, 1.0),
                pill_bg: ColorAlpha::new(0xF6F3EC, 1.0),
                pill_hover_bg: ColorAlpha::new(0xECE6DA, 1.0),
                pill_border: ColorAlpha::new(0x18181B, 1.0),
                pill_text: ColorAlpha::new(0x18181B, 1.0),
                input_bg: ColorAlpha::new(0xFFFFFF, 1.0),
                input_hover_bg: ColorAlpha::new(0xFBFAF6, 1.0),
                input_focus_bg: ColorAlpha::new(0xFFFFFF, 1.0),
                input_border: ColorAlpha::new(0x18181B, 1.0),
                input_focus_border: ColorAlpha::new(0x1D56C8, 1.0),
                accent: ColorAlpha::new(0x1D56C8, 1.0),
                progress_track: ColorAlpha::new(0xECE6DA, 1.0),
                progress_tick: ColorAlpha::new(0x18181B, 0.28),
                progress_from: ColorAlpha::new(0x1D56C8, 1.0),
                progress_to: ColorAlpha::new(0x1D56C8, 1.0),
                milestone_bg: ColorAlpha::new(0xFAF6EE, 1.0),
                milestone_border: ColorAlpha::new(0x18181B, 1.0),
                milestone_heart: ColorAlpha::new(0xE03E2D, 1.0),
                milestone_star: ColorAlpha::new(0x1D56C8, 1.0),
                day_hover_bg: ColorAlpha::new(0xECE6DA, 1.0),
                day_selected_bg: ColorAlpha::new(0xE03E2D, 1.0),
                day_selected_border: ColorAlpha::new(0x18181B, 1.0),
                day_today_accent: ColorAlpha::new(0xE03E2D, 1.0),
                todo_hover_bg: ColorAlpha::new(0xECE6DA, 0.70),
                checkbox_checked_bg: ColorAlpha::new(0x1D56C8, 1.0),
                checkbox_border: ColorAlpha::new(0x18181B, 1.0),
                divider: ColorAlpha::new(0x18181B, 0.85),
                tray_bg: ColorAlpha::new(0xECE6DA, 1.0),
                tray_hover_bg: ColorAlpha::new(0xE3DDD0, 1.0),
                tray_border: ColorAlpha::new(0x18181B, 1.0),
                tray_hover_border: ColorAlpha::new(0x18181B, 1.0),
                tray_indicator: ColorAlpha::new(0x1D56C8, 1.0),
                power_icon: ColorAlpha::new(0xE03E2D, 1.0),
                tooltip_bg: ColorAlpha::new(0xF6F3EC, 1.0),
                tooltip_border: ColorAlpha::new(0x18181B, 1.0),
                tooltip_text: ColorAlpha::new(0x18181B, 1.0),
                toast_bg: ColorAlpha::new(0xF6F3EC, 1.0),
                toast_border: ColorAlpha::new(0x18181B, 1.0),
                toast_text: ColorAlpha::new(0x18181B, 1.0),
                bauhaus_index: true,
                bauhaus_index_color: ColorAlpha::new(0x52525B, 1.0),
            },
        }
    }
}

struct DibSurface {
    mem_dc: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    px_w: i32,
    px_h: i32,
}

impl DibSurface {
    unsafe fn new(target_hdc: HDC, px_w: i32, px_h: i32) -> windows::core::Result<Self> {
        let mem_dc = CreateCompatibleDC(target_hdc);
        if mem_dc.0.is_null() {
            return Err(windows::core::Error::from_win32());
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: px_w,
                biHeight: -px_h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(h) if !h.0.is_null() => h,
            Ok(_) => {
                let _ = DeleteDC(mem_dc);
                return Err(windows::core::Error::from_win32());
            }
            Err(e) => {
                let _ = DeleteDC(mem_dc);
                return Err(e);
            }
        };
        let old_obj = SelectObject(mem_dc, hbmp);
        Ok(Self {
            mem_dc,
            hbmp,
            old_obj,
            px_w,
            px_h,
        })
    }

    unsafe fn blit_to(&self, target_hdc: HDC) {
        let _ = BitBlt(
            target_hdc,
            0,
            0,
            self.px_w,
            self.px_h,
            self.mem_dc,
            0,
            0,
            SRCCOPY,
        );
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.old_obj);
            let _ = DeleteObject(self.hbmp);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

/// 窗口渲染目标封装（单个共享软件 DCRenderTarget，避免 GPU/DXGI 内存税）
pub struct Renderer {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    fmt: TextFormats,
    dc_rt: Option<ID2D1DCRenderTarget>,
}

impl Renderer {
    pub unsafe fn new() -> windows::core::Result<Self> {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let fmt = TextFormats::new(&dw)?;
        Ok(Self {
            d2d,
            dw,
            fmt,
            dc_rt: None,
        })
    }

    /// 隐藏回后台常驻时释放渲染目标缓冲，维持极低常驻内存
    pub fn release_targets(&mut self) {
        self.dc_rt = None;
    }

    unsafe fn ensure_dc_target(
        d2d: &ID2D1Factory,
        slot: &mut Option<ID2D1DCRenderTarget>,
    ) -> windows::core::Result<ID2D1DCRenderTarget> {
        if let Some(rt) = slot {
            return Ok(rt.clone());
        }

        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = d2d.CreateDCRenderTarget(&props)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        *slot = Some(rt.clone());
        Ok(rt)
    }

    /// 计算单行文本在指定格式下的渲染宽度（用于光标与删除线定位）
    pub unsafe fn measure_text_width(&self, text: &str, format: &IDWriteTextFormat) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let w: Vec<u16> = text.encode_utf16().collect();
        if let Ok(layout) = self.dw.CreateTextLayout(&w, format, 2000.0, 40.0) {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                return metrics.widthIncludingTrailingWhitespace;
            }
        }
        0.0
    }

    /// 在 max_width 内换行测量文本实际宽高（支持硬换行）
    unsafe fn measure_wrapped_text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        max_width: f32,
    ) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let w: Vec<u16> = text.encode_utf16().collect();
        if let Ok(layout) = self.dw.CreateTextLayout(&w, format, max_width.max(1.0), 4000.0) {
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                return (
                    metrics.widthIncludingTrailingWhitespace,
                    metrics.height,
                );
            }
        }
        (0.0, 0.0)
    }

    /// 按矩形宽度换行绘制文本（覆盖 TextFormat 的 NO_WRAP）
    unsafe fn draw_wrapped_text(
        &self,
        rt: &ID2D1DCRenderTarget,
        text: &str,
        rect: RectF,
        format: &IDWriteTextFormat,
        brush: &ID2D1Brush,
    ) {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        if let Ok(layout) = self.dw.CreateTextLayout(
            &utf16,
            format,
            rect.width().max(1.0),
            rect.height().max(1.0),
        ) {
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            rt.DrawTextLayout(
                D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                &layout,
                brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    /// 获取当前搜索框光标的逻辑 X/Y 坐标（用于 IME 候选窗定位）
    pub unsafe fn active_caret_dip(&self, state: &AppState) -> (f32, f32) {
        match state.active_input {
            ActiveInput::Search => {
                let l = compute_topbar_layout();
                let w = self.measure_text_width(&state.search_text, &self.fmt.f14);
                ((l.search_text.left + w).min(l.search_text.right - 2.0), l.search_text.top + 10.0)
            }
            ActiveInput::NewTodo => {
                let l = compute_panel_layout(state);
                let w = self.measure_text_width(&state.new_todo_text, &self.fmt.f12);
                ((l.todo_input.left + 28.0 + w).min(l.todo_input.right - 8.0), l.todo_input.top + 6.0)
            }
            ActiveInput::GroupName => {
                let l = compute_panel_layout(state);
                let name = state.draft.as_ref().map(|d| d.name.as_str()).unwrap_or("");
                let w = self.measure_text_width(name, &self.fmt.f12);
                (
                    (l.draft_name.left + 10.0 + w).min(l.draft_name.right - 4.0),
                    l.draft_name.top + 6.0,
                )
            }
            ActiveInput::PickerSearch => {
                let l = compute_panel_layout(state);
                let q = state
                    .draft
                    .as_ref()
                    .map(|d| d.picker_query.as_str())
                    .unwrap_or("");
                let w = self.measure_text_width(q, &self.fmt.f12);
                if let Some(p) = &l.picker {
                    (
                        (p.search.left + 10.0 + w).min(p.search.right - 4.0),
                        p.search.top + 6.0,
                    )
                } else {
                    (80.0, 30.0)
                }
            }
            ActiveInput::None => (80.0, 30.0),
        }
    }

    unsafe fn solid(
        rt: &ID2D1DCRenderTarget,
        hex: u32,
        alpha: f32,
    ) -> windows::core::Result<ID2D1SolidColorBrush> {
        rt.CreateSolidColorBrush(&rgba(hex, alpha), None)
    }

    unsafe fn linear_grad(
        rt: &ID2D1DCRenderTarget,
        r: RectF,
        c1: D2D1_COLOR_F,
        c2: D2D1_COLOR_F,
        horizontal: bool,
    ) -> windows::core::Result<ID2D1LinearGradientBrush> {
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: c1,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: c2,
            },
        ];
        let col = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let props = if horizontal {
            D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: r.left,
                    y: (r.top + r.bottom) * 0.5,
                },
                endPoint: D2D_POINT_2F {
                    x: r.right,
                    y: (r.top + r.bottom) * 0.5,
                },
            }
        } else {
            D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: (r.left + r.right) * 0.5,
                    y: r.top,
                },
                endPoint: D2D_POINT_2F {
                    x: (r.left + r.right) * 0.5,
                    y: r.bottom,
                },
            }
        };
        rt.CreateLinearGradientBrush(&props, None, &col)
    }

    unsafe fn draw_text(
        rt: &ID2D1DCRenderTarget,
        text: &str,
        rect: RectF,
        fmt: &IDWriteTextFormat,
        brush: &ID2D1Brush,
    ) {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        rt.DrawText(
            &utf16,
            fmt,
            &d2d_rect(rect),
            brush,
            windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }

    unsafe fn draw_text_layout_ellipsis(
        &self,
        rt: &ID2D1DCRenderTarget,
        text: &str,
        rect: RectF,
        fmt: &IDWriteTextFormat,
        brush: &ID2D1Brush,
    ) -> f32 {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        if let Ok(layout) =
            self.dw
                .CreateTextLayout(&utf16, fmt, rect.width().max(1.0), rect.height().max(1.0))
        {
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let mut metrics = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut metrics);
            rt.DrawTextLayout(
                D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                &layout,
                brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            metrics.widthIncludingTrailingWhitespace
        } else {
            Self::draw_text(rt, text, rect, fmt, brush);
            0.0
        }
    }

    /// 渲染顶栏窗口
    pub unsafe fn render_topbar(&mut self, hwnd: HWND, target_hdc: HDC, state: &AppState, dpi: f32) {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let px_w = (rc.right - rc.left).max(1);
        let px_h = (rc.bottom - rc.top).max(1);
        let dpi = dpi.max(96.0);

        let rt = match Self::ensure_dc_target(&self.d2d, &mut self.dc_rt) {
            Ok(rt) => rt,
            Err(e) => {
                crate::log(&format!("[render] topbar ensure_dc_target err: {:?}", e));
                return;
            }
        };
        let dib = match DibSurface::new(target_hdc, px_w, px_h) {
            Ok(d) => d,
            Err(e) => {
                crate::log(&format!("[render] topbar DibSurface err: {:?}", e));
                return;
            }
        };
        let sub_rc = RECT {
            left: 0,
            top: 0,
            right: px_w,
            bottom: px_h,
        };
        if let Err(e) = rt.BindDC(dib.mem_dc, &sub_rc) {
            crate::log(&format!("[render] topbar BindDC err: {:?}", e));
            return;
        }
        rt.SetDpi(dpi, dpi);

        rt.BeginDraw();
        // 半透明深海蓝灰底色，配合 DWM Acrylic 透出桌面壁纸
        rt.Clear(Some(&rgba(0x131A26, 0.72)));

        let l = compute_topbar_layout();

        // 外框高光描边
        if let Ok(border_b) = Self::solid(&rt, 0xFFFFFF, 0.14) {
            rt.DrawRoundedRectangle(
                &rounded(RectF::new(0.5, 0.5, TOPBAR_W - 1.0, TOPBAR_H - 1.0), 14.0),
                &border_b.cast::<ID2D1Brush>().unwrap(),
                1.0,
                None,
            );
        }

        // 搜索框背景与边框
        let search_focused = state.active_input == ActiveInput::Search;
        let search_hover = state.hover_topbar == Some(HitTarget::SearchBox);
        let search_bg_alpha = if search_focused {
            0.08
        } else if search_hover {
            0.07
        } else {
            0.05
        };
        if let Ok(bg) = Self::solid(&rt, 0xFFFFFF, search_bg_alpha) {
            rt.FillRoundedRectangle(
                &rounded(l.search_box, 22.0),
                &bg.cast::<ID2D1Brush>().unwrap(),
            );
        }
        let border_col = if search_focused { 0x5B9DFF } else { 0xFFFFFF };
        let border_alp = if search_focused { 0.45 } else { 0.12 };
        if let Ok(sb_border) = Self::solid(&rt, border_col, border_alp) {
            rt.DrawRoundedRectangle(
                &rounded(l.search_box, 22.0),
                &sb_border.cast::<ID2D1Brush>().unwrap(),
                1.0,
                None,
            );
        }

        // 搜索放大镜图标
        if let Ok(ico_b) = Self::solid(&rt, 0xA8B5C8, 0.85) {
            let brush: ID2D1Brush = ico_b.cast().unwrap();
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: 37.0, y: 34.5 },
                    radiusX: 5.8,
                    radiusY: 5.8,
                },
                &brush,
                1.6,
                None,
            );
            rt.DrawLine(
                D2D_POINT_2F { x: 41.3, y: 38.8 },
                D2D_POINT_2F { x: 45.2, y: 42.7 },
                &brush,
                1.7,
                None,
            );
        }

        // 搜索文字或占位符
        if state.search_text.is_empty() {
            if let Ok(ph_b) = Self::solid(&rt, 0x9CA9BE, 0.78) {
                Self::draw_text(
                    &rt,
                    "搜索网页或应用... (Win+S)",
                    l.search_text,
                    &self.fmt.f14,
                    &ph_b.cast::<ID2D1Brush>().unwrap(),
                );
            }
        } else if let Ok(txt_b) = Self::solid(&rt, 0xF4F7FC, 0.96) {
            Self::draw_text(
                &rt,
                &state.search_text,
                l.search_text,
                &self.fmt.f14,
                &txt_b.cast::<ID2D1Brush>().unwrap(),
            );
        }

        // 光标
        if search_focused && state.caret_visible {
            let tw = self.measure_text_width(&state.search_text, &self.fmt.f14);
            let cx = (l.search_text.left + tw + 1.0).min(l.search_text.right - 2.0);
            if let Ok(cb) = Self::solid(&rt, 0x67A9FF, 0.95) {
                rt.DrawLine(
                    D2D_POINT_2F {
                        x: cx,
                        y: l.search_box.top + 11.0,
                    },
                    D2D_POINT_2F {
                        x: cx,
                        y: l.search_box.bottom - 11.0,
                    },
                    &cb.cast::<ID2D1Brush>().unwrap(),
                    1.6,
                    None,
                );
            }
        }

        // Ctrl+K 快捷键徽标
        if let Ok(kbg) = Self::solid(&rt, 0xFFFFFF, 0.08) {
            rt.FillRoundedRectangle(
                &rounded(l.ctrl_k_badge, 6.0),
                &kbg.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if let Ok(kbd) = Self::solid(&rt, 0xFFFFFF, 0.14) {
            rt.DrawRoundedRectangle(
                &rounded(l.ctrl_k_badge, 6.0),
                &kbd.cast::<ID2D1Brush>().unwrap(),
                1.0,
                None,
            );
        }
        if let Ok(kb_txt) = Self::solid(&rt, 0xAAB6C9, 0.9) {
            Self::draw_text(
                &rt,
                "Ctrl+K",
                l.ctrl_k_badge,
                &self.fmt.f11_center,
                &kb_txt.cast::<ID2D1Brush>().unwrap(),
            );
        }

        // 大时钟与日期
        if let Ok(t_b) = Self::solid(&rt, 0xF5F8FD, 0.98) {
            let time_rect = RectF::new(
                l.clock_rect.left,
                11.0,
                l.clock_rect.width(),
                30.0,
            );
            Self::draw_text(
                &rt,
                &state.time_str,
                time_rect,
                &self.fmt.f26_bold_right,
                &t_b.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if let Ok(d_b) = Self::solid(&rt, 0x9CA9BE, 0.85) {
            let date_rect = RectF::new(
                l.clock_rect.left,
                43.0,
                l.clock_rect.width(),
                16.0,
            );
            Self::draw_text(
                &rt,
                &state.date_str,
                date_rect,
                &self.fmt.f11_right,
                &d_b.cast::<ID2D1Brush>().unwrap(),
            );
        }

        // 番茄钟渐变胶囊
        let p_hover = state.hover_topbar == Some(HitTarget::PomodoroPill);
        let c1 = if p_hover {
            rgba(0xFF7B5A, 0.98)
        } else {
            rgba(0xFF6A4A, 0.95)
        };
        let c2 = if p_hover {
            rgba(0xF04B3E, 0.98)
        } else {
            rgba(0xE03E34, 0.95)
        };
        if let Ok(grad) = Self::linear_grad(&rt, l.pomodoro_pill, c1, c2, true) {
            rt.FillRoundedRectangle(
                &rounded(l.pomodoro_pill, 20.0),
                &grad.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if let Ok(p_border) = Self::solid(&rt, 0xFFFFFF, 0.25) {
            rt.DrawRoundedRectangle(
                &rounded(l.pomodoro_pill, 20.0),
                &p_border.cast::<ID2D1Brush>().unwrap(),
                1.0,
                None,
            );
        }
        // 番茄图标（红果+绿蒂）
        let tom_x = l.pomodoro_pill.left + 21.0;
        let tom_y = (l.pomodoro_pill.top + l.pomodoro_pill.bottom) * 0.5 + 1.0;
        if let Ok(fruit) = Self::solid(&rt, 0xFFE3DC, 0.96) {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: tom_x, y: tom_y },
                    radiusX: 7.0,
                    radiusY: 6.2,
                },
                &fruit.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if let Ok(leaf) = Self::solid(&rt, 0x4CE28A, 0.98) {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: tom_x,
                        y: tom_y - 6.0,
                    },
                    radiusX: 3.2,
                    radiusY: 1.8,
                },
                &leaf.cast::<ID2D1Brush>().unwrap(),
            );
        }
        // 倒计时数字
        if let Ok(wt) = Self::solid(&rt, 0xFFFFFF, 0.98) {
            let txt_r = RectF::new(
                l.pomodoro_pill.left + 32.0,
                l.pomodoro_pill.top,
                74.0,
                l.pomodoro_pill.height(),
            );
            Self::draw_text(
                &rt,
                &state.pomodoro_str(),
                txt_r,
                &self.fmt.f16_bold_center,
                &wt.cast::<ID2D1Brush>().unwrap(),
            );
            // 右侧暂停双杠或播放三角
            let px = l.pomodoro_pill.right - 26.0;
            let py = (l.pomodoro_pill.top + l.pomodoro_pill.bottom) * 0.5;
            let brush: ID2D1Brush = wt.cast().unwrap();
            if state.pomodoro_running {
                rt.FillRoundedRectangle(
                    &rounded(RectF::new(px, py - 5.5, 3.0, 11.0), 1.0),
                    &brush,
                );
                rt.FillRoundedRectangle(
                    &rounded(RectF::new(px + 5.5, py - 5.5, 3.0, 11.0), 1.0),
                    &brush,
                );
            } else {
                rt.DrawLine(
                    D2D_POINT_2F {
                        x: px + 1.0,
                        y: py - 5.5,
                    },
                    D2D_POINT_2F {
                        x: px + 9.0,
                        y: py,
                    },
                    &brush,
                    2.2,
                    None,
                );
                rt.DrawLine(
                    D2D_POINT_2F {
                        x: px + 9.0,
                        y: py,
                    },
                    D2D_POINT_2F {
                        x: px + 1.0,
                        y: py + 5.5,
                    },
                    &brush,
                    2.2,
                    None,
                );
                rt.DrawLine(
                    D2D_POINT_2F {
                        x: px + 1.0,
                        y: py + 5.5,
                    },
                    D2D_POINT_2F {
                        x: px + 1.0,
                        y: py - 5.5,
                    },
                    &brush,
                    2.2,
                    None,
                );
            }
        }

        match rt.EndDraw(None, None) {
            Ok(()) => dib.blit_to(target_hdc),
            Err(e) => {
                if e.code() == D2DERR_RECREATE_TARGET {
                    self.dc_rt = None;
                }
            }
        }
    }

    /// 渲染主面板窗口
    pub unsafe fn render_panel(&mut self, hwnd: HWND, target_hdc: HDC, state: &AppState, dpi: f32) {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let px_w = (rc.right - rc.left).max(1);
        let px_h = (rc.bottom - rc.top).max(1);
        let dpi = dpi.max(96.0);

        let rt = match Self::ensure_dc_target(&self.d2d, &mut self.dc_rt) {
            Ok(rt) => rt,
            Err(e) => {
                crate::log(&format!("[render] panel ensure_dc_target err: {:?}", e));
                return;
            }
        };
        let dib = match DibSurface::new(target_hdc, px_w, px_h) {
            Ok(d) => d,
            Err(e) => {
                crate::log(&format!("[render] panel DibSurface err: {:?}", e));
                return;
            }
        };
        let sub_rc = RECT {
            left: 0,
            top: 0,
            right: px_w,
            bottom: px_h,
        };
        if let Err(e) = rt.BindDC(dib.mem_dc, &sub_rc) {
            crate::log(&format!("[render] panel BindDC err: {:?}", e));
            return;
        }
        rt.SetDpi(dpi, dpi);

        let pal = PanelPalette::for_theme(state.theme);
        let is_en = state.locale == LocaleKind::En;

        rt.BeginDraw();
        rt.Clear(Some(&rgba(pal.panel_bg.hex, pal.panel_bg.alpha)));

        let panel_w = state.panel_width.max(PANEL_W);

        // 外框高光描边
        if let Ok(border_b) = Self::solid(&rt, pal.panel_border.hex, pal.panel_border.alpha) {
            rt.DrawRoundedRectangle(
                &rounded(RectF::new(0.5, 0.5, panel_w - 1.0, PANEL_H - 1.0), 14.0),
                &border_b.cast::<ID2D1Brush>().unwrap(),
                pal.border_width,
                None,
            );
        }

        let l = compute_panel_layout(state);

        // 当主面板 WebView2 已就绪时，内容区（左侧组件启动器、左右停靠大窗口与中间应用区）全部由 WebView2 接管，
        // 仅保留底部状态栏（用户名、托盘最小化列表、设置/锁屏/电源）的 D2D 绘制。
        if !crate::pinned_webview::is_ready() {
        // ===== 1. 左侧：倒计时与纪念日 =====
        self.draw_themed_card(&rt, l.countdown_card, &pal);
        self.draw_clock_icon(
            &rt,
            l.countdown_card.left + 19.0,
            l.countdown_card.top + 20.0,
            pal.icon_muted.hex,
            pal.icon_muted.alpha,
        );
        let mut cd_title_x = l.countdown_card.left + 32.0;
        if pal.bauhaus_index {
            if let Ok(idx_b) = Self::solid(&rt, pal.bauhaus_index_color.hex, pal.bauhaus_index_color.alpha) {
                let idx_w = self.draw_text_layout_ellipsis(
                    &rt,
                    "01 //",
                    RectF::new(cd_title_x, l.countdown_card.top + 10.0, 44.0, 20.0),
                    &self.fmt.f12_mono,
                    &idx_b.cast::<ID2D1Brush>().unwrap(),
                );
                cd_title_x += idx_w + 5.0;
            }
        }
        if let Ok(tb) = Self::solid(&rt, pal.text_primary.hex, pal.text_primary.alpha) {
            let max_w = (l.countdown_manage_btn.left - cd_title_x - 6.0).max(40.0);
            let title = if is_en { "Countdown & Milestones" } else { "倒计时 与 纪念日" };
            self.draw_text_layout_ellipsis(
                &rt,
                title,
                RectF::new(cd_title_x, l.countdown_card.top + 10.0, max_w, 20.0),
                &self.fmt.f12_semi,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }
        self.draw_themed_pill_button(
            &rt,
            l.countdown_manage_btn,
            if is_en { "Manage" } else { "管理" },
            state.hover_panel == Some(HitTarget::CountdownManage),
            &pal,
        );
        self.draw_themed_pill_button(
            &rt,
            l.countdown_add_btn,
            "+",
            state.hover_panel == Some(HitTarget::CountdownAdd),
            &pal,
        );
        if let Ok(sub_b) = Self::solid(&rt, pal.text_secondary.hex, pal.text_secondary.alpha) {
            Self::draw_text(
                &rt,
                if is_en { "Until EOD" } else { "距离下班" },
                RectF::new(l.countdown_card.left + 14.0, l.countdown_card.top + 48.0, 110.0, 22.0),
                &self.fmt.f12,
                &sub_b.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if let Ok(big_b) = Self::solid(&rt, pal.text_primary.hex, pal.text_primary.alpha) {
            Self::draw_text(
                &rt,
                &state.off_work_str,
                RectF::new(l.countdown_card.left + 140.0, l.countdown_card.top + 42.0, 150.0, 30.0),
                &self.fmt.f24_bold_right,
                &big_b.cast::<ID2D1Brush>().unwrap(),
            );
        }
        // 进度条轨道 + 渐变/纯色填充
        if let Ok(track_b) = Self::solid(&rt, pal.progress_track.hex, pal.progress_track.alpha) {
            rt.FillRoundedRectangle(
                &rounded(l.progress_bar, 3.0),
                &track_b.cast::<ID2D1Brush>().unwrap(),
            );
        }
        let fill_w = (l.progress_bar.width() * state.work_progress).max(6.0);
        let fill_rect = RectF::new(l.progress_bar.left, l.progress_bar.top, fill_w, l.progress_bar.height());
        if let Ok(grad) = Self::linear_grad(
            &rt,
            fill_rect,
            rgba(pal.progress_from.hex, pal.progress_from.alpha),
            rgba(pal.progress_to.hex, pal.progress_to.alpha),
            true,
        ) {
            rt.FillRoundedRectangle(&rounded(fill_rect, 3.0), &grad.cast::<ID2D1Brush>().unwrap());
        }
        // 刻度短线
        if let Ok(tick_b) = Self::solid(&rt, pal.progress_tick.hex, pal.progress_tick.alpha) {
            let brush: ID2D1Brush = tick_b.cast().unwrap();
            let count = 28;
            for i in 0..=count {
                let tx = l.progress_bar.left + (l.progress_bar.width() * i as f32 / count as f32);
                let h = if i % 7 == 0 { 5.0 } else { 3.0 };
                rt.DrawLine(
                    D2D_POINT_2F { x: tx, y: l.progress_bar.bottom + 4.0 },
                    D2D_POINT_2F { x: tx, y: l.progress_bar.bottom + 4.0 + h },
                    &brush,
                    1.0,
                    None,
                );
            }
        }
        // 两个纪念日胶囊
        for (i, mr) in l.milestone_rects.iter().enumerate() {
            if let Some(ms) = state.milestones.get(i) {
                if let Ok(mbg) = Self::solid(&rt, pal.milestone_bg.hex, pal.milestone_bg.alpha) {
                    rt.FillRoundedRectangle(&rounded(*mr, 13.0), &mbg.cast::<ID2D1Brush>().unwrap());
                }
                if let Ok(mbd) = Self::solid(&rt, pal.milestone_border.hex, pal.milestone_border.alpha) {
                    rt.DrawRoundedRectangle(
                        &rounded(*mr, 13.0),
                        &mbd.cast::<ID2D1Brush>().unwrap(),
                        pal.border_width,
                        None,
                    );
                }
                let icon_col = if i == 0 { pal.milestone_heart } else { pal.milestone_star };
                if let Ok(ic_b) = Self::solid(&rt, icon_col.hex, icon_col.alpha) {
                    Self::draw_text(
                        &rt,
                        &ms.icon,
                        RectF::new(mr.left + 8.0, mr.top, 16.0, mr.height()),
                        &self.fmt.f11,
                        &ic_b.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                if let Ok(mt_b) = Self::solid(&rt, pal.text_secondary.hex, pal.text_secondary.alpha) {
                    Self::draw_text(
                        &rt,
                        &ms.text,
                        RectF::new(mr.left + 23.0, mr.top, mr.width() - 26.0, mr.height()),
                        &self.fmt.f11,
                        &mt_b.cast::<ID2D1Brush>().unwrap(),
                    );
                }
            }
        }

        // ===== 2. 左侧：日历视图 =====
        self.draw_themed_card(&rt, l.calendar_card, &pal);
        self.draw_cal_icon(
            &rt,
            l.calendar_card.left + 15.0,
            l.calendar_card.top + 14.0,
            pal.icon_muted.hex,
            pal.icon_muted.alpha,
        );
        let mut cal_title_x = l.calendar_card.left + 32.0;
        if pal.bauhaus_index {
            if let Ok(idx_b) = Self::solid(&rt, pal.bauhaus_index_color.hex, pal.bauhaus_index_color.alpha) {
                let idx_w = self.draw_text_layout_ellipsis(
                    &rt,
                    "02 //",
                    RectF::new(cal_title_x, l.calendar_card.top + 10.0, 44.0, 20.0),
                    &self.fmt.f12_mono,
                    &idx_b.cast::<ID2D1Brush>().unwrap(),
                );
                cal_title_x += idx_w + 5.0;
            }
        }
        if let Ok(tb) = Self::solid(&rt, pal.text_primary.hex, pal.text_primary.alpha) {
            let max_w = (l.calendar_expand_btn.left - cal_title_x - 6.0).max(40.0);
            self.draw_text_layout_ellipsis(
                &rt,
                if is_en { "Calendar" } else { "日历视图" },
                RectF::new(cal_title_x, l.calendar_card.top + 10.0, max_w, 20.0),
                &self.fmt.f12_semi,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }
        self.draw_themed_pill_button(
            &rt,
            l.calendar_expand_btn,
            if is_en { "Month View ▾" } else { "展开月历 ▾" },
            state.hover_panel == Some(HitTarget::CalendarExpand),
            &pal,
        );
        for (idx, cell_r) in l.day_cells.iter().enumerate() {
            if let Some(day) = state.week_days.get(idx) {
                let selected = idx == state.selected_day_idx;
                let hovered = state.hover_panel == Some(HitTarget::CalendarDay(idx));
                let highlight_today = state.theme == ThemeKind::Bauhaus && day.is_today;
                if selected || highlight_today {
                    let bg_col = if highlight_today {
                        pal.day_today_accent
                    } else {
                        pal.day_selected_bg
                    };
                    if let Ok(sel_bg) = Self::solid(&rt, bg_col.hex, bg_col.alpha) {
                        rt.FillRoundedRectangle(
                            &rounded(*cell_r, 8.0),
                            &sel_bg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                    let bd_col = if selected { pal.day_selected_border } else { pal.card_border };
                    if let Ok(sel_bd) = Self::solid(&rt, bd_col.hex, bd_col.alpha) {
                        rt.DrawRoundedRectangle(
                            &rounded(*cell_r, 8.0),
                            &sel_bd.cast::<ID2D1Brush>().unwrap(),
                            pal.border_width,
                            None,
                        );
                    }
                } else if hovered {
                    if let Ok(hbg) = Self::solid(&rt, pal.day_hover_bg.hex, pal.day_hover_bg.alpha) {
                        rt.FillRoundedRectangle(
                            &rounded(*cell_r, 8.0),
                            &hbg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }

                let white_on_fill = selected || highlight_today;
                let num_col = if white_on_fill {
                    ColorAlpha::new(0xFFFFFF, 0.98)
                } else if day.is_today {
                    pal.day_today_accent
                } else {
                    pal.text_primary
                };
                if let Ok(nb) = Self::solid(&rt, num_col.hex, num_col.alpha) {
                    Self::draw_text(
                        &rt,
                        &format!("{}", day.day_num),
                        RectF::new(cell_r.left, cell_r.top + 6.0, cell_r.width(), 20.0),
                        &self.fmt.f14_semi_center,
                        &nb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                let wk_col = if white_on_fill {
                    ColorAlpha::new(0xFFFFFF, 0.88)
                } else {
                    pal.text_muted
                };
                if let Ok(wb) = Self::solid(&rt, wk_col.hex, wk_col.alpha) {
                    Self::draw_text(
                        &rt,
                        if is_en { day.week_label_en } else { day.week_label },
                        RectF::new(cell_r.left, cell_r.top + 28.0, cell_r.width(), 16.0),
                        &self.fmt.f10_5,
                        &wb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                if day.is_today || day.has_event {
                    let dot_col = if white_on_fill {
                        ColorAlpha::new(0xFFFFFF, 0.95)
                    } else {
                        pal.day_today_accent
                    };
                    if let Ok(db) = Self::solid(&rt, dot_col.hex, dot_col.alpha) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (cell_r.left + cell_r.right) * 0.5,
                                    y: cell_r.bottom - 8.0,
                                },
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            &db.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }
            }
        }

        // ===== 3. 左侧：待办事项 =====
        self.draw_themed_card(&rt, l.todo_card, &pal);
        self.draw_todo_icon(
            &rt,
            l.todo_card.left + 14.0,
            l.todo_card.top + 14.0,
            pal.icon_muted.hex,
            pal.icon_muted.alpha,
        );
        let (done_cnt, total_cnt) = state.todo_counts();
        let mut todo_title_x = l.todo_card.left + 32.0;
        if pal.bauhaus_index {
            if let Ok(idx_b) = Self::solid(&rt, pal.bauhaus_index_color.hex, pal.bauhaus_index_color.alpha) {
                let idx_w = self.draw_text_layout_ellipsis(
                    &rt,
                    "03 //",
                    RectF::new(todo_title_x, l.todo_card.top + 10.0, 44.0, 20.0),
                    &self.fmt.f12_mono,
                    &idx_b.cast::<ID2D1Brush>().unwrap(),
                );
                todo_title_x += idx_w + 5.0;
            }
        }
        if let Ok(tb) = Self::solid(&rt, pal.text_primary.hex, pal.text_primary.alpha) {
            let max_w = (l.todo_add_main_btn.left - todo_title_x - 6.0).max(40.0);
            let title = if is_en {
                format!("To-Do ({}/{})", done_cnt, total_cnt)
            } else {
                format!("待办事项 ({}/{})", done_cnt, total_cnt)
            };
            self.draw_text_layout_ellipsis(
                &rt,
                &title,
                RectF::new(todo_title_x, l.todo_card.top + 10.0, max_w, 20.0),
                &self.fmt.f12_semi,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }
        self.draw_themed_pill_button(
            &rt,
            l.todo_add_main_btn,
            "+",
            state.hover_panel == Some(HitTarget::TodoAddMain),
            &pal,
        );

        for tg in &l.todo_groups {
            if let Some(group) = state.todo_groups.get(tg.group_idx) {
                if let Ok(gb) = Self::solid(&rt, pal.text_secondary.hex, pal.text_secondary.alpha) {
                    Self::draw_text(
                        &rt,
                        &group.name,
                        RectF::new(l.todo_card.left + 14.0, tg.label_y, 70.0, 20.0),
                        &self.fmt.f12_semi,
                        &gb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                self.draw_themed_pill_button(
                    &rt,
                    tg.add_btn,
                    "+",
                    state.hover_panel == Some(HitTarget::TodoAddGroup(tg.group_idx)),
                    &pal,
                );
            }
        }

        for ti in &l.todo_items {
            if let Some(item) = state
                .todo_groups
                .get(ti.group_idx)
                .and_then(|g| g.items.get(ti.item_idx))
            {
                let hovered = state.hover_panel == Some(HitTarget::TodoItem(ti.group_idx, ti.item_idx));
                if hovered {
                    if let Ok(hbg) = Self::solid(&rt, pal.todo_hover_bg.hex, pal.todo_hover_bg.alpha) {
                        rt.FillRoundedRectangle(
                            &rounded(ti.rect, 6.0),
                            &hbg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }
                // 复选框
                if item.done {
                    if let Ok(cb_bg) = Self::solid(&rt, pal.checkbox_checked_bg.hex, pal.checkbox_checked_bg.alpha) {
                        rt.FillRoundedRectangle(
                            &rounded(ti.checkbox, 3.5),
                            &cb_bg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                    if let Ok(chk) = Self::solid(&rt, 0xFFFFFF, 0.96) {
                        let b: ID2D1Brush = chk.cast().unwrap();
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: ti.checkbox.left + 3.0,
                                y: ti.checkbox.top + 7.2,
                            },
                            D2D_POINT_2F {
                                x: ti.checkbox.left + 5.8,
                                y: ti.checkbox.top + 10.2,
                            },
                            &b,
                            1.6,
                            None,
                        );
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: ti.checkbox.left + 5.8,
                                y: ti.checkbox.top + 10.2,
                            },
                            D2D_POINT_2F {
                                x: ti.checkbox.left + 11.0,
                                y: ti.checkbox.top + 4.0,
                            },
                            &b,
                            1.6,
                            None,
                        );
                    }
                } else if let Ok(cb_bd) = Self::solid(&rt, pal.checkbox_border.hex, pal.checkbox_border.alpha) {
                    rt.DrawRoundedRectangle(
                        &rounded(ti.checkbox, 3.5),
                        &cb_bd.cast::<ID2D1Brush>().unwrap(),
                        1.2,
                        None,
                    );
                }

                // 文本 + 完成态删除线
                let txt_rect = RectF::new(
                    ti.checkbox.right + 8.0,
                    ti.rect.top,
                    ti.rect.right - ti.checkbox.right - 12.0,
                    ti.rect.height(),
                );
                let txt_col = if item.done { pal.text_muted } else { pal.text_primary };
                if let Ok(tb) = Self::solid(&rt, txt_col.hex, txt_col.alpha) {
                    let drawn_w = self.draw_text_layout_ellipsis(
                        &rt,
                        &item.title,
                        txt_rect,
                        &self.fmt.f12,
                        &tb.cast::<ID2D1Brush>().unwrap(),
                    );
                    if item.done && drawn_w > 0.0 {
                        let line_y = (txt_rect.top + txt_rect.bottom) * 0.5;
                        let line_end = (txt_rect.left + drawn_w).min(txt_rect.right);
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: txt_rect.left,
                                y: line_y,
                            },
                            D2D_POINT_2F {
                                x: line_end,
                                y: line_y,
                            },
                            &tb.cast::<ID2D1Brush>().unwrap(),
                            1.0,
                            None,
                        );
                    }
                }
            }
        }

        // 待办底部输入框
        let todo_focused = state.active_input == ActiveInput::NewTodo;
        let todo_hover = state.hover_panel == Some(HitTarget::TodoNewInput);
        let ibg_col = if todo_focused {
            pal.input_focus_bg
        } else if todo_hover {
            pal.input_hover_bg
        } else {
            pal.input_bg
        };
        if let Ok(ibg) = Self::solid(&rt, ibg_col.hex, ibg_col.alpha) {
            rt.FillRoundedRectangle(&rounded(l.todo_input, 7.0), &ibg.cast::<ID2D1Brush>().unwrap());
        }
        let ibd_col = if todo_focused { pal.input_focus_border } else { pal.input_border };
        if let Ok(ibd) = Self::solid(&rt, ibd_col.hex, ibd_col.alpha) {
            rt.DrawRoundedRectangle(
                &rounded(l.todo_input, 7.0),
                &ibd.cast::<ID2D1Brush>().unwrap(),
                pal.border_width,
                None,
            );
        }
        let todo_text_rect = RectF::new(
            l.todo_input.left + 10.0,
            l.todo_input.top,
            l.todo_input.width() - 18.0,
            l.todo_input.height(),
        );
        if state.new_todo_text.is_empty() {
            if let Ok(ph) = Self::solid(&rt, pal.text_muted.hex, pal.text_muted.alpha) {
                Self::draw_text(
                    &rt,
                    if is_en {
                        "+ Add a task... (Press Enter)"
                    } else {
                        "+ 添加新待办... (Enter 键添加)"
                    },
                    todo_text_rect,
                    &self.fmt.f11,
                    &ph.cast::<ID2D1Brush>().unwrap(),
                );
            }
        } else if let Ok(tb) = Self::solid(&rt, pal.text_primary.hex, pal.text_primary.alpha) {
            Self::draw_text(
                &rt,
                &state.new_todo_text,
                todo_text_rect,
                &self.fmt.f12,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if todo_focused && state.caret_visible {
            let tw = self.measure_text_width(&state.new_todo_text, &self.fmt.f12);
            let cx = (todo_text_rect.left + tw + 1.0).min(todo_text_rect.right - 2.0);
            if let Ok(cb) = Self::solid(&rt, pal.accent.hex, pal.accent.alpha) {
                rt.DrawLine(
                    D2D_POINT_2F {
                        x: cx,
                        y: l.todo_input.top + 8.0,
                    },
                    D2D_POINT_2F {
                        x: cx,
                        y: l.todo_input.bottom - 8.0,
                    },
                    &cb.cast::<ID2D1Brush>().unwrap(),
                    1.4,
                    None,
                );
            }
        }

        // ===== 4. 右侧顶部 Tab 与工具按钮 + 右侧应用区 =====
        if !(state.right_tab == RightTab::Pinned && crate::pinned_webview::is_ready()) {
            if let Ok(tc_bg) = Self::solid(&rt, 0xFFFFFF, 0.05) {
                rt.FillRoundedRectangle(
                    &rounded(l.tab_container, 8.0),
                    &tc_bg.cast::<ID2D1Brush>().unwrap(),
                );
            }
            if let Ok(tc_bd) = Self::solid(&rt, 0xFFFFFF, 0.09) {
                rt.DrawRoundedRectangle(
                    &rounded(l.tab_container, 8.0),
                    &tc_bd.cast::<ID2D1Brush>().unwrap(),
                    1.0,
                    None,
                );
            }
            self.draw_tab_btn(
                &rt,
                l.tab_pinned,
                "固定分区",
                state.right_tab == RightTab::Pinned,
                state.hover_panel == Some(HitTarget::TabPinned),
            );
            self.draw_tab_btn(
                &rt,
                l.tab_all,
                "全部应用",
                state.right_tab == RightTab::AllApps,
                state.hover_panel == Some(HitTarget::TabAllApps),
            );
            if state.right_tab == RightTab::Pinned {
                self.draw_pinned(&rt, state, &l);
            } else {
                self.draw_all_apps(&rt, state, &l);
            }
        }
        }

        // ===== 6. 底栏 =====
        if let Ok(div) = Self::solid(&rt, pal.divider.hex, pal.divider.alpha) {
            rt.DrawLine(
                D2D_POINT_2F {
                    x: 0.0,
                    y: l.footer_top,
                },
                D2D_POINT_2F {
                    x: panel_w,
                    y: l.footer_top,
                },
                &div.cast::<ID2D1Brush>().unwrap(),
                pal.border_width,
                None,
            );
        }

        // 左侧头像 + 用户名
        let av_cx = l.user_btn.left + 16.0;
        let av_cy = (l.user_btn.top + l.user_btn.bottom) * 0.5;
        if state.hover_panel == Some(HitTarget::FooterUser) {
            if let Ok(hbg) = Self::solid(&rt, pal.pill_hover_bg.hex, pal.pill_hover_bg.alpha) {
                rt.FillRoundedRectangle(&rounded(l.user_btn, 8.0), &hbg.cast::<ID2D1Brush>().unwrap());
            }
        }
        if let Ok(av_bg) = Self::linear_grad(
            &rt,
            RectF::new(av_cx - 13.0, av_cy - 13.0, 26.0, 26.0),
            rgba(pal.accent.hex, 0.95),
            rgba(pal.progress_from.hex, 0.95),
            false,
        ) {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: av_cx, y: av_cy },
                    radiusX: 13.0,
                    radiusY: 13.0,
                },
                &av_bg.cast::<ID2D1Brush>().unwrap(),
            );
        }
        let initial = state
            .username
            .chars()
            .next()
            .unwrap_or('U')
            .to_uppercase()
            .to_string();
        if let Ok(wt) = Self::solid(&rt, 0xFFFFFF, 0.98) {
            Self::draw_text(
                &rt,
                &initial,
                RectF::new(av_cx - 13.0, av_cy - 13.0, 26.0, 26.0),
                &self.fmt.f12_semi_center,
                &wt.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if let Ok(ub) = Self::solid(&rt, pal.text_primary.hex, pal.text_primary.alpha) {
            Self::draw_text(
                &rt,
                &state.username,
                RectF::new(av_cx + 19.0, l.user_btn.top, 64.0, l.user_btn.height()),
                &self.fmt.f12_semi,
                &ub.cast::<ID2D1Brush>().unwrap(),
            );
        }

        // 用户名右侧：「组件」快速启动收纳胶囊触发钮（icon + 文字）
        let fw = l.footer_widgets;
        let fw_active = state.widget_launcher_open;
        let fw_hovered = state.hover_panel == Some(HitTarget::FooterWidgets);
        if fw_active || fw_hovered {
            let (bg_c, bg_a) = if fw_active {
                (pal.accent.hex, 0.20)
            } else {
                (pal.pill_hover_bg.hex, pal.pill_hover_bg.alpha)
            };
            if let Ok(bg) = Self::solid(&rt, bg_c, bg_a) {
                rt.FillRoundedRectangle(&rounded(fw, 9.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
            if fw_active {
                if let Ok(bd) = Self::solid(&rt, pal.accent.hex, 0.65) {
                    rt.DrawRoundedRectangle(&rounded(fw, 9.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
                }
            }
        }
        // 四宫格小图标
        let ic_c = if fw_active { pal.accent.hex } else { pal.text_secondary.hex };
        let ic_a = if fw_active { 0.98 } else { pal.text_secondary.alpha };
        if let Ok(ic_b) = Self::solid(&rt, ic_c, ic_a) {
            let brush: ID2D1Brush = ic_b.cast().unwrap();
            let ix = fw.left + 10.0;
            let iy = (fw.top + fw.bottom) * 0.5 - 6.0;
            for (dx, dy) in [(0.0, 0.0), (7.0, 0.0), (0.0, 7.0), (7.0, 7.0)] {
                rt.FillRoundedRectangle(
                    &rounded(RectF::new(ix + dx, iy + dy, 5.0, 5.0), 1.4),
                    &brush,
                );
            }
        }
        let fw_text = if is_en { "Widgets" } else { "组件" };
        let fw_tc = if fw_active { pal.accent.hex } else { pal.text_primary.hex };
        let fw_ta = if fw_active { 0.98 } else { pal.text_primary.alpha };
        if let Ok(tb) = Self::solid(&rt, fw_tc, fw_ta) {
            Self::draw_text(
                &rt,
                fw_text,
                RectF::new(fw.left + 26.0, fw.top, fw.width() - 30.0, fw.height()),
                &self.fmt.f12_semi,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }

        // 竖线分隔
        if let Ok(sep) = Self::solid(&rt, pal.divider.hex, pal.divider.alpha) {
            rt.DrawLine(
                D2D_POINT_2F {
                    x: 206.0,
                    y: l.footer_top + 14.0,
                },
                D2D_POINT_2F {
                    x: 206.0,
                    y: PANEL_H - 14.0,
                },
                &sep.cast::<ID2D1Brush>().unwrap(),
                pal.border_width,
                None,
            );
        }

        // 最小化列表横排（使用各自原生图标）
        let bmp_props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        // 溢出翻页箭头（左）
        if let Some(prev_r) = l.tray_prev_btn {
            let can_prev = l.tray_hidden_left > 0;
            let hovered = can_prev && state.hover_panel == Some(HitTarget::TrayScrollPrev);
            let bg_c = if hovered { pal.tray_hover_bg } else { pal.tray_bg };
            let bd_c = if hovered { pal.tray_hover_border } else { pal.tray_border };
            if let Ok(bg) = Self::solid(&rt, bg_c.hex, if can_prev { bg_c.alpha } else { bg_c.alpha * 0.45 }) {
                rt.FillRoundedRectangle(&rounded(prev_r, 7.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
            if let Ok(bd) = Self::solid(&rt, bd_c.hex, if can_prev { bd_c.alpha } else { bd_c.alpha * 0.45 }) {
                rt.DrawRoundedRectangle(&rounded(prev_r, 7.0), &bd.cast::<ID2D1Brush>().unwrap(), pal.border_width, None);
            }
            let glyph_alpha = if can_prev { pal.text_primary.alpha } else { 0.30 };
            if let Ok(fg) = Self::solid(&rt, pal.text_primary.hex, glyph_alpha) {
                Self::draw_text(&rt, "‹", prev_r, &self.fmt.f11_center, &fg.cast::<ID2D1Brush>().unwrap());
            }
            if l.tray_flash_left {
                let dot_a = if state.flash_phase { 1.0 } else { 0.45 };
                if let Ok(dot) = Self::solid(&rt, 0xFF5A2B, dot_a) {
                    rt.FillRoundedRectangle(
                        &rounded(RectF::new(prev_r.right - 6.0, prev_r.top + 2.0, 5.0, 5.0), 2.5),
                        &dot.cast::<ID2D1Brush>().unwrap(),
                    );
                }
            }
        }

        for &(idx, tr) in &l.tray_items {
            if let Some(app) = state.running_apps.get(idx) {
                let hovered = state.hover_panel == Some(HitTarget::TrayItem(idx));
                if app.is_flashing {
                    // 消息通知闪烁：亮橙红与暗橙红交替脉动
                    let flash_bg = if state.flash_phase { 0.42 } else { 0.14 };
                    let flash_bd = if state.flash_phase { 0.92 } else { 0.40 };
                    if let Ok(bg) = Self::solid(&rt, 0xFF6A2B, flash_bg) {
                        rt.FillRoundedRectangle(&rounded(tr, 8.0), &bg.cast::<ID2D1Brush>().unwrap());
                    }
                    if let Ok(bd) = Self::solid(&rt, 0xFF8C52, flash_bd) {
                        rt.DrawRoundedRectangle(&rounded(tr, 8.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.2, None);
                    }
                } else {
                    let tbg = if hovered { pal.tray_hover_bg } else { pal.tray_bg };
                    let tbd = if hovered { pal.tray_hover_border } else { pal.tray_border };
                    if let Ok(bg) = Self::solid(&rt, tbg.hex, tbg.alpha) {
                        rt.FillRoundedRectangle(&rounded(tr, 8.0), &bg.cast::<ID2D1Brush>().unwrap());
                    }
                    if let Ok(bd) = Self::solid(&rt, tbd.hex, tbd.alpha) {
                        rt.DrawRoundedRectangle(
                            &rounded(tr, 8.0),
                            &bd.cast::<ID2D1Brush>().unwrap(),
                            pal.border_width,
                            None,
                        );
                    }
                }

                let mut drew_icon = false;
                if let Some(icon) = &app.icon {
                    if let Ok(bmp) = rt.CreateBitmap(
                        D2D_SIZE_U {
                            width: icon.width,
                            height: icon.height,
                        },
                        Some(icon.premul_bgra.as_ptr() as *const _),
                        icon.width * 4,
                        &bmp_props,
                    ) {
                        let dst = d2d_rect(RectF::new(tr.left + 5.0, tr.top + 5.0, 22.0, 22.0));
                        let _ = rt.DrawBitmap(
                            &bmp,
                            Some(&dst),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                        drew_icon = true;
                    }
                }
                if !drew_icon {
                    let ch = app
                        .name
                        .chars()
                        .next()
                        .unwrap_or('A')
                        .to_uppercase()
                        .to_string();
                    if let Ok(wt) = Self::solid(&rt, pal.text_primary.hex, pal.text_primary.alpha) {
                        Self::draw_text(
                            &rt,
                            &ch,
                            tr,
                            &self.fmt.f11_center,
                            &wt.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }

                // 有打开并最小化窗口的底部显示指示条
                if app.is_minimized {
                    if let Ok(bar) = Self::solid(&rt, pal.tray_indicator.hex, pal.tray_indicator.alpha) {
                        let ind = RectF::new(tr.left + 11.0, tr.bottom - 2.5, 10.0, 2.0);
                        rt.FillRoundedRectangle(
                            &rounded(ind, 1.0),
                            &bar.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }

                // 消息闪烁项右上角绘制醒目红点通知角标
                if app.is_flashing {
                    let dot_cx = tr.right - 4.0;
                    let dot_cy = tr.top + 4.0;
                    if let Ok(red) = Self::solid(&rt, pal.power_icon.hex, 0.98) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: dot_cx, y: dot_cy },
                                radiusX: 4.0,
                                radiusY: 4.0,
                            },
                            &red.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }
            }
        }

        // 溢出翻页箭头（右）
        if let Some(next_r) = l.tray_next_btn {
            let can_next = l.tray_hidden_right > 0;
            let hovered = can_next && state.hover_panel == Some(HitTarget::TrayScrollNext);
            let bg_c = if hovered { pal.tray_hover_bg } else { pal.tray_bg };
            let bd_c = if hovered { pal.tray_hover_border } else { pal.tray_border };
            if let Ok(bg) = Self::solid(&rt, bg_c.hex, if can_next { bg_c.alpha } else { bg_c.alpha * 0.45 }) {
                rt.FillRoundedRectangle(&rounded(next_r, 7.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
            if let Ok(bd) = Self::solid(&rt, bd_c.hex, if can_next { bd_c.alpha } else { bd_c.alpha * 0.45 }) {
                rt.DrawRoundedRectangle(&rounded(next_r, 7.0), &bd.cast::<ID2D1Brush>().unwrap(), pal.border_width, None);
            }
            let glyph_alpha = if can_next { pal.text_primary.alpha } else { 0.30 };
            if let Ok(fg) = Self::solid(&rt, pal.text_primary.hex, glyph_alpha) {
                Self::draw_text(&rt, "›", next_r, &self.fmt.f11_center, &fg.cast::<ID2D1Brush>().unwrap());
            }
            if l.tray_flash_right {
                let dot_a = if state.flash_phase { 1.0 } else { 0.45 };
                if let Ok(dot) = Self::solid(&rt, 0xFF5A2B, dot_a) {
                    rt.FillRoundedRectangle(
                        &rounded(RectF::new(next_r.right - 6.0, next_r.top + 2.0, 5.0, 5.0), 2.5),
                        &dot.cast::<ID2D1Brush>().unwrap(),
                    );
                }
            }
        }

        // 右下角 设置 / 锁屏 / 电源
        self.draw_themed_icon_square_btn(
            &rt,
            l.footer_settings,
            state.hover_panel == Some(HitTarget::FooterSettings),
            &pal,
        );
        self.draw_gear_icon(
            &rt,
            (l.footer_settings.left + l.footer_settings.right) * 0.5,
            (l.footer_settings.top + l.footer_settings.bottom) * 0.5,
            pal.icon_muted.hex,
            pal.icon_muted.alpha,
        );

        self.draw_themed_icon_square_btn(
            &rt,
            l.footer_lock,
            state.hover_panel == Some(HitTarget::FooterLock),
            &pal,
        );
        self.draw_lock_icon(
            &rt,
            (l.footer_lock.left + l.footer_lock.right) * 0.5,
            (l.footer_lock.top + l.footer_lock.bottom) * 0.5,
            pal.icon_muted.hex,
            pal.icon_muted.alpha,
        );

        self.draw_themed_icon_square_btn(
            &rt,
            l.footer_power,
            state.hover_panel == Some(HitTarget::FooterPower),
            &pal,
        );
        self.draw_power_icon(
            &rt,
            (l.footer_power.left + l.footer_power.right) * 0.5,
            (l.footer_power.top + l.footer_power.bottom) * 0.5,
            pal.power_icon.hex,
            pal.power_icon.alpha,
        );

        // ===== 7 & 8. 轻提示 Toast 与底栏应用 Tooltip 已移交独立无焦点顶层窗口 overlay_tip 渲染，避免被 WebView2 子窗口遮挡 =====

        if let Some(drag) = &state.drag {
            if let Some(app) = state.installed_apps.get(drag.app_index) {
                let icon = RectF::new(drag.x - 23.0, drag.y - 28.0, 46.0, 46.0);
                if let Ok(shadow) = Self::solid(&rt, 0x67A9FF, 0.35) {
                    rt.FillRoundedRectangle(
                        &rounded(RectF::new(icon.left - 4.0, icon.top - 4.0, 54.0, 54.0), 14.0),
                        &shadow.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                let entry = AppEntry {
                    name: app.name.clone(),
                    glyph: IconGlyph::Cursor,
                    bg_top: 0x2C3544,
                    bg_bottom: 0x1A212C,
                    target: app.lnk_path.clone(),
                };
                self.draw_app_entry(&rt, &entry, icon, icon, true, false);
            }
        }

        match rt.EndDraw(None, None) {
            Ok(()) => dib.blit_to(target_hdc),
            Err(e) => {
                if e.code() == D2DERR_RECREATE_TARGET {
                    self.dc_rt = None;
                }
            }
        }
    }

    unsafe fn draw_icon_bitmap(&self, rt: &ID2D1DCRenderTarget, icon: &IconRgba, dest: RectF) {
        let bmp_props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        if let Ok(bmp) = rt.CreateBitmap(
            D2D_SIZE_U {
                width: icon.width,
                height: icon.height,
            },
            Some(icon.premul_bgra.as_ptr() as *const _),
            icon.width * 4,
            &bmp_props,
        ) {
            let dst = d2d_rect(dest);
            let _ = rt.DrawBitmap(
                &bmp,
                Some(&dst),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    unsafe fn draw_pinned(&self, rt: &ID2D1DCRenderTarget, state: &AppState, l: &PanelLayout) {
        if state.draft.is_some() {
            self.draw_pill_button(
                rt,
                l.save_group_btn,
                "保存更改",
                state.hover_panel == Some(HitTarget::SaveGroup),
            );
            self.draw_pill_button(
                rt,
                l.cancel_group_btn,
                "取消",
                state.hover_panel == Some(HitTarget::CancelGroup),
            );
        } else {
            self.draw_pill_button(
                rt,
                l.new_group_btn,
                "+ 新建分组",
                state.hover_panel == Some(HitTarget::NewGroupBtn),
            );
            self.draw_icon_square_btn(
                rt,
                l.group_settings_btn,
                state.hover_panel == Some(HitTarget::GroupSettingsBtn),
            );
            self.draw_sliders_icon(
                rt,
                (l.group_settings_btn.left + l.group_settings_btn.right) * 0.5,
                (l.group_settings_btn.top + l.group_settings_btn.bottom) * 0.5,
            );
        }

        let clip = d2d_rect(l.pin_viewport);
        let _ = rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        if !state.pins_ready && state.app_groups.is_empty() && state.loose_pins.is_empty() {
            if let Ok(tb) = Self::solid(rt, 0x9CA9BE, 0.88) {
                Self::draw_text(
                    rt,
                    "正在读取开始菜单的固定项…",
                    l.pin_viewport,
                    &self.fmt.f14_semi_center,
                    &tb.cast::<ID2D1Brush>().unwrap(),
                );
            }
        } else if state.pins_ready
            && state.app_groups.is_empty()
            && state.loose_pins.is_empty()
            && state.draft.is_none()
        {
            if let Ok(tb) = Self::solid(rt, 0x9CA9BE, 0.88) {
                Self::draw_text(
                    rt,
                    "开始菜单里还没有固定的应用",
                    l.pin_viewport,
                    &self.fmt.f14_semi_center,
                    &tb.cast::<ID2D1Brush>().unwrap(),
                );
            }
        }

        let drop_group = match state.drag.as_ref().map(|d| d.spot) {
            Some(crate::model::DragSpot::Group(idx)) => Some(idx),
            _ => None,
        };
        for ag in &l.pinned_groups {
            if let Some(group) = state.app_groups.get(ag.group_idx) {
                self.draw_glass_card(rt, ag.card, 12.0);
                if drop_group == Some(ag.group_idx) {
                    if let Ok(bd) = Self::solid(rt, 0x67A9FF, 0.9) {
                        rt.DrawRoundedRectangle(
                            &rounded(ag.card, 12.0),
                            &bd.cast::<ID2D1Brush>().unwrap(),
                            1.6,
                            None,
                        );
                    }
                }
                self.draw_group_icon(rt, group.icon_kind, ag.card.left + 18.0, ag.card.top + 20.0);
                if let Ok(tb) = Self::solid(rt, 0xE8EEF8, 0.96) {
                    Self::draw_text(
                        rt,
                        &format!("{} ({})", group.title, group.items.len()),
                        RectF::new(ag.card.left + 32.0, ag.card.top + 10.0, ag.card.width() - 44.0, 20.0),
                        &self.fmt.f13_semi,
                        &tb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                if group.items.is_empty() {
                    if let Ok(tb) = Self::solid(rt, 0x8F9DB4, 0.8) {
                        Self::draw_text(
                            rt,
                            "把应用拖到这里",
                            RectF::new(ag.card.left + 12.0, ag.card.top + 48.0, ag.card.width() - 24.0, 28.0),
                            &self.fmt.f11_center,
                            &tb.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }
                for (ii, hit_r, icon_r) in &ag.items {
                    if let Some(entry) = group.items.get(*ii) {
                        let hovered = state.hover_panel == Some(HitTarget::AppItem(ag.group_idx, *ii));
                        let dim = !state.matches_search(&entry.name);
                        self.draw_app_entry(rt, entry, *hit_r, *icon_r, hovered, dim);
                    }
                }
            }
        }

        for tile in &l.loose_tiles {
            if let Some(entry) = state.loose_pins.get(tile.index) {
                let hovered = state.hover_panel == Some(HitTarget::LoosePin(tile.index));
                self.draw_glass_card(rt, tile.card, 12.0);
                let dim = !state.matches_search(&entry.name);
                self.draw_app_entry(rt, entry, tile.card, tile.icon, hovered, dim);
            }
        }

        if let Some(draft) = &state.draft {
            if l.draft_card.width() > 1.0 {
                let hot = state.drag.as_ref().map(|d| d.spot) == Some(crate::model::DragSpot::Draft);
                self.draw_glass_card(rt, l.draft_card, 12.0);
                if let Ok(bd) = Self::solid(rt, 0x67A9FF, if hot { 0.95 } else { 0.55 }) {
                    rt.DrawRoundedRectangle(
                        &rounded(l.draft_card, 12.0),
                        &bd.cast::<ID2D1Brush>().unwrap(),
                        1.4,
                        None,
                    );
                }
                if let Ok(tb) = Self::solid(rt, 0xE8EEF8, 0.96) {
                    Self::draw_text(
                        rt,
                        "新建分组",
                        RectF::new(l.draft_card.left + 12.0, l.draft_card.top + 8.0, l.draft_card.width() - 24.0, 24.0),
                        &self.fmt.f13_semi,
                        &tb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                let focused = state.active_input == ActiveInput::GroupName;
                if let Ok(bg) = Self::solid(rt, 0xFFFFFF, if focused { 0.10 } else { 0.05 }) {
                    rt.FillRoundedRectangle(&rounded(l.draft_name, 8.0), &bg.cast::<ID2D1Brush>().unwrap());
                }
                if let Ok(bd) = Self::solid(rt, if focused { 0x67A9FF } else { 0xFFFFFF }, if focused { 0.7 } else { 0.16 }) {
                    rt.DrawRoundedRectangle(&rounded(l.draft_name, 8.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
                }
                let name_r = RectF::new(l.draft_name.left + 10.0, l.draft_name.top, l.draft_name.width() - 16.0, l.draft_name.height());
                if draft.name.is_empty() {
                    if let Ok(ph) = Self::solid(rt, 0x8F9DB4, 0.8) {
                        Self::draw_text(rt, "分组名称", name_r, &self.fmt.f12, &ph.cast::<ID2D1Brush>().unwrap());
                    }
                } else if let Ok(tb) = Self::solid(rt, 0xF4F7FC, 0.96) {
                    Self::draw_text(rt, &draft.name, name_r, &self.fmt.f12, &tb.cast::<ID2D1Brush>().unwrap());
                }
                if focused && state.caret_visible {
                    let tw = self.measure_text_width(&draft.name, &self.fmt.f12);
                    let cx = (name_r.left + tw + 1.0).min(l.draft_name.right - 4.0);
                    if let Ok(cb) = Self::solid(rt, 0x67A9FF, 0.95) {
                        rt.DrawLine(
                            D2D_POINT_2F { x: cx, y: l.draft_name.top + 8.0 },
                            D2D_POINT_2F { x: cx, y: l.draft_name.bottom - 8.0 },
                            &cb.cast::<ID2D1Brush>().unwrap(),
                            1.4,
                            None,
                        );
                    }
                }
                if let Ok(bg) = Self::solid(rt, 0x2F7CF6, if hot { 0.18 } else { 0.08 }) {
                    rt.FillRoundedRectangle(&rounded(l.draft_add, 10.0), &bg.cast::<ID2D1Brush>().unwrap());
                }
                if let Ok(bd) = Self::solid(rt, 0x67A9FF, 0.65) {
                    rt.DrawRoundedRectangle(&rounded(l.draft_add, 10.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.2, None);
                }
                let add_label = if draft.checked.is_empty() {
                    "添加首批应用".to_string()
                } else {
                    format!("已选 {} 个，点击修改", draft.checked.len())
                };
                if let Ok(tb) = Self::solid(rt, 0xD6E6FF, 0.95) {
                    Self::draw_text(
                        rt,
                        &add_label,
                        l.draft_add,
                        &self.fmt.f12_semi_center,
                        &tb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
            }
        }

        if state.drag.as_ref().map(|d| d.spot) == Some(crate::model::DragSpot::Loose) {
            if let Ok(bd) = Self::solid(rt, 0x67A9FF, 0.45) {
                rt.DrawRoundedRectangle(
                    &rounded(l.pin_viewport, 12.0),
                    &bd.cast::<ID2D1Brush>().unwrap(),
                    1.2,
                    None,
                );
            }
        }

        let _ = rt.PopAxisAlignedClip();
        if let Some(picker) = &l.picker {
            self.draw_picker(rt, state, picker);
        }
    }

    unsafe fn draw_picker(&self, rt: &ID2D1DCRenderTarget, state: &AppState, picker: &crate::layout::PickerLayout) {
        if let Ok(bg) = Self::solid(rt, 0x161E2C, 0.98) {
            rt.FillRoundedRectangle(&rounded(picker.card, 14.0), &bg.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(bd) = Self::solid(rt, 0xFFFFFF, 0.14) {
            rt.DrawRoundedRectangle(&rounded(picker.card, 14.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
        }
        let title = state
            .draft
            .as_ref()
            .map(|d| {
                let name = if d.name.trim().is_empty() { "新分组" } else { d.name.trim() };
                format!("添加应用到【{name}】")
            })
            .unwrap_or_else(|| "添加应用".to_string());
        if let Ok(tb) = Self::solid(rt, 0xF4F7FC, 0.96) {
            Self::draw_text(
                rt,
                &title,
                RectF::new(picker.card.left + 16.0, picker.card.top + 10.0, picker.card.width() - 32.0, 28.0),
                &self.fmt.f13_semi,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }
        let focused = state.active_input == ActiveInput::PickerSearch;
        if let Ok(bg) = Self::solid(rt, 0xFFFFFF, if focused { 0.10 } else { 0.05 }) {
            rt.FillRoundedRectangle(&rounded(picker.search, 8.0), &bg.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(bd) = Self::solid(rt, if focused { 0x67A9FF } else { 0xFFFFFF }, if focused { 0.65 } else { 0.14 }) {
            rt.DrawRoundedRectangle(&rounded(picker.search, 8.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
        }
        let query = state.draft.as_ref().map(|d| d.picker_query.as_str()).unwrap_or("");
        let search_r = RectF::new(picker.search.left + 10.0, picker.search.top, picker.search.width() - 16.0, picker.search.height());
        if query.is_empty() {
            if let Ok(ph) = Self::solid(rt, 0x8F9DB4, 0.8) {
                Self::draw_text(rt, "搜索系统应用", search_r, &self.fmt.f12, &ph.cast::<ID2D1Brush>().unwrap());
            }
        } else if let Ok(tb) = Self::solid(rt, 0xF4F7FC, 0.96) {
            Self::draw_text(rt, query, search_r, &self.fmt.f12, &tb.cast::<ID2D1Brush>().unwrap());
        }

        let _ = rt.PushAxisAlignedClip(&d2d_rect(picker.list), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        if !state.apps_ready {
            if let Ok(tb) = Self::solid(rt, 0x9CA9BE, 0.85) {
                Self::draw_text(rt, "正在读取应用列表…", picker.list, &self.fmt.f12, &tb.cast::<ID2D1Brush>().unwrap());
            }
        }
        let checked = state.draft.as_ref().map(|d| d.checked.clone()).unwrap_or_default();
        for (idx, row) in &picker.rows {
            let Some(app) = state.installed_apps.get(*idx) else { continue };
            let on = checked.iter().any(|k| k == &crate::pins::lnk_key(&app.lnk_path));
            let hover = state.hover_panel == Some(HitTarget::PickerRow(*idx));
            if hover {
                if let Ok(bg) = Self::solid(rt, 0xFFFFFF, 0.06) {
                    rt.FillRoundedRectangle(&rounded(*row, 6.0), &bg.cast::<ID2D1Brush>().unwrap());
                }
            }
            let box_r = RectF::new(row.left + 8.0, row.top + 8.0, 16.0, 16.0);
            if let Ok(bd) = Self::solid(rt, if on { 0x3D8BFF } else { 0xFFFFFF }, if on { 0.95 } else { 0.35 }) {
                if on {
                    rt.FillRoundedRectangle(&rounded(box_r, 4.0), &bd.cast::<ID2D1Brush>().unwrap());
                } else {
                    rt.DrawRoundedRectangle(&rounded(box_r, 4.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.2, None);
                }
            }
            if on {
                if let Ok(mk) = Self::solid(rt, 0xFFFFFF, 0.98) {
                    let b: ID2D1Brush = mk.cast().unwrap();
                    rt.DrawLine(
                        D2D_POINT_2F { x: box_r.left + 3.0, y: box_r.top + 8.0 },
                        D2D_POINT_2F { x: box_r.left + 6.5, y: box_r.bottom - 3.0 },
                        &b,
                        1.6,
                        None,
                    );
                    rt.DrawLine(
                        D2D_POINT_2F { x: box_r.left + 6.5, y: box_r.bottom - 3.0 },
                        D2D_POINT_2F { x: box_r.right - 3.0, y: box_r.top + 4.0 },
                        &b,
                        1.6,
                        None,
                    );
                }
            }
            if let Ok(tb) = Self::solid(rt, 0xE8EEF8, 0.95) {
                Self::draw_text(
                    rt,
                    &app.name,
                    RectF::new(box_r.right + 10.0, row.top, row.width() - 42.0, row.height()),
                    &self.fmt.f12,
                    &tb.cast::<ID2D1Brush>().unwrap(),
                );
            }
        }
        let _ = rt.PopAxisAlignedClip();

        let count = state.draft.as_ref().map(|d| d.checked.len()).unwrap_or(0);
        self.draw_pill_button(rt, picker.cancel, "取消", state.hover_panel == Some(HitTarget::PickerCancel));
        self.draw_pill_button(
            rt,
            picker.confirm,
            &format!("确认添加 ({count})"),
            state.hover_panel == Some(HitTarget::PickerConfirm),
        );
    }

    unsafe fn draw_all_apps(&self, rt: &ID2D1DCRenderTarget, state: &AppState, l: &PanelLayout) {
        let filters = [
            (AllAppFilter::All, "全部", l.all_filters[0]),
            (AllAppFilter::Recent, "最近安装", l.all_filters[1]),
            (AllAppFilter::System, "系统工具", l.all_filters[2]),
        ];
        for (filter, label, rect) in filters {
            self.draw_tab_btn(
                rt,
                rect,
                label,
                state.all_filter == filter,
                state.hover_panel == Some(HitTarget::FilterChip(filter)),
            );
        }
        let sort_label = if state.all_sort_az {
            "排序: A-Z"
        } else {
            "排序: Z-A"
        };
        self.draw_pill_button(
            rt,
            l.all_sort_btn,
            sort_label,
            state.hover_panel == Some(HitTarget::AllAppSort),
        );

        let clip = d2d_rect(l.all_viewport);
        let _ = rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        if !state.apps_ready {
            if let Ok(tb) = Self::solid(rt, 0x9CA9BE, 0.85) {
                Self::draw_text(
                    rt,
                    "正在读取开始菜单…",
                    l.all_viewport,
                    &self.fmt.f14_semi_center,
                    &tb.cast::<ID2D1Brush>().unwrap(),
                );
            }
        } else if l.all_rows.is_empty() {
            let msg = if state.search_text.trim().is_empty() {
                match state.all_filter {
                    AllAppFilter::All => "开始菜单里没有可显示的应用",
                    AllAppFilter::Recent => "近 30 天没有新安装的应用",
                    AllAppFilter::System => "没有匹配的系统工具",
                }
            } else {
                "没有匹配的应用，按 Enter 用浏览器搜索"
            };
            if let Ok(tb) = Self::solid(rt, 0x9CA9BE, 0.85) {
                Self::draw_text(
                    rt,
                    msg,
                    l.all_viewport,
                    &self.fmt.f14_semi_center,
                    &tb.cast::<ID2D1Brush>().unwrap(),
                );
            }
        }

        for (letter, rect) in &l.all_headers {
            if !rect.intersects_y(l.all_viewport.top, l.all_viewport.bottom) {
                continue;
            }
            if let Ok(tb) = Self::solid(rt, 0x8FA0B8, 0.95) {
                Self::draw_text(
                    rt,
                    &letter.to_string(),
                    *rect,
                    &self.fmt.f13_semi,
                    &tb.cast::<ID2D1Brush>().unwrap(),
                );
            }
        }

        for row in &l.all_rows {
            if !row.row.intersects_y(l.all_viewport.top, l.all_viewport.bottom) {
                continue;
            }
            let Some(app) = state.installed_apps.get(row.app_index) else {
                continue;
            };
            let hovered = state.hover_panel == Some(HitTarget::AllAppRow(row.app_index))
                || state.hover_panel == Some(HitTarget::AllAppPin(row.app_index));
            let pinned = state.is_pinned(&app.lnk_path);
            if hovered {
                if let Ok(bg) = Self::solid(rt, 0xFFFFFF, 0.10) {
                    rt.FillRoundedRectangle(&rounded(row.row, 10.0), &bg.cast::<ID2D1Brush>().unwrap());
                }
            } else if let Ok(bg) = Self::solid(rt, 0xFFFFFF, 0.045) {
                rt.FillRoundedRectangle(&rounded(row.row, 10.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
            if let Ok(bd) = Self::solid(rt, 0xFFFFFF, if hovered { 0.16 } else { 0.08 }) {
                rt.DrawRoundedRectangle(
                    &rounded(row.row, 10.0),
                    &bd.cast::<ID2D1Brush>().unwrap(),
                    1.0,
                    None,
                );
            }

            if let Some(icon) = crate::apps::peek_icon(&app.lnk_path) {
                self.draw_icon_bitmap(rt, &icon, row.icon);
            } else {
                let ch = app
                    .name
                    .chars()
                    .find(|c| !c.is_whitespace())
                    .unwrap_or('A')
                    .to_uppercase()
                    .to_string();
                if let Ok(bg) = Self::solid(rt, 0x3A4A63, 0.9) {
                    rt.FillRoundedRectangle(&rounded(row.icon, 7.0), &bg.cast::<ID2D1Brush>().unwrap());
                }
                if let Ok(tb) = Self::solid(rt, 0xF4F7FC, 0.95) {
                    Self::draw_text(rt, &ch, row.icon, &self.fmt.f12_semi_center, &tb.cast::<ID2D1Brush>().unwrap());
                }
            }

            let label = if pinned || hovered {
                row.label
            } else {
                RectF::new(
                    row.label.left,
                    row.label.top,
                    row.row.right - row.label.left - 14.0,
                    row.label.height(),
                )
            };
            if let Ok(tb) = Self::solid(rt, 0xE6EEF8, 0.96) {
                self.draw_text_layout_ellipsis(rt, &app.name, label, &self.fmt.f12, &tb.cast::<ID2D1Brush>().unwrap());
            }

            if pinned || hovered {
                let pin_hover = state.hover_panel == Some(HitTarget::AllAppPin(row.app_index));
                if pinned {
                    if let Ok(bg) = Self::solid(rt, 0x2F7CF6, if pin_hover { 0.55 } else { 0.38 }) {
                        rt.FillRoundedRectangle(&rounded(row.pin, 7.0), &bg.cast::<ID2D1Brush>().unwrap());
                    }
                } else if let Ok(bg) = Self::solid(rt, 0xFFFFFF, if pin_hover { 0.16 } else { 0.08 }) {
                    rt.FillRoundedRectangle(&rounded(row.pin, 7.0), &bg.cast::<ID2D1Brush>().unwrap());
                }
                if let Ok(bd) = Self::solid(rt, 0xFFFFFF, 0.18) {
                    rt.DrawRoundedRectangle(&rounded(row.pin, 7.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
                }
                if let Ok(tb) = Self::solid(rt, 0xF4F7FC, 0.96) {
                    Self::draw_text(rt, "固定", row.pin, &self.fmt.f11_center, &tb.cast::<ID2D1Brush>().unwrap());
                }
            }
        }

        if l.all_max_scroll > 1.0 {
            let vh = l.all_viewport.height();
            let total = vh + l.all_max_scroll;
            let thumb_h = (vh * vh / total).clamp(28.0, vh);
            let t = (state.all_scroll / l.all_max_scroll).clamp(0.0, 1.0);
            let thumb_y = l.all_viewport.top + (vh - thumb_h) * t;
            let thumb = RectF::new(l.all_viewport.right - 4.0, thumb_y, 2.5, thumb_h);
            if let Ok(tb) = Self::solid(rt, 0xFFFFFF, 0.28) {
                rt.FillRoundedRectangle(&rounded(thumb, 1.2), &tb.cast::<ID2D1Brush>().unwrap());
            }
        }

        let _ = rt.PopAxisAlignedClip();

        let mut present = [false; 27];
        for (c, _) in &l.letter_content_y {
            let rank = section_rank(*c) as usize;
            if rank < present.len() {
                present[rank] = true;
            }
        }
        // 两列同时从顶部排，高亮离视口顶最近的字母；同一高度取更靠前的字母
        let mut active_pick: Option<(f32, u8)> = None;
        for (c, y) in &l.letter_content_y {
            if *y <= state.all_scroll + 6.0 {
                let rank = section_rank(*c);
                let replace = match active_pick {
                    None => true,
                    Some((ay, ar)) => *y > ay + 1.0 || ((*y - ay).abs() <= 1.0 && rank < ar),
                };
                if replace {
                    active_pick = Some((*y, rank));
                }
            }
        }
        let active_rank = active_pick.map(|(_, rank)| rank as usize);
        for (i, (_, rect)) in l.all_letters.iter().enumerate() {
            let hovered = state.hover_panel == Some(HitTarget::AllAppLetter(i as u8));
            let active = active_rank == Some(i);
            let (hex, alpha) = if active {
                (0xF4F7FC, 0.98)
            } else if present[i] {
                (0xC5D2E6, if hovered { 1.0 } else { 0.82 })
            } else {
                (0x7E8CA3, if hovered { 0.7 } else { 0.38 })
            };
            if let Ok(tb) = Self::solid(rt, hex, alpha) {
                let label = if i == 26 {
                    "#".to_string()
                } else {
                    ((b'A' + i as u8) as char).to_string()
                };
                Self::draw_text(rt, &label, *rect, &self.fmt.f10_5, &tb.cast::<ID2D1Brush>().unwrap());
            }
        }
    }

    unsafe fn draw_themed_card(&self, rt: &ID2D1DCRenderTarget, rect: RectF, pal: &PanelPalette) {
        if let Ok(bg) = Self::solid(rt, pal.card_bg.hex, pal.card_bg.alpha) {
            rt.FillRoundedRectangle(&rounded(rect, pal.card_radius), &bg.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(bd) = Self::solid(rt, pal.card_border.hex, pal.card_border.alpha) {
            rt.DrawRoundedRectangle(
                &rounded(rect, pal.card_radius),
                &bd.cast::<ID2D1Brush>().unwrap(),
                pal.border_width,
                None,
            );
        }
    }

    unsafe fn draw_themed_pill_button(
        &self,
        rt: &ID2D1DCRenderTarget,
        rect: RectF,
        label: &str,
        hovered: bool,
        pal: &PanelPalette,
    ) {
        let bg_col = if hovered { pal.pill_hover_bg } else { pal.pill_bg };
        if let Ok(bg) = Self::solid(rt, bg_col.hex, bg_col.alpha) {
            rt.FillRoundedRectangle(&rounded(rect, 6.0), &bg.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(bd) = Self::solid(rt, pal.pill_border.hex, pal.pill_border.alpha) {
            rt.DrawRoundedRectangle(
                &rounded(rect, 6.0),
                &bd.cast::<ID2D1Brush>().unwrap(),
                pal.border_width,
                None,
            );
        }
        if let Ok(tb) = Self::solid(rt, pal.pill_text.hex, pal.pill_text.alpha) {
            Self::draw_text(rt, label, rect, &self.fmt.f11_center, &tb.cast::<ID2D1Brush>().unwrap());
        }
    }

    unsafe fn draw_themed_icon_square_btn(
        &self,
        rt: &ID2D1DCRenderTarget,
        rect: RectF,
        hovered: bool,
        pal: &PanelPalette,
    ) {
        if hovered {
            if let Ok(bg) = Self::solid(rt, pal.pill_hover_bg.hex, pal.pill_hover_bg.alpha) {
                rt.FillRoundedRectangle(&rounded(rect, 7.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
            if pal.bauhaus_index {
                if let Ok(bd) = Self::solid(rt, pal.card_border.hex, pal.card_border.alpha) {
                    rt.DrawRoundedRectangle(
                        &rounded(rect, 7.0),
                        &bd.cast::<ID2D1Brush>().unwrap(),
                        pal.border_width,
                        None,
                    );
                }
            }
        }
    }

    unsafe fn draw_glass_card(&self, rt: &ID2D1DCRenderTarget, rect: RectF, rad: f32) {
        if let Ok(bg) = Self::solid(rt, 0xFFFFFF, 0.055) {
            rt.FillRoundedRectangle(&rounded(rect, rad), &bg.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(bd) = Self::solid(rt, 0xFFFFFF, 0.095) {
            rt.DrawRoundedRectangle(&rounded(rect, rad), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
        }
    }

    unsafe fn draw_pill_button(&self, rt: &ID2D1DCRenderTarget, rect: RectF, label: &str, hovered: bool) {
        if let Ok(bg) = Self::solid(rt, 0xFFFFFF, if hovered { 0.14 } else { 0.06 }) {
            rt.FillRoundedRectangle(&rounded(rect, 6.0), &bg.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(bd) = Self::solid(rt, 0xFFFFFF, 0.11) {
            rt.DrawRoundedRectangle(&rounded(rect, 6.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
        }
        if let Ok(tb) = Self::solid(rt, 0xC6D1E2, 0.95) {
            Self::draw_text(rt, label, rect, &self.fmt.f11_center, &tb.cast::<ID2D1Brush>().unwrap());
        }
    }

    unsafe fn draw_tab_btn(&self, rt: &ID2D1DCRenderTarget, rect: RectF, label: &str, active: bool, hovered: bool) {
        if active {
            if let Ok(bg) = Self::solid(rt, 0x3D5270, 0.65) {
                rt.FillRoundedRectangle(&rounded(rect, 6.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
        } else if hovered {
            if let Ok(bg) = Self::solid(rt, 0xFFFFFF, 0.08) {
                rt.FillRoundedRectangle(&rounded(rect, 6.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
        }
        let col = if active { 0xF4F7FC } else { 0x99A6BC };
        if let Ok(tb) = Self::solid(rt, col, 0.95) {
            Self::draw_text(rt, label, rect, &self.fmt.f11_center, &tb.cast::<ID2D1Brush>().unwrap());
        }
    }

    unsafe fn draw_icon_square_btn(&self, rt: &ID2D1DCRenderTarget, rect: RectF, hovered: bool) {
        if hovered {
            if let Ok(bg) = Self::solid(rt, 0xFFFFFF, 0.12) {
                rt.FillRoundedRectangle(&rounded(rect, 7.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
        }
    }

    unsafe fn draw_app_entry(
        &self,
        rt: &ID2D1DCRenderTarget,
        entry: &AppEntry,
        hit_r: RectF,
        icon_r: RectF,
        hovered: bool,
        dim: bool,
    ) {
        let alpha = if dim { 0.25 } else { 1.0 };
        if hovered {
            if let Ok(hbg) = Self::solid(rt, 0xFFFFFF, 0.09) {
                rt.FillRoundedRectangle(&rounded(hit_r, 9.0), &hbg.cast::<ID2D1Brush>().unwrap());
            }
        }
        if let Ok(grad) = Self::linear_grad(
            rt,
            icon_r,
            rgba(entry.bg_top, alpha),
            rgba(entry.bg_bottom, alpha),
            false,
        ) {
            rt.FillRoundedRectangle(&rounded(icon_r, 11.0), &grad.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(bd) = Self::solid(rt, 0xFFFFFF, 0.14 * alpha) {
            rt.DrawRoundedRectangle(&rounded(icon_r, 11.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
        }

        if let Some(icon) = crate::apps::peek_icon(&entry.target) {
            let inset = 7.0;
            self.draw_icon_bitmap(
                rt,
                &icon,
                RectF::new(
                    icon_r.left + inset,
                    icon_r.top + inset,
                    icon_r.width() - inset * 2.0,
                    icon_r.height() - inset * 2.0,
                ),
            );
        } else if let Some(ch) = entry.name.chars().next() {
            let letter = ch.to_uppercase().to_string();
            if let Ok(b) = Self::solid(rt, 0xF4F7FC, 0.96 * alpha) {
                Self::draw_text(
                    rt,
                    &letter,
                    icon_r,
                    &self.fmt.f16_bold_center,
                    &b.cast::<ID2D1Brush>().unwrap(),
                );
            }
        } else {
            self.draw_app_glyph(rt, entry.glyph, icon_r, alpha);
        }

        let label_r = RectF::new(hit_r.left, icon_r.bottom + 5.0, hit_r.width(), 18.0);
        if let Ok(lb) = Self::solid(rt, 0xD2DCEB, 0.92 * alpha) {
            Self::draw_text(rt, &entry.name, label_r, &self.fmt.f10_5, &lb.cast::<ID2D1Brush>().unwrap());
        }
    }

    unsafe fn draw_app_glyph(&self, rt: &ID2D1DCRenderTarget, glyph: IconGlyph, r: RectF, alpha: f32) {
        let cx = (r.left + r.right) * 0.5;
        let cy = (r.top + r.bottom) * 0.5;
        let draw_sym = |sym: &str, hex: u32| {
            if let Ok(b) = Self::solid(rt, hex, 0.96 * alpha) {
                Self::draw_text(rt, sym, r, &self.fmt.f16_bold_center, &b.cast::<ID2D1Brush>().unwrap());
            }
        };

        match glyph {
            IconGlyph::Vscode => {
                if let Ok(b) = Self::solid(rt, 0x29A8F2, 0.98 * alpha) {
                    let br: ID2D1Brush = b.cast().unwrap();
                    rt.DrawLine(D2D_POINT_2F { x: cx - 10.0, y: cy - 6.0 }, D2D_POINT_2F { x: cx + 7.0, y: cy + 9.0 }, &br, 3.2, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx - 10.0, y: cy + 6.0 }, D2D_POINT_2F { x: cx + 7.0, y: cy - 9.0 }, &br, 3.2, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx + 7.0, y: cy - 9.0 }, D2D_POINT_2F { x: cx + 7.0, y: cy + 9.0 }, &br, 3.6, None);
                }
            }
            IconGlyph::Rust => {
                if let Ok(b) = Self::solid(rt, 0xF47838, 0.96 * alpha) {
                    rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 11.5, radiusY: 11.5 }, &b.cast::<ID2D1Brush>().unwrap(), 2.6, None);
                }
                draw_sym("R", 0xFFFFFF);
            }
            IconGlyph::Terminal => draw_sym(">_", 0xEEF4FC),
            IconGlyph::GitKraken => {
                if let Ok(b) = Self::solid(rt, 0x35D0BA, 0.95 * alpha) {
                    rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy - 2.0 }, radiusX: 9.0, radiusY: 8.5 }, &b.cast::<ID2D1Brush>().unwrap());
                }
                if let Ok(b) = Self::solid(rt, 0x19252E, 0.95 * alpha) {
                    let br: ID2D1Brush = b.cast().unwrap();
                    rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx - 3.2, y: cy - 2.0 }, radiusX: 1.8, radiusY: 1.8 }, &br);
                    rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx + 3.2, y: cy - 2.0 }, radiusX: 1.8, radiusY: 1.8 }, &br);
                }
            }
            IconGlyph::GitHub => {
                if let Ok(b) = Self::solid(rt, 0xFFFFFF, 0.95 * alpha) {
                    rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 11.0, radiusY: 11.0 }, &b.cast::<ID2D1Brush>().unwrap());
                }
                if let Ok(b) = Self::solid(rt, 0x20252E, 0.95 * alpha) {
                    Self::draw_text(rt, "GH", r, &self.fmt.f11_center, &b.cast::<ID2D1Brush>().unwrap());
                }
            }
            IconGlyph::Cursor => {
                if let Ok(b) = Self::solid(rt, 0xE6EDF7, 0.95 * alpha) {
                    let br: ID2D1Brush = b.cast().unwrap();
                    rt.DrawLine(D2D_POINT_2F { x: cx - 7.0, y: cy - 8.0 }, D2D_POINT_2F { x: cx + 9.0, y: cy }, &br, 2.2, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx + 9.0, y: cy }, D2D_POINT_2F { x: cx - 2.0, y: cy + 9.0 }, &br, 2.2, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx - 2.0, y: cy + 9.0 }, D2D_POINT_2F { x: cx - 7.0, y: cy - 8.0 }, &br, 2.2, None);
                }
            }
            IconGlyph::FolderBlue => self.draw_folder_glyph(rt, cx, cy, 0x6AA8F8, alpha),
            IconGlyph::FolderGreen => self.draw_folder_glyph(rt, cx, cy, 0x2CD4A8, alpha),
            IconGlyph::FolderYellow => self.draw_folder_glyph(rt, cx, cy, 0xF5B942, alpha),
            IconGlyph::ChatGpt => {
                if let Ok(b) = Self::solid(rt, 0xD9F4EC, 0.96 * alpha) {
                    let br: ID2D1Brush = b.cast().unwrap();
                    rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 10.0, radiusY: 10.0 }, &br, 2.0, None);
                    rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 4.2, radiusY: 4.2 }, &br, 1.8, None);
                }
            }
            IconGlyph::Claude => draw_sym("✳", 0xFFF3EB),
            IconGlyph::WeChat => {
                if let Ok(b) = Self::solid(rt, 0xFFFFFF, 0.95 * alpha) {
                    let br: ID2D1Brush = b.cast().unwrap();
                    rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx - 3.0, y: cy - 2.0 }, radiusX: 8.0, radiusY: 6.5 }, &br);
                    rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx + 4.5, y: cy + 3.0 }, radiusX: 6.5, radiusY: 5.2 }, &br);
                }
            }
            IconGlyph::Slack => draw_sym("#", 0x4A154B),
            IconGlyph::Discord => draw_sym("DC", 0xFFFFFF),
            IconGlyph::Feishu => {
                if let Ok(b) = Self::solid(rt, 0x2474FF, 0.96 * alpha) {
                    let br: ID2D1Brush = b.cast().unwrap();
                    rt.DrawLine(D2D_POINT_2F { x: cx - 8.0, y: cy - 4.0 }, D2D_POINT_2F { x: cx + 8.0, y: cy - 9.0 }, &br, 3.0, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx - 8.0, y: cy - 4.0 }, D2D_POINT_2F { x: cx + 2.0, y: cy + 8.0 }, &br, 3.0, None);
                }
            }
            IconGlyph::Notion => draw_sym("N", 0xFFFFFF),
            IconGlyph::Obsidian => {
                if let Ok(b) = Self::solid(rt, 0xA882FF, 0.96 * alpha) {
                    let br: ID2D1Brush = b.cast().unwrap();
                    rt.DrawLine(D2D_POINT_2F { x: cx, y: cy - 11.0 }, D2D_POINT_2F { x: cx + 8.0, y: cy }, &br, 2.4, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx + 8.0, y: cy }, D2D_POINT_2F { x: cx, y: cy + 11.0 }, &br, 2.4, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx, y: cy + 11.0 }, D2D_POINT_2F { x: cx - 8.0, y: cy }, &br, 2.4, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx - 8.0, y: cy }, D2D_POINT_2F { x: cx, y: cy - 11.0 }, &br, 2.4, None);
                }
            }
            IconGlyph::Figma => {
                let pts = [
                    (cx - 3.5, cy - 7.0, 0xF24E1E),
                    (cx + 3.5, cy - 7.0, 0xFF7262),
                    (cx - 3.5, cy, 0xA259FF),
                    (cx + 3.5, cy, 0x1ABCFE),
                    (cx - 3.5, cy + 7.0, 0x0ACF83),
                ];
                for (px, py, col) in pts {
                    if let Ok(b) = Self::solid(rt, col, 0.96 * alpha) {
                        rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: px, y: py }, radiusX: 3.4, radiusY: 3.4 }, &b.cast::<ID2D1Brush>().unwrap());
                    }
                }
            }
            IconGlyph::Arc => draw_sym("A", 0xFFD0EC),
            IconGlyph::Todoist => draw_sym("✓", 0xFFFFFF),
            IconGlyph::Bilibili => draw_sym("TV", 0xFFFFFF),
            IconGlyph::Spotify => {
                if let Ok(b) = Self::solid(rt, 0x0C1A12, 0.95 * alpha) {
                    let br: ID2D1Brush = b.cast().unwrap();
                    rt.DrawLine(D2D_POINT_2F { x: cx - 8.0, y: cy - 4.0 }, D2D_POINT_2F { x: cx + 8.0, y: cy - 2.0 }, &br, 2.4, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx - 7.0, y: cy + 1.0 }, D2D_POINT_2F { x: cx + 7.0, y: cy + 2.5 }, &br, 2.2, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx - 5.5, y: cy + 6.0 }, D2D_POINT_2F { x: cx + 5.5, y: cy + 7.0 }, &br, 2.0, None);
                }
            }
        }
    }

    unsafe fn draw_folder_glyph(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, col: u32, alpha: f32) {
        if let Ok(b) = Self::solid(rt, col, 0.96 * alpha) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.FillRoundedRectangle(&rounded(RectF::new(cx - 12.0, cy - 9.0, 10.0, 5.0), 2.0), &br);
            rt.FillRoundedRectangle(&rounded(RectF::new(cx - 12.0, cy - 6.0, 24.0, 16.0), 3.0), &br);
        }
    }

    unsafe fn draw_clock_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, hex: u32, alpha: f32) {
        if let Ok(b) = Self::solid(rt, hex, alpha) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 5.5, radiusY: 5.5 }, &br, 1.3, None);
            rt.DrawLine(D2D_POINT_2F { x: cx, y: cy }, D2D_POINT_2F { x: cx, y: cy - 3.0 }, &br, 1.2, None);
            rt.DrawLine(D2D_POINT_2F { x: cx, y: cy }, D2D_POINT_2F { x: cx + 2.5, y: cy + 1.0 }, &br, 1.2, None);
        }
    }

    unsafe fn draw_cal_icon(&self, rt: &ID2D1DCRenderTarget, x: f32, y: f32, hex: u32, alpha: f32) {
        if let Ok(b) = Self::solid(rt, hex, alpha) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawRoundedRectangle(&rounded(RectF::new(x, y, 11.0, 11.0), 2.0), &br, 1.2, None);
            rt.DrawLine(D2D_POINT_2F { x, y: y + 3.8 }, D2D_POINT_2F { x: x + 11.0, y: y + 3.8 }, &br, 1.1, None);
        }
    }

    unsafe fn draw_todo_icon(&self, rt: &ID2D1DCRenderTarget, x: f32, y: f32, hex: u32, alpha: f32) {
        if let Ok(b) = Self::solid(rt, hex, alpha) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawRoundedRectangle(&rounded(RectF::new(x, y, 11.0, 11.0), 2.2), &br, 1.2, None);
            rt.DrawLine(D2D_POINT_2F { x: x + 2.5, y: y + 5.8 }, D2D_POINT_2F { x: x + 4.8, y: y + 8.2 }, &br, 1.2, None);
            rt.DrawLine(D2D_POINT_2F { x: x + 4.8, y: y + 8.2 }, D2D_POINT_2F { x: x + 8.6, y: y + 3.4 }, &br, 1.2, None);
        }
    }

    unsafe fn draw_group_icon(&self, rt: &ID2D1DCRenderTarget, kind: GroupIconKind, cx: f32, cy: f32) {
        if let Ok(b) = Self::solid(rt, 0x9BB0CA, 0.92) {
            let br: ID2D1Brush = b.cast().unwrap();
            match kind {
                GroupIconKind::Code => {
                    Self::draw_text(rt, "</>", RectF::new(cx - 10.0, cy - 8.0, 20.0, 16.0), &self.fmt.f10_5, &br);
                }
                GroupIconKind::Folder => {
                    rt.DrawRoundedRectangle(&rounded(RectF::new(cx - 6.0, cy - 4.0, 12.0, 9.0), 1.5), &br, 1.2, None);
                }
                GroupIconKind::Bot => {
                    rt.DrawRoundedRectangle(&rounded(RectF::new(cx - 5.5, cy - 4.5, 11.0, 9.0), 2.0), &br, 1.2, None);
                }
                GroupIconKind::Chat => {
                    rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 5.5, radiusY: 4.5 }, &br, 1.2, None);
                }
                GroupIconKind::Briefcase => {
                    rt.DrawRoundedRectangle(&rounded(RectF::new(cx - 5.5, cy - 3.5, 11.0, 8.0), 1.5), &br, 1.2, None);
                }
                GroupIconKind::Music => {
                    rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx - 2.0, y: cy + 2.5 }, radiusX: 2.3, radiusY: 2.0 }, &br, 1.2, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx + 0.3, y: cy + 2.5 }, D2D_POINT_2F { x: cx + 0.3, y: cy - 5.0 }, &br, 1.3, None);
                }
            }
        }
    }

    unsafe fn draw_sliders_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32) {
        if let Ok(b) = Self::solid(rt, 0xA8B8CE, 0.9) {
            let br: ID2D1Brush = b.cast().unwrap();
            for dy in [-4.0_f32, 0.0, 4.0] {
                rt.DrawLine(D2D_POINT_2F { x: cx - 6.0, y: cy + dy }, D2D_POINT_2F { x: cx + 6.0, y: cy + dy }, &br, 1.2, None);
            }
        }
    }

    unsafe fn draw_gear_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, hex: u32, alpha: f32) {
        if let Ok(b) = Self::solid(rt, hex, alpha) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 5.5, radiusY: 5.5 }, &br, 1.6, None);
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 2.0, radiusY: 2.0 }, &br, 1.2, None);
        }
    }

    unsafe fn draw_lock_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, hex: u32, alpha: f32) {
        if let Ok(b) = Self::solid(rt, hex, alpha) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawRoundedRectangle(&rounded(RectF::new(cx - 5.0, cy - 1.0, 10.0, 7.5), 1.8), &br, 1.3, None);
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy - 3.5 }, radiusX: 3.0, radiusY: 3.0 }, &br, 1.3, None);
        }
    }

    unsafe fn draw_power_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32, hex: u32, alpha: f32) {
        if let Ok(b) = Self::solid(rt, hex, alpha) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy + 0.8 }, radiusX: 5.6, radiusY: 5.6 }, &br, 1.5, None);
            rt.DrawLine(D2D_POINT_2F { x: cx, y: cy - 6.2 }, D2D_POINT_2F { x: cx, y: cy - 0.5 }, &br, 1.6, None);
        }
    }
}
