//! Иконки трея и окна Egoist Switcher (графит + лайм) и обёртка `Shell_NotifyIconW` с `NIN_POPUPOPEN`.

use crate::ui::d2d::{D2DContext, Surface, TextAlign, Weight};
use crate::ui::theme::{rgb, rgba, ICON_BADGE_BG, LIME, TEXT_MUTED, TEXT_PRIMARY};
use switcher_core::RectI;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows_numerics::Vector2;

const TRAY_UID: u32 = 1;

/// Рисует иконку трея 32×32: графитовая капсула со встречными стрелками/паузой и лаймовой рамкой активности.
pub fn build_tray_icon(d2d: &D2DContext, active: bool) -> Option<HICON> {
    let surf = Surface::new_transparent(d2d, 32, 32).ok()?;
    surf.begin(rgba(0, 0, 0, 0.0));

    let border_col = if active { LIME } else { TEXT_MUTED };
    let outer = D2D_RECT_F {
        left: 2.0,
        top: 2.0,
        right: 30.0,
        bottom: 30.0,
    };
    surf.fill_rounded_rect(outer, 8.0, ICON_BADGE_BG);
    surf.stroke_rounded_rect(outer, 8.0, border_col, 2.0);

    if active {
        // Встречные стрелки ⇄ для чёткости на 32x32
        let fg = TEXT_PRIMARY;
        surf.draw_line(Vector2 { X: 8.5, Y: 12.0 }, Vector2 { X: 23.0, Y: 12.0 }, fg, 2.0);
        surf.draw_line(Vector2 { X: 19.5, Y: 8.5 }, Vector2 { X: 23.5, Y: 12.0 }, fg, 2.0);
        surf.draw_line(Vector2 { X: 19.5, Y: 15.5 }, Vector2 { X: 23.5, Y: 12.0 }, fg, 2.0);

        surf.draw_line(Vector2 { X: 9.0, Y: 20.0 }, Vector2 { X: 23.5, Y: 20.0 }, LIME, 2.0);
        surf.draw_line(Vector2 { X: 12.5, Y: 16.5 }, Vector2 { X: 8.5, Y: 20.0 }, LIME, 2.0);
        surf.draw_line(Vector2 { X: 12.5, Y: 23.5 }, Vector2 { X: 8.5, Y: 20.0 }, LIME, 2.0);
    } else {
        // Знак паузы ‖
        surf.fill_rounded_rect(
            D2D_RECT_F { left: 11.0, top: 9.5, right: 14.5, bottom: 22.5 },
            1.5,
            TEXT_MUTED,
        );
        surf.fill_rounded_rect(
            D2D_RECT_F { left: 17.5, top: 9.5, right: 21.0, bottom: 22.5 },
            1.5,
            TEXT_MUTED,
        );
    }

    surf.end();
    surf.to_icon()
}

pub fn build_app_icon(d2d: &D2DContext) -> Option<HICON> {
    let surf = Surface::new_transparent(d2d, 64, 64).ok()?;
    surf.begin(rgba(0, 0, 0, 0.0));
    let outer = D2D_RECT_F { left: 4.0, top: 4.0, right: 60.0, bottom: 60.0 };
    surf.fill_rounded_rect(outer, 16.0, rgb(17, 19, 24));
    surf.stroke_rounded_rect(outer, 16.0, rgba(184, 255, 44, 0.5), 2.5);
    if let Ok(fmt) = d2d.text_format(d2d.ui_font(), 24.0, Weight::Bold, TextAlign::Center) {
        surf.draw_text("⇄", &fmt, outer, LIME);
    }
    surf.end();
    surf.to_icon()
}

pub struct TrayController {
    hwnd: HWND,
    callback_msg: u32,
    added: bool,
    current_icon: Option<HICON>,
    last_active: Option<bool>,
}

impl TrayController {
    pub fn new(hwnd: HWND, callback_msg: u32) -> Self {
        Self {
            hwnd,
            callback_msg,
            added: false,
            current_icon: None,
            last_active: None,
        }
    }

    pub fn sync(&mut self, d2d: &D2DContext, active: bool) {
        if self.added && self.last_active == Some(active) {
            return;
        }
        let new_icon = build_tray_icon(d2d, active);
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_TIP | if new_icon.is_some() { NIF_ICON } else { Default::default() },
            uCallbackMessage: self.callback_msg,
            hIcon: new_icon.unwrap_or_default(),
            Anonymous: windows::Win32::UI::Shell::NOTIFYICONDATAW_0 {
                uVersion: NOTIFYICON_VERSION_4,
            },
            ..Default::default()
        };

        let ok = if self.added {
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) }.as_bool()
        } else {
            let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
            if added {
                let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &nid) };
                self.added = true;
            }
            added
        };

        if ok {
            self.last_active = Some(active);
            if let Some(old) = self.current_icon.take() {
                unsafe {
                    let _ = DestroyIcon(old);
                }
            }
            self.current_icon = new_icon;
        } else if let Some(ico) = new_icon {
            unsafe {
                let _ = DestroyIcon(ico);
            }
        }
    }

    pub fn icon_rect(&self) -> Option<RectI> {
        if !self.added {
            return None;
        }
        let nid = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            ..Default::default()
        };
        let r = unsafe { Shell_NotifyIconGetRect(&nid) }.ok()?;
        Some(RectI {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        })
    }

    pub fn remove(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_UID,
                ..Default::default()
            };
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
            self.added = false;
        }
        if let Some(old) = self.current_icon.take() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        self.remove();
    }
}
