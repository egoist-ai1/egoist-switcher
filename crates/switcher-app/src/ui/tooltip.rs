//! Компактная тёмная всплывающая подсказка Egoist Switcher в стиле Egoist DS (Lagom).

use crate::ui::d2d::{D2DContext, Surface, TextAlign, Weight};
use crate::ui::theme::{BG_GLASS_TINT, BG_SURFACE, TEXT_MUTED, TEXT_PRIMARY};
use crate::ui::{apply_win11_card_chrome, monitor_work_area};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use switcher_core::{clamp_popup_rect, format_replacements_ru, RectI, SizeI, SwitcherConfig};
use switcher_win::HookStatus;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, EndPaint, InvalidateRect, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, GetClientRect, GetWindowLongPtrW,
    GetWindowRect, IsWindowVisible, LoadCursorW, RegisterClassExW, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, CREATESTRUCTW, GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND, WM_NCCREATE, WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

struct TooltipState {
    d2d: Rc<D2DContext>,
    config: SwitcherConfig,
    status: HookStatus,
    dpi: u32,
    acrylic: bool,
}

pub struct TooltipWindow {
    hwnd: HWND,
    state: Box<RefCell<TooltipState>>,
}

impl TooltipWindow {
    pub fn new(d2d: Rc<D2DContext>, dpi: u32) -> windows::core::Result<Self> {
        let hinst = unsafe { GetModuleHandleW(None)? };
        let class_name = w!("EgoistSwitcher_Tooltip");
        static REGISTERED: AtomicBool = AtomicBool::new(false);
        if !REGISTERED.swap(true, Ordering::SeqCst) {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
                lpszClassName: class_name,
                ..Default::default()
            };
            unsafe { RegisterClassExW(&wc) };
        }

        let mut state = Box::new(RefCell::new(TooltipState {
            d2d,
            config: SwitcherConfig::default(),
            status: HookStatus::default(),
            dpi: dpi.max(96),
            acrylic: false,
        }));

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class_name,
                w!(""),
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                Some(hinst.into()),
                Some(std::ptr::from_mut(&mut *state).cast::<c_void>()),
            )
        }?;
        state.borrow_mut().acrylic = apply_win11_card_chrome(hwnd);
        Ok(Self { hwnd, state })
    }

    pub fn show(&self, anchor: RectI, config: &SwitcherConfig, status: &HookStatus, dpi: u32) {
        let (w_px, h_px) = {
            let mut st = self.state.borrow_mut();
            st.config = config.clone();
            st.status = status.clone();
            st.dpi = dpi.max(96);
            (px(284.0, st.dpi).round() as i32, px(60.0, st.dpi).round() as i32)
        };
        let eff_anchor = lift_above_tray_overflow(anchor);
        let work = monitor_work_area(eff_anchor);
        let margin = (16 * dpi as i32) / 96;
        let rect = clamp_popup_rect(eff_anchor, SizeI { width: w_px, height: h_px }, work, margin);

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for TooltipWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn px(v: f32, dpi: u32) -> f32 {
    v * (dpi as f32 / 96.0)
}

/// Если значок находится внутри окна скрытых значков Windows 11 (`Overflow`), поднимает верхнюю границу
/// якоря до верхнего края этой панели, чтобы подсказка не накладывалась на рамку и верхний ряд иконок.
fn lift_above_tray_overflow(anchor: RectI) -> RectI {
    let Ok(ov) = (unsafe { FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None) }) else {
        return anchor;
    };
    if ov.0.is_null() || !unsafe { IsWindowVisible(ov) }.as_bool() {
        return anchor;
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(ov, &mut r) }.is_err() {
        return anchor;
    }
    let cx = anchor.left + (anchor.right - anchor.left) / 2;
    let cy = anchor.top + (anchor.bottom - anchor.top) / 2;
    if cx >= r.left && cx <= r.right && cy >= r.top && cy <= r.bottom {
        RectI {
            top: r.top.min(anchor.top),
            ..anchor
        }
    } else {
        anchor
    }
}

fn paint_tooltip(hwnd: HWND, st: &TooltipState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut cr = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut cr) };
    let w = (cr.right - cr.left).max(1);
    let h = (cr.bottom - cr.top).max(1);
    let dpi = st.dpi;

    let surf_res = if st.acrylic {
        Surface::new_transparent(&st.d2d, w, h)
    } else {
        Surface::new_opaque(&st.d2d, w, h)
    };
    if let Ok(surf) = surf_res {
        surf.begin(if st.acrylic { BG_GLASS_TINT } else { BG_SURFACE });
        let pad_x = px(14.0, dpi);
        let pad_y = px(12.0, dpi);
        let ui = st.d2d.ui_font();
        let fmt_name = st.d2d.text_format(ui, px(13.0, dpi), Weight::Medium, TextAlign::Left).ok();
        let fmt_val = st.d2d.text_format(ui, px(12.5, dpi), Weight::SemiBold, TextAlign::Right).ok();
        let fmt_sub = st.d2d.text_format(ui, px(11.5, dpi), Weight::Regular, TextAlign::Left).ok();

        let active = st.config.enabled && st.status.hook_active;
        let icon_sz = px(15.0, dpi);
        let icon_rect = D2D_RECT_F {
            left: pad_x,
            top: pad_y + px(2.5, dpi),
            right: pad_x + icon_sz,
            bottom: pad_y + px(2.5, dpi) + icon_sz,
        };
        surf.draw_switch_icon(
            icon_rect,
            if active { TEXT_PRIMARY } else { TEXT_MUTED },
            px(1.5, dpi),
            !active,
        );

        let right_w = px(82.0, dpi);
        if let Some(ref fnm) = fmt_name {
            surf.draw_text(
                "Egoist Switcher",
                fnm,
                D2D_RECT_F {
                    left: icon_rect.right + px(9.0, dpi),
                    top: pad_y,
                    right: w as f32 - pad_x - right_w - px(6.0, dpi),
                    bottom: pad_y + px(20.0, dpi),
                },
                TEXT_PRIMARY,
            );
        }
        if let Some(ref fv) = fmt_val {
            let right_label = if active {
                format_replacements_ru(st.status.replacements_count)
            } else {
                "Пауза".to_string()
            };
            surf.draw_text_tabular(
                &st.d2d,
                &right_label,
                fv,
                D2D_RECT_F {
                    left: w as f32 - pad_x - right_w,
                    top: pad_y,
                    right: w as f32 - pad_x,
                    bottom: pad_y + px(20.0, dpi),
                },
                if active { TEXT_PRIMARY } else { TEXT_MUTED },
            );
        }
        if let Some(ref fs) = fmt_sub {
            let sub = format!(
                "{} · {}",
                st.config.auto_mode.label_ru(),
                st.config.hotkey_mode.label_ru()
            );
            surf.draw_text_tabular(
                &st.d2d,
                &sub,
                fs,
                D2D_RECT_F {
                    left: icon_rect.right + px(9.0, dpi),
                    top: pad_y + px(20.0, dpi),
                    right: w as f32 - pad_x,
                    bottom: pad_y + px(38.0, dpi),
                },
                TEXT_MUTED,
            );
        }

        surf.end();
        unsafe {
            let _ = BitBlt(hdc, 0, 0, w, h, Some(surf.hdc), 0, 0, SRCCOPY);
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let cs = lp.0 as *const CREATESTRUCTW;
            if !cs.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            }
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<TooltipState>;
            if let Some(cell) = ptr.as_ref() {
                paint_tooltip(hwnd, &cell.borrow());
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
