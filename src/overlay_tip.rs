//! 独立无焦点顶层浮层窗口（方案 A）：
//! 用于渲染底部最小化栏悬停 Tooltip 与原生轻提示 Toast。
//!
//! 采用 `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED`，
//! 通过 Direct2D + DirectWrite 绘制到 32 位 BGRA 内存位图再调用 `UpdateLayeredWindow`，
//! 从物理窗口层级上保证永远置于 `hwnd_panel` 与所有 WebView2 子窗口之上，且不抢焦点、不截断鼠标事件。

use std::cell::RefCell;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, RegisterClassW, SetWindowPos, ShowWindow, UpdateLayeredWindow,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};

use crate::model::ThemeKind;

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayRequest {
    pub screen_x: i32,
    pub screen_y: i32,
    pub anchor_center_x: i32,
    pub min_screen_x: i32,
    pub max_screen_x: i32,
    pub text: String,
    pub theme: ThemeKind,
    pub dpi: f32,
    pub is_toast: bool,
}

struct OverlayHost {
    hwnd: HWND,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    fmt: IDWriteTextFormat,
    last: Option<OverlayRequest>,
    visible: bool,
}

thread_local! {
    static OVERLAY: RefCell<Option<OverlayHost>> = const { RefCell::new(None) };
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub unsafe fn init(hinst: HINSTANCE) {
    let class_name = crate::wide("KiteOverlayTipWindow");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(overlay_wnd_proc),
        hInstance: hinst,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    let _ = RegisterClassW(&wc);

    let title = crate::wide("KiteOverlayTip");
    let Ok(hwnd) = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
        PCWSTR(class_name.as_ptr()),
        PCWSTR(title.as_ptr()),
        WS_POPUP,
        0,
        0,
        1,
        1,
        HWND::default(),
        None,
        hinst,
        None,
    ) else {
        crate::log("[overlay_tip] CreateWindowExW failed");
        return;
    };

    let Ok(d2d) = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) else {
        crate::log("[overlay_tip] D2D1CreateFactory failed");
        return;
    };
    let Ok(dwrite) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else {
        crate::log("[overlay_tip] DWriteCreateFactory failed");
        return;
    };
    let font_w = crate::wide("Microsoft YaHei UI");
    let locale_w = crate::wide("zh-CN");
    let Ok(fmt) = dwrite.CreateTextFormat(
        PCWSTR(font_w.as_ptr()),
        None,
        DWRITE_FONT_WEIGHT_MEDIUM,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        11.5,
        PCWSTR(locale_w.as_ptr()),
    ) else {
        crate::log("[overlay_tip] CreateTextFormat failed");
        return;
    };
    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);

    OVERLAY.with(|cell| {
        *cell.borrow_mut() = Some(OverlayHost {
            hwnd,
            d2d,
            dwrite,
            fmt,
            last: None,
            visible: false,
        });
    });
}

pub unsafe fn hide() {
    OVERLAY.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(host) = guard.as_mut() else {
            return;
        };
        if host.visible {
            let _ = ShowWindow(host.hwnd, SW_HIDE);
            host.visible = false;
            host.last = None;
        }
    });
}

pub unsafe fn show(req: OverlayRequest) {
    OVERLAY.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(host) = guard.as_mut() else {
            return;
        };
        if host.visible && host.last.as_ref() == Some(&req) {
            return;
        }
        if render_and_present(host, &req) {
            host.last = Some(req);
            host.visible = true;
        }
    });
}

fn rgb_f(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

unsafe fn render_and_present(host: &OverlayHost, req: &OverlayRequest) -> bool {
    let scale = (req.dpi.max(96.0) / 96.0).clamp(1.0, 3.0);
    let (max_w_dip, pad_x_dip, pad_y_dip, radius_dip) = if req.is_toast {
        (520.0_f32, 18.0_f32, 8.0_f32, 16.0_f32)
    } else {
        (280.0_f32, 13.0_f32, 9.0_f32, 7.0_f32)
    };

    let content_max_w = max_w_dip - pad_x_dip * 2.0;
    let wide_text: Vec<u16> = req.text.encode_utf16().collect();
    let Ok(layout) = host
        .dwrite
        .CreateTextLayout(&wide_text, &host.fmt, content_max_w, 120.0)
    else {
        return false;
    };
    let mut metrics = DWRITE_TEXT_METRICS::default();
    if layout.GetMetrics(&mut metrics).is_err() {
        return false;
    }

    let w_dip = (metrics.widthIncludingTrailingWhitespace.ceil() + pad_x_dip * 2.0)
        .clamp(if req.is_toast { 160.0 } else { 64.0 }, max_w_dip);
    let h_dip = (metrics.height.ceil() + 2.0 + pad_y_dip * 2.0).clamp(
        if req.is_toast { 32.0 } else { 28.0 },
        128.0,
    );

    let margin_dip = 3.0_f32;
    let total_w_px = ((w_dip + margin_dip * 2.0) * scale).ceil() as i32;
    let total_h_px = ((h_dip + margin_dip * 2.0) * scale).ceil() as i32;
    if total_w_px <= 0 || total_h_px <= 0 {
        return false;
    }

    let mem_dc = CreateCompatibleDC(HDC::default());
    if mem_dc.is_invalid() {
        return false;
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: total_w_px,
            biHeight: -total_h_px,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(mem_dc);
        return false;
    };
    if bits.is_null() {
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(mem_dc);
        return false;
    }
    std::ptr::write_bytes(bits as *mut u8, 0, (total_w_px * total_h_px * 4) as usize);
    let old_obj = SelectObject(mem_dc, hbmp);

    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: req.dpi.max(96.0),
        dpiY: req.dpi.max(96.0),
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        ..Default::default()
    };

    let rendered = (|| -> bool {
        let Ok(rt): Result<ID2D1DCRenderTarget, _> = host.d2d.CreateDCRenderTarget(&props) else {
            return false;
        };
        let bind_rc = RECT {
            left: 0,
            top: 0,
            right: total_w_px,
            bottom: total_h_px,
        };
        if rt.BindDC(mem_dc, &bind_rc).is_err() {
            return false;
        }

        let (bg, bd, fg, border_w) = match (req.theme, req.is_toast) {
            (ThemeKind::Dark, false) => (
                rgb_f(0x0E1522, 0.97),
                rgb_f(0xFFFFFF, 0.24),
                rgb_f(0xF1F5FC, 1.0),
                1.0,
            ),
            (ThemeKind::Dark, true) => (
                rgb_f(0x0E1420, 0.96),
                rgb_f(0x67A9FF, 0.55),
                rgb_f(0xF1F5FC, 1.0),
                1.0,
            ),
            (ThemeKind::Light, false) => (
                rgb_f(0xFFFFFF, 0.98),
                rgb_f(0xCBD5E1, 1.0),
                rgb_f(0x181C24, 1.0),
                1.0,
            ),
            (ThemeKind::Light, true) => (
                rgb_f(0xFFFFFF, 0.98),
                rgb_f(0x2B8AEF, 0.75),
                rgb_f(0x181C24, 1.0),
                1.0,
            ),
            (ThemeKind::Bauhaus, _) => (
                rgb_f(0xF6F3EC, 1.0),
                rgb_f(0x18181B, 1.0),
                rgb_f(0x18181B, 1.0),
                1.5,
            ),
        };

        let box_rect = D2D_RECT_F {
            left: margin_dip,
            top: margin_dip,
            right: margin_dip + w_dip,
            bottom: margin_dip + h_dip,
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: box_rect,
            radiusX: radius_dip,
            radiusY: radius_dip,
        };

        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));

        if let Ok(bg_brush) = rt.CreateSolidColorBrush(&bg, None) {
            rt.FillRoundedRectangle(&rounded, &bg_brush.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(bd_brush) = rt.CreateSolidColorBrush(&bd, None) {
            rt.DrawRoundedRectangle(
                &rounded,
                &bd_brush.cast::<ID2D1Brush>().unwrap(),
                border_w,
                None,
            );
        }
        if let Ok(fg_brush) = rt.CreateSolidColorBrush(&fg, None) {
            let text_rc = D2D_RECT_F {
                left: box_rect.left + pad_x_dip,
                top: box_rect.top + pad_y_dip,
                right: box_rect.right - pad_x_dip,
                bottom: box_rect.bottom - pad_y_dip,
            };
            rt.DrawText(
                &wide_text,
                &host.fmt,
                &text_rc,
                &fg_brush.cast::<ID2D1Brush>().unwrap(),
                Default::default(),
                Default::default(),
            );
        }
        rt.EndDraw(None, None).is_ok()
    })();

    let ok = if rendered {
        let x_raw = if req.screen_x != i32::MIN {
            req.screen_x
        } else {
            req.anchor_center_x - total_w_px / 2
        };
        let x = x_raw.clamp(req.min_screen_x, (req.max_screen_x - total_w_px).max(req.min_screen_x));
        let y = req.screen_y - total_h_px;
        let dst = POINT { x, y };
        let sz = SIZE {
            cx: total_w_px,
            cy: total_h_px,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let upd = UpdateLayeredWindow(
            host.hwnd,
            HDC::default(),
            Some(&dst),
            Some(&sz),
            mem_dc,
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        if upd.is_ok() {
            let _ = SetWindowPos(
                host.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            true
        } else {
            false
        }
    } else {
        false
    };

    SelectObject(mem_dc, old_obj);
    let _ = DeleteObject(hbmp);
    let _ = DeleteDC(mem_dc);
    ok
}
