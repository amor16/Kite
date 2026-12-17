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
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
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

use crate::layout::{
    compute_panel_layout, compute_topbar_layout, RectF, PANEL_H, PANEL_W, TOPBAR_H, TOPBAR_W,
};
use crate::model::{
    ActiveInput, AppEntry, AppState, GroupIconKind, HitTarget, IconGlyph, RightTab,
};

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

        rt.BeginDraw();
        rt.Clear(Some(&rgba(0x131A26, 0.72)));

        // 外框高光描边
        if let Ok(border_b) = Self::solid(&rt, 0xFFFFFF, 0.14) {
            rt.DrawRoundedRectangle(
                &rounded(RectF::new(0.5, 0.5, PANEL_W - 1.0, PANEL_H - 1.0), 14.0),
                &border_b.cast::<ID2D1Brush>().unwrap(),
                1.0,
                None,
            );
        }

        let l = compute_panel_layout(state);

        // ===== 1. 左侧：倒计时与纪念日 =====
        self.draw_glass_card(&rt, l.countdown_card, 12.0);
        // 图标与标题
        self.draw_clock_icon(&rt, l.countdown_card.left + 19.0, l.countdown_card.top + 20.0);
        if let Ok(tb) = Self::solid(&rt, 0xE8EEF8, 0.96) {
            Self::draw_text(
                &rt,
                "倒计时 与 纪念日",
                RectF::new(l.countdown_card.left + 32.0, l.countdown_card.top + 10.0, 140.0, 20.0),
                &self.fmt.f12_semi,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }
        // 管理 & + 按钮
        self.draw_pill_button(
            &rt,
            l.countdown_manage_btn,
            "管理",
            state.hover_panel == Some(HitTarget::CountdownManage),
        );
        self.draw_pill_button(
            &rt,
            l.countdown_add_btn,
            "+",
            state.hover_panel == Some(HitTarget::CountdownAdd),
        );
        // 距离下班 & 倒计时大字
        if let Ok(sub_b) = Self::solid(&rt, 0x9CA9BE, 0.88) {
            Self::draw_text(
                &rt,
                "距离下班",
                RectF::new(l.countdown_card.left + 14.0, l.countdown_card.top + 48.0, 90.0, 22.0),
                &self.fmt.f12,
                &sub_b.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if let Ok(big_b) = Self::solid(&rt, 0xF4F7FC, 0.98) {
            Self::draw_text(
                &rt,
                &state.off_work_str,
                RectF::new(l.countdown_card.left + 140.0, l.countdown_card.top + 42.0, 150.0, 30.0),
                &self.fmt.f24_bold_right,
                &big_b.cast::<ID2D1Brush>().unwrap(),
            );
        }
        // 进度条轨道 + 蓝绿渐变填充
        if let Ok(track_b) = Self::solid(&rt, 0xFFFFFF, 0.10) {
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
            rgba(0x2D88FF, 0.95),
            rgba(0x22D59B, 0.95),
            true,
        ) {
            rt.FillRoundedRectangle(&rounded(fill_rect, 3.0), &grad.cast::<ID2D1Brush>().unwrap());
        }
        // 刻度短线
        if let Ok(tick_b) = Self::solid(&rt, 0xFFFFFF, 0.18) {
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
                if let Ok(mbg) = Self::solid(&rt, 0xFFFFFF, 0.06) {
                    rt.FillRoundedRectangle(&rounded(*mr, 13.0), &mbg.cast::<ID2D1Brush>().unwrap());
                }
                if let Ok(mbd) = Self::solid(&rt, 0xFFFFFF, 0.10) {
                    rt.DrawRoundedRectangle(&rounded(*mr, 13.0), &mbd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
                }
                let icon_hex = if i == 0 { 0xFF6B6B } else { 0xF7B731 };
                if let Ok(ic_b) = Self::solid(&rt, icon_hex, 0.95) {
                    Self::draw_text(
                        &rt,
                        &ms.icon,
                        RectF::new(mr.left + 8.0, mr.top, 16.0, mr.height()),
                        &self.fmt.f11,
                        &ic_b.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                if let Ok(mt_b) = Self::solid(&rt, 0xD2DCEB, 0.92) {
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
        self.draw_glass_card(&rt, l.calendar_card, 12.0);
        self.draw_cal_icon(&rt, l.calendar_card.left + 15.0, l.calendar_card.top + 14.0);
        if let Ok(tb) = Self::solid(&rt, 0xE8EEF8, 0.96) {
            Self::draw_text(
                &rt,
                "日历视图",
                RectF::new(l.calendar_card.left + 32.0, l.calendar_card.top + 10.0, 100.0, 20.0),
                &self.fmt.f12_semi,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }
        self.draw_pill_button(
            &rt,
            l.calendar_expand_btn,
            "展开月历 ▾",
            state.hover_panel == Some(HitTarget::CalendarExpand),
        );
        for (idx, cell_r) in l.day_cells.iter().enumerate() {
            if let Some(day) = state.week_days.get(idx) {
                let selected = idx == state.selected_day_idx;
                let hovered = state.hover_panel == Some(HitTarget::CalendarDay(idx));
                if selected {
                    if let Ok(sel_bg) = Self::solid(&rt, 0x2F7CF6, 0.34) {
                        rt.FillRoundedRectangle(
                            &rounded(*cell_r, 8.0),
                            &sel_bg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                    if let Ok(sel_bd) = Self::solid(&rt, 0x5AA0FF, 0.9) {
                        rt.DrawRoundedRectangle(
                            &rounded(*cell_r, 8.0),
                            &sel_bd.cast::<ID2D1Brush>().unwrap(),
                            1.2,
                            None,
                        );
                    }
                } else if hovered {
                    if let Ok(hbg) = Self::solid(&rt, 0xFFFFFF, 0.08) {
                        rt.FillRoundedRectangle(
                            &rounded(*cell_r, 8.0),
                            &hbg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }

                let num_col = if selected || day.is_today { 0xFFFFFF } else { 0xD6E0EE };
                if let Ok(nb) = Self::solid(&rt, num_col, 0.96) {
                    Self::draw_text(
                        &rt,
                        &format!("{}", day.day_num),
                        RectF::new(cell_r.left, cell_r.top + 6.0, cell_r.width(), 20.0),
                        &self.fmt.f14_semi_center,
                        &nb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                let wk_col = if selected { 0xCBE2FF } else { 0x8F9DB4 };
                if let Ok(wb) = Self::solid(&rt, wk_col, 0.92) {
                    Self::draw_text(
                        &rt,
                        day.week_label,
                        RectF::new(cell_r.left, cell_r.top + 28.0, cell_r.width(), 16.0),
                        &self.fmt.f10_5,
                        &wb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                if day.is_today || day.has_event {
                    let dot_col = if selected { 0xFFFFFF } else { 0x5BA0FF };
                    if let Ok(db) = Self::solid(&rt, dot_col, 0.92) {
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
        self.draw_glass_card(&rt, l.todo_card, 12.0);
        self.draw_todo_icon(&rt, l.todo_card.left + 14.0, l.todo_card.top + 14.0);
        let (done_cnt, total_cnt) = state.todo_counts();
        if let Ok(tb) = Self::solid(&rt, 0xE8EEF8, 0.96) {
            Self::draw_text(
                &rt,
                &format!("待办事项 ({}/{})", done_cnt, total_cnt),
                RectF::new(l.todo_card.left + 32.0, l.todo_card.top + 10.0, 160.0, 20.0),
                &self.fmt.f12_semi,
                &tb.cast::<ID2D1Brush>().unwrap(),
            );
        }
        self.draw_pill_button(
            &rt,
            l.todo_add_main_btn,
            "+",
            state.hover_panel == Some(HitTarget::TodoAddMain),
        );

        for tg in &l.todo_groups {
            if let Some(group) = state.todo_groups.get(tg.group_idx) {
                if let Ok(gb) = Self::solid(&rt, 0xAEB9CC, 0.92) {
                    Self::draw_text(
                        &rt,
                        &group.name,
                        RectF::new(l.todo_card.left + 14.0, tg.label_y, 70.0, 20.0),
                        &self.fmt.f12_semi,
                        &gb.cast::<ID2D1Brush>().unwrap(),
                    );
                }
                self.draw_pill_button(
                    &rt,
                    tg.add_btn,
                    "+",
                    state.hover_panel == Some(HitTarget::TodoAddGroup(tg.group_idx)),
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
                    if let Ok(hbg) = Self::solid(&rt, 0xFFFFFF, 0.06) {
                        rt.FillRoundedRectangle(
                            &rounded(ti.rect, 6.0),
                            &hbg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }
                // 复选框
                if item.done {
                    if let Ok(cb_bg) = Self::solid(&rt, 0x52647F, 0.85) {
                        rt.FillRoundedRectangle(
                            &rounded(ti.checkbox, 3.5),
                            &cb_bg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                    if let Ok(chk) = Self::solid(&rt, 0xE8EEF8, 0.95) {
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
                } else if let Ok(cb_bd) = Self::solid(&rt, 0x7E8CA3, 0.72) {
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
                let txt_col = if item.done { 0x7D8B9E } else { 0xDCE5F2 };
                if let Ok(tb) = Self::solid(&rt, txt_col, 0.95) {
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
        if let Ok(ibg) = Self::solid(
            &rt,
            0xFFFFFF,
            if todo_focused {
                0.08
            } else if todo_hover {
                0.06
            } else {
                0.04
            },
        ) {
            rt.FillRoundedRectangle(&rounded(l.todo_input, 7.0), &ibg.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(ibd) = Self::solid(
            &rt,
            if todo_focused { 0x5B9DFF } else { 0xFFFFFF },
            if todo_focused { 0.5 } else { 0.10 },
        ) {
            rt.DrawRoundedRectangle(&rounded(l.todo_input, 7.0), &ibd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
        }
        let todo_text_rect = RectF::new(
            l.todo_input.left + 10.0,
            l.todo_input.top,
            l.todo_input.width() - 18.0,
            l.todo_input.height(),
        );
        if state.new_todo_text.is_empty() {
            if let Ok(ph) = Self::solid(&rt, 0x8F9DB4, 0.78) {
                Self::draw_text(
                    &rt,
                    "+ 添加新待办... (Enter 键添加)",
                    todo_text_rect,
                    &self.fmt.f11,
                    &ph.cast::<ID2D1Brush>().unwrap(),
                );
            }
        } else if let Ok(tb) = Self::solid(&rt, 0xEEF3FA, 0.96) {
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
            if let Ok(cb) = Self::solid(&rt, 0x67A9FF, 0.95) {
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

        // ===== 4. 右侧顶部 Tab 与工具按钮 =====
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
        self.draw_pill_button(
            &rt,
            l.new_group_btn,
            "+ 新建分组",
            state.hover_panel == Some(HitTarget::NewGroupBtn),
        );
        self.draw_icon_square_btn(
            &rt,
            l.group_settings_btn,
            state.hover_panel == Some(HitTarget::GroupSettingsBtn),
        );
        self.draw_sliders_icon(
            &rt,
            (l.group_settings_btn.left + l.group_settings_btn.right) * 0.5,
            (l.group_settings_btn.top + l.group_settings_btn.bottom) * 0.5,
        );

        // ===== 5. 右侧应用区 =====
        if state.right_tab == RightTab::Pinned {
            for ag in &l.pinned_groups {
                if let Some(group) = state.app_groups.get(ag.group_idx) {
                    self.draw_glass_card(&rt, ag.card, 12.0);
                    self.draw_group_icon(
                        &rt,
                        group.icon_kind,
                        ag.card.left + 18.0,
                        ag.card.top + 20.0,
                    );
                    if let Ok(tb) = Self::solid(&rt, 0xE8EEF8, 0.96) {
                        Self::draw_text(
                            &rt,
                            &format!("{} ({})", group.title, group.items.len()),
                            RectF::new(ag.card.left + 32.0, ag.card.top + 10.0, ag.card.width() - 44.0, 20.0),
                            &self.fmt.f13_semi,
                            &tb.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                    for (ii, hit_r, icon_r) in &ag.items {
                        if let Some(entry) = group.items.get(*ii) {
                            let hovered = state.hover_panel == Some(HitTarget::AppItem(ag.group_idx, *ii));
                            let dim = !state.matches_search(&entry.name);
                            self.draw_app_entry(&rt, entry, *hit_r, *icon_r, hovered, dim);
                        }
                    }
                }
            }
        } else {
            // 全部应用视图外框卡片
            self.draw_glass_card(&rt, RectF::new(338.0, 64.0, PANEL_W - 356.0, 510.0), 12.0);
            let flat = state.all_apps_flat();
            for (flat_idx, gi, ii, hit_r, icon_r) in &l.all_app_items {
                if let Some(entry) = state
                    .app_groups
                    .get(*gi)
                    .and_then(|g| g.items.get(*ii))
                {
                    let hovered = state.hover_panel == Some(HitTarget::AllAppItem(*flat_idx));
                    self.draw_app_entry(&rt, entry, *hit_r, *icon_r, hovered, false);
                }
            }
            if flat.is_empty() {
                if let Ok(empty_b) = Self::solid(&rt, 0x9CA9BE, 0.8) {
                    Self::draw_text(
                        &rt,
                        "未找到匹配的应用，按 Enter 可直接通过默认浏览器搜索",
                        RectF::new(360.0, 280.0, 660.0, 30.0),
                        &self.fmt.f14,
                        &empty_b.cast::<ID2D1Brush>().unwrap(),
                    );
                }
            }
        }

        // ===== 6. 底栏 =====
        if let Ok(div) = Self::solid(&rt, 0xFFFFFF, 0.08) {
            rt.DrawLine(
                D2D_POINT_2F {
                    x: 0.0,
                    y: l.footer_top,
                },
                D2D_POINT_2F {
                    x: PANEL_W,
                    y: l.footer_top,
                },
                &div.cast::<ID2D1Brush>().unwrap(),
                1.0,
                None,
            );
        }

        // 左侧头像 + 用户名
        let av_cx = l.user_btn.left + 16.0;
        let av_cy = (l.user_btn.top + l.user_btn.bottom) * 0.5;
        if state.hover_panel == Some(HitTarget::FooterUser) {
            if let Ok(hbg) = Self::solid(&rt, 0xFFFFFF, 0.06) {
                rt.FillRoundedRectangle(&rounded(l.user_btn, 8.0), &hbg.cast::<ID2D1Brush>().unwrap());
            }
        }
        if let Ok(av_bg) = Self::linear_grad(
            &rt,
            RectF::new(av_cx - 13.0, av_cy - 13.0, 26.0, 26.0),
            rgba(0x4E8BFF, 0.95),
            rgba(0x2557B8, 0.95),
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
        if let Ok(ub) = Self::solid(&rt, 0xE5ECF7, 0.95) {
            Self::draw_text(
                &rt,
                &state.username,
                RectF::new(av_cx + 19.0, l.user_btn.top, 64.0, l.user_btn.height()),
                &self.fmt.f12_semi,
                &ub.cast::<ID2D1Brush>().unwrap(),
            );
        }

        // 竖线分隔
        if let Ok(sep) = Self::solid(&rt, 0xFFFFFF, 0.12) {
            rt.DrawLine(
                D2D_POINT_2F {
                    x: 126.0,
                    y: l.footer_top + 14.0,
                },
                D2D_POINT_2F {
                    x: 126.0,
                    y: PANEL_H - 14.0,
                },
                &sep.cast::<ID2D1Brush>().unwrap(),
                1.0,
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
        for (idx, tr) in l.tray_items.iter().enumerate() {
            if let Some(app) = state.running_apps.get(idx) {
                let hovered = state.hover_panel == Some(HitTarget::TrayItem(idx));
                if app.is_flashing {
                    // 消息通知闪烁：亮橙红与暗橙红交替脉动
                    let flash_bg = if state.flash_phase { 0.42 } else { 0.14 };
                    let flash_bd = if state.flash_phase { 0.92 } else { 0.40 };
                    if let Ok(bg) = Self::solid(&rt, 0xFF6A2B, flash_bg) {
                        rt.FillRoundedRectangle(&rounded(*tr, 8.0), &bg.cast::<ID2D1Brush>().unwrap());
                    }
                    if let Ok(bd) = Self::solid(&rt, 0xFF8C52, flash_bd) {
                        rt.DrawRoundedRectangle(&rounded(*tr, 8.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.2, None);
                    }
                } else {
                    if let Ok(bg) = Self::solid(&rt, 0xFFFFFF, if hovered { 0.14 } else { 0.05 }) {
                        rt.FillRoundedRectangle(&rounded(*tr, 8.0), &bg.cast::<ID2D1Brush>().unwrap());
                    }
                    if let Ok(bd) = Self::solid(&rt, 0xFFFFFF, if hovered { 0.22 } else { 0.09 }) {
                        rt.DrawRoundedRectangle(&rounded(*tr, 8.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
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
                    if let Ok(wt) = Self::solid(&rt, 0xE6EEF8, 0.95) {
                        Self::draw_text(
                            &rt,
                            &ch,
                            *tr,
                            &self.fmt.f11_center,
                            &wt.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }

                // 有打开并最小化窗口的底部显示亮蓝指示条
                if app.is_minimized {
                    if let Ok(bar) = Self::solid(&rt, 0x5AA0FF, 0.95) {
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
                    if let Ok(red) = Self::solid(&rt, 0xF04438, 0.98) {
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

        // 右下角 设置 / 锁屏 / 电源
        self.draw_icon_square_btn(
            &rt,
            l.footer_settings,
            state.hover_panel == Some(HitTarget::FooterSettings),
        );
        self.draw_gear_icon(
            &rt,
            (l.footer_settings.left + l.footer_settings.right) * 0.5,
            (l.footer_settings.top + l.footer_settings.bottom) * 0.5,
        );

        self.draw_icon_square_btn(
            &rt,
            l.footer_lock,
            state.hover_panel == Some(HitTarget::FooterLock),
        );
        self.draw_lock_icon(
            &rt,
            (l.footer_lock.left + l.footer_lock.right) * 0.5,
            (l.footer_lock.top + l.footer_lock.bottom) * 0.5,
        );

        self.draw_icon_square_btn(
            &rt,
            l.footer_power,
            state.hover_panel == Some(HitTarget::FooterPower),
        );
        self.draw_power_icon(
            &rt,
            (l.footer_power.left + l.footer_power.right) * 0.5,
            (l.footer_power.top + l.footer_power.bottom) * 0.5,
        );

        // ===== 7. 轻提示 Toast =====
        if let Some((msg, _)) = &state.toast {
            let tw = (self.measure_text_width(msg, &self.fmt.f12) + 36.0).clamp(160.0, 520.0);
            let tr = RectF::new((PANEL_W - tw) * 0.5, PANEL_H - 96.0, tw, 32.0);
            if let Ok(bg) = Self::solid(&rt, 0x0E1420, 0.92) {
                rt.FillRoundedRectangle(&rounded(tr, 16.0), &bg.cast::<ID2D1Brush>().unwrap());
            }
            if let Ok(bd) = Self::solid(&rt, 0x67A9FF, 0.5) {
                rt.DrawRoundedRectangle(&rounded(tr, 16.0), &bd.cast::<ID2D1Brush>().unwrap(), 1.0, None);
            }
            if let Ok(wt) = Self::solid(&rt, 0xF1F5FC, 0.98) {
                Self::draw_text(
                    &rt,
                    msg,
                    tr,
                    &self.fmt.f11_center,
                    &wt.cast::<ID2D1Brush>().unwrap(),
                );
            }
        }

        // ===== 8. 底栏应用名称 Tooltip（最后绘制，保证置顶且支持多行）=====
        if let Some(HitTarget::TrayItem(idx)) = state.hover_panel {
            if let (Some(tr), Some(app)) = (l.tray_items.get(idx), state.running_apps.get(idx)) {
                let label = app
                    .name
                    .trim()
                    .replace("\r\n", "\n")
                    .replace('\r', "\n");
                if !label.is_empty() {
                    const TIP_MAX_W: f32 = 280.0;
                    const TIP_PAD_X: f32 = 14.0;
                    const TIP_PAD_Y: f32 = 12.0;
                    const TIP_GAP: f32 = 8.0;
                    const TIP_MAX_H: f32 = 120.0;

                    let content_max_w = TIP_MAX_W - TIP_PAD_X * 2.0;
                    let (text_w, mut text_h) =
                        self.measure_wrapped_text(&label, &self.fmt.f11_center, content_max_w);
                    // DirectWrite 高度偏紧，略加行间呼吸感
                    text_h += 2.0;
                    let tip_w = (text_w + TIP_PAD_X * 2.0).clamp(64.0, TIP_MAX_W);
                    let tip_h = (text_h + TIP_PAD_Y * 2.0).clamp(28.0, TIP_MAX_H);
                    // 始终吸附在对应底栏图标正上方，不因待办输入框等上移
                    let tip_x = ((tr.left + tr.right) * 0.5 - tip_w * 0.5)
                        .clamp(14.0, PANEL_W - 14.0 - tip_w);
                    let tip_y = (tr.top - TIP_GAP - tip_h).max(8.0);
                    let tip_r = RectF::new(tip_x, tip_y, tip_w, tip_h);
                    let text_r = RectF::new(
                        tip_r.left + TIP_PAD_X,
                        tip_r.top + TIP_PAD_Y,
                        tip_w - TIP_PAD_X * 2.0,
                        tip_h - TIP_PAD_Y * 2.0,
                    );

                    // 不透明底，确保盖住下方待办输入框等元素
                    if let Ok(bg) = Self::solid(&rt, 0x0C121D, 1.0) {
                        rt.FillRoundedRectangle(
                            &rounded(tip_r, 6.0),
                            &bg.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                    if let Ok(bd) = Self::solid(&rt, 0xFFFFFF, 0.22) {
                        rt.DrawRoundedRectangle(
                            &rounded(tip_r, 6.0),
                            &bd.cast::<ID2D1Brush>().unwrap(),
                            1.0,
                            None,
                        );
                    }
                    if let Ok(wt) = Self::solid(&rt, 0xEFF4FC, 1.0) {
                        self.draw_wrapped_text(
                            &rt,
                            &label,
                            text_r,
                            &self.fmt.f11_center,
                            &wt.cast::<ID2D1Brush>().unwrap(),
                        );
                    }
                }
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

        self.draw_app_glyph(rt, entry.glyph, icon_r, alpha);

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

    unsafe fn draw_clock_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32) {
        if let Ok(b) = Self::solid(rt, 0xA8B8CE, 0.9) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 5.5, radiusY: 5.5 }, &br, 1.3, None);
            rt.DrawLine(D2D_POINT_2F { x: cx, y: cy }, D2D_POINT_2F { x: cx, y: cy - 3.0 }, &br, 1.2, None);
            rt.DrawLine(D2D_POINT_2F { x: cx, y: cy }, D2D_POINT_2F { x: cx + 2.5, y: cy + 1.0 }, &br, 1.2, None);
        }
    }

    unsafe fn draw_cal_icon(&self, rt: &ID2D1DCRenderTarget, x: f32, y: f32) {
        if let Ok(b) = Self::solid(rt, 0xA8B8CE, 0.9) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawRoundedRectangle(&rounded(RectF::new(x, y, 11.0, 11.0), 2.0), &br, 1.2, None);
            rt.DrawLine(D2D_POINT_2F { x, y: y + 3.8 }, D2D_POINT_2F { x: x + 11.0, y: y + 3.8 }, &br, 1.1, None);
        }
    }

    unsafe fn draw_todo_icon(&self, rt: &ID2D1DCRenderTarget, x: f32, y: f32) {
        if let Ok(b) = Self::solid(rt, 0xA8B8CE, 0.9) {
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

    unsafe fn draw_gear_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32) {
        if let Ok(b) = Self::solid(rt, 0xA8B8CE, 0.92) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 5.5, radiusY: 5.5 }, &br, 1.6, None);
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: 2.0, radiusY: 2.0 }, &br, 1.2, None);
        }
    }

    unsafe fn draw_lock_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32) {
        if let Ok(b) = Self::solid(rt, 0xA8B8CE, 0.92) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawRoundedRectangle(&rounded(RectF::new(cx - 5.0, cy - 1.0, 10.0, 7.5), 1.8), &br, 1.3, None);
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy - 3.5 }, radiusX: 3.0, radiusY: 3.0 }, &br, 1.3, None);
        }
    }

    unsafe fn draw_power_icon(&self, rt: &ID2D1DCRenderTarget, cx: f32, cy: f32) {
        if let Ok(b) = Self::solid(rt, 0xEB6B6B, 0.94) {
            let br: ID2D1Brush = b.cast().unwrap();
            rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy + 0.8 }, radiusX: 5.6, radiusY: 5.6 }, &br, 1.5, None);
            rt.DrawLine(D2D_POINT_2F { x: cx, y: cy - 6.2 }, D2D_POINT_2F { x: cx, y: cy - 0.5 }, &br, 1.6, None);
        }
    }
}
