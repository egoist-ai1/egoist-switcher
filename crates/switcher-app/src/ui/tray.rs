//! Чистая монохромная векторная иконка трея (в стиле системного трея Windows 11 и Egoist Battery)
//! и обёртка `Shell_NotifyIconW` с `NIN_POPUPOPEN`.

use crate::ui::d2d::{D2DContext, Surface};
use crate::ui::theme::{
    rgba, taskbar_fg, taskbar_muted, BG_SURFACE, LINE_STRONG, TEXT_PRIMARY,
};
use switcher_core::RectI;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

const TRAY_UID: u32 = 1;

/// Рисует чистую векторную 32×32 иконку трея без рамки и подложки (монохромный контур как в Win11 и Egoist Battery).
pub fn build_tray_icon(d2d: &D2DContext, active: bool, light_taskbar: bool) -> Option<HICON> {
    let surf = Surface::new_transparent(d2d, 32, 32).ok()?;
    surf.begin(rgba(0, 0, 0, 0.0));

    let col = if active {
        taskbar_fg(light_taskbar)
    } else {
        taskbar_muted(light_taskbar)
    };
    surf.draw_switch_icon(
        D2D_RECT_F {
            left: 5.0,
            top: 5.0,
            right: 27.0,
            bottom: 27.0,
        },
        col,
        2.1,
        !active,
    );

    surf.end();
    surf.to_icon()
}

pub fn build_app_icon(d2d: &D2DContext) -> Option<HICON> {
    let surf = Surface::new_transparent(d2d, 64, 64).ok()?;
    surf.begin(rgba(0, 0, 0, 0.0));
    let outer = D2D_RECT_F {
        left: 4.0,
        top: 4.0,
        right: 60.0,
        bottom: 60.0,
    };
    surf.fill_rounded_rect(outer, 16.0, BG_SURFACE);
    surf.stroke_rounded_rect(outer, 16.0, LINE_STRONG, 2.0);
    surf.draw_switch_icon(
        D2D_RECT_F {
            left: 16.0,
            top: 16.0,
            right: 48.0,
            bottom: 48.0,
        },
        TEXT_PRIMARY,
        3.2,
        false,
    );
    surf.end();
    surf.to_icon()
}

pub struct TrayController {
    hwnd: HWND,
    callback_msg: u32,
    added: bool,
    current_icon: Option<HICON>,
    last_visual: Option<(bool, bool)>,
}

impl TrayController {
    pub fn new(hwnd: HWND, callback_msg: u32) -> Self {
        Self {
            hwnd,
            callback_msg,
            added: false,
            current_icon: None,
            last_visual: None,
        }
    }

    pub fn sync(&mut self, d2d: &D2DContext, active: bool, light_taskbar: bool) {
        if self.added && self.last_visual == Some((active, light_taskbar)) {
            return;
        }
        let new_icon = build_tray_icon(d2d, active, light_taskbar);
        // Без NIF_TIP: при NOTIFYICON_VERSION_4 с пустым szTip Windows 11 в окне скрытых значков (Overflow)
        // рисует пустой квадрат системного тултипа поверх нашего кастомного TooltipWindow (NIN_POPUPOPEN).
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE
                | if new_icon.is_some() {
                    NIF_ICON
                } else {
                    Default::default()
                },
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
            self.last_visual = Some((active, light_taskbar));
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
