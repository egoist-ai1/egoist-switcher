//! Минималистичное всплывающее меню Egoist Switcher (тёмный графит, лайм, метки приводки Egoist Grid).

use crate::ui::d2d::{D2DContext, Surface, TextAlign, Weight};
use crate::ui::theme::{
    BG_CHIP, BG_HOVER, BG_SURFACE, DIVIDER, GRID_INK, LIME, LIME_SOFT, RED, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{apply_win11_card_chrome, monitor_work_area};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use switcher_core::{clamp_popup_rect, RectI, SizeI, SwitcherConfig};
use switcher_win::HookStatus;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, EndPaint, InvalidateRect, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW,
    IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassExW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, CREATESTRUCTW, GWLP_USERDATA, HWND_TOPMOST,
    IDC_ARROW, SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE, WM_ACTIVATE, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WNDCLASSEXW, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows_numerics::Vector2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlyoutAction {
    ToggleEnabled,
    CycleAutoMode,
    CycleHotkey,
    ToggleBackspaceUndo,
    ToggleFullscreenPause,
    IgnoreWord(String),
    ToggleAutostart,
    Quit,
}

#[derive(Debug, Clone)]
struct HitZone {
    rect: D2D_RECT_F,
    action: FlyoutAction,
}

struct FlyoutState {
    d2d: Rc<D2DContext>,
    notify_hwnd: HWND,
    action_msg: u32,
    config: SwitcherConfig,
    status: HookStatus,
    autostart_on: bool,
    dpi: u32,
    hover_idx: Option<usize>,
    zones: Vec<HitZone>,
    last_closed_at: Option<Instant>,
    pending_actions: Vec<FlyoutAction>,
}

pub struct FlyoutWindow {
    hwnd: HWND,
    state: Box<RefCell<FlyoutState>>,
}

impl FlyoutWindow {
    pub fn new(
        d2d: Rc<D2DContext>,
        notify_hwnd: HWND,
        action_msg: u32,
        dpi: u32,
    ) -> windows::core::Result<Self> {
        let hinst = unsafe { GetModuleHandleW(None)? };
        let class_name = w!("EgoistSwitcher_Flyout");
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

        let mut state = Box::new(RefCell::new(FlyoutState {
            d2d,
            notify_hwnd,
            action_msg,
            config: SwitcherConfig::default(),
            status: HookStatus::default(),
            autostart_on: false,
            dpi: dpi.max(96),
            hover_idx: None,
            zones: Vec::new(),
            last_closed_at: None,
            pending_actions: Vec::new(),
        }));

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name,
                w!("Egoist Switcher"),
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
        apply_win11_card_chrome(hwnd);
        Ok(Self { hwnd, state })
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    pub fn just_closed(&self) -> bool {
        self.state
            .borrow()
            .last_closed_at
            .is_some_and(|t| t.elapsed().as_millis() < 240)
    }

    pub fn show(
        &self,
        anchor: RectI,
        config: &SwitcherConfig,
        status: &HookStatus,
        autostart_on: bool,
        dpi: u32,
    ) {
        let (w_px, h_px) = {
            let mut st = self.state.borrow_mut();
            st.config = config.clone();
            st.status = status.clone();
            st.autostart_on = autostart_on;
            st.dpi = dpi.max(96);
            st.hover_idx = None;
            (px(296.0, st.dpi).round() as i32, px(262.0, st.dpi).round() as i32)
        };
        let work = monitor_work_area(anchor);
        let margin = (12 * dpi as i32) / 96;
        let r = clamp_popup_rect(anchor, SizeI { width: w_px, height: h_px }, work, margin);

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(self.hwnd);
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn update_data(&self, config: &SwitcherConfig, status: &HookStatus, autostart_on: bool) {
        if !self.is_visible() {
            return;
        }
        {
            let mut st = self.state.borrow_mut();
            st.config = config.clone();
            st.status = status.clone();
            st.autostart_on = autostart_on;
        }
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.state.borrow_mut().last_closed_at = Some(Instant::now());
    }

    pub fn take_actions(&self) -> Vec<FlyoutAction> {
        std::mem::take(&mut self.state.borrow_mut().pending_actions)
    }
}

impl Drop for FlyoutWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn px(v: f32, dpi: u32) -> f32 {
    v * (dpi as f32 / 96.0)
}

fn contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn paint_flyout(hwnd: HWND, st: &mut FlyoutState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut cr = windows::Win32::Foundation::RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut cr) };
    let w = (cr.right - cr.left).max(1);
    let h = (cr.bottom - cr.top).max(1);
    let dpi = st.dpi;
    st.zones.clear();

    if let Ok(surf) = Surface::new_opaque(&st.d2d, w, h) {
        surf.begin(BG_SURFACE);
        surf.draw_corner_reg_marks(px(6.0, dpi), px(2.5, dpi), GRID_INK);

        let pad_x = px(14.0, dpi);
        let pad_y = px(12.0, dpi);
        let ui = st.d2d.ui_font();

        let fmt_title = st.d2d.text_format(ui, px(12.5, dpi), Weight::SemiBold, TextAlign::Left).ok();
        let fmt_pill = st.d2d.text_format(ui, px(11.0, dpi), Weight::Medium, TextAlign::Center).ok();
        let fmt_row_lbl = st.d2d.text_format(ui, px(12.0, dpi), Weight::Regular, TextAlign::Left).ok();
        let fmt_row_val = st.d2d.text_format(ui, px(11.5, dpi), Weight::SemiBold, TextAlign::Right).ok();
        let fmt_muted = st.d2d.text_format(ui, px(10.5, dpi), Weight::Regular, TextAlign::Left).ok();
        let fmt_btn = st.d2d.text_format(ui, px(11.0, dpi), Weight::Medium, TextAlign::Center).ok();

        // Шапка
        let header_h = px(26.0, dpi);
        if let Some(ref ft) = fmt_title {
            surf.draw_text(
                "Egoist Switcher",
                ft,
                D2D_RECT_F {
                    left: pad_x,
                    top: pad_y,
                    right: w as f32 - px(112.0, dpi),
                    bottom: pad_y + header_h,
                },
                TEXT_PRIMARY,
            );
        }

        let active = st.config.enabled && st.status.hook_active;
        let pill_rect = D2D_RECT_F {
            left: w as f32 - pad_x - px(84.0, dpi),
            top: pad_y + px(2.0, dpi),
            right: w as f32 - pad_x,
            bottom: pad_y + px(24.0, dpi),
        };
        let pill_idx = st.zones.len();
        st.zones.push(HitZone { rect: pill_rect, action: FlyoutAction::ToggleEnabled });
        let pill_bg = if st.hover_idx == Some(pill_idx) {
            BG_HOVER
        } else if active {
            LIME_SOFT
        } else {
            BG_CHIP
        };
        surf.fill_rounded_rect(pill_rect, px(11.0, dpi), pill_bg);
        surf.fill_ellipse(
            Vector2 { X: pill_rect.left + px(11.0, dpi), Y: (pill_rect.top + pill_rect.bottom) * 0.5 },
            px(2.5, dpi),
            px(2.5, dpi),
            if active { LIME } else { TEXT_MUTED },
        );
        if let Some(ref fp) = fmt_pill {
            surf.draw_text(
                if active { "Активен" } else { "Пауза" },
                fp,
                D2D_RECT_F {
                    left: pill_rect.left + px(12.0, dpi),
                    top: pill_rect.top,
                    right: pill_rect.right - px(4.0, dpi),
                    bottom: pill_rect.bottom,
                },
                if active { LIME } else { TEXT_SECONDARY },
            );
        }

        let div1 = (pad_y + header_h + px(6.0, dpi)).round();
        surf.fill_rect(
            D2D_RECT_F { left: pad_x, top: div1, right: w as f32 - pad_x, bottom: div1 + 1.0 },
            DIVIDER,
        );

        // Информационная строка последнего исправления или статуса словаря
        let info_top = div1 + px(8.0, dpi);
        let info_h = px(28.0, dpi);
        if let Some((ref orig, ref repl)) = st.status.last_summary {
            let ign_btn = D2D_RECT_F {
                left: w as f32 - pad_x - px(74.0, dpi),
                top: info_top + px(2.0, dpi),
                right: w as f32 - pad_x,
                bottom: info_top + info_h - px(2.0, dpi),
            };
            if let Some(ref fm) = fmt_row_lbl {
                surf.draw_text(
                    &format!("{orig} → {repl}"),
                    fm,
                    D2D_RECT_F {
                        left: pad_x,
                        top: info_top,
                        right: ign_btn.left - px(8.0, dpi),
                        bottom: info_top + info_h,
                    },
                    TEXT_PRIMARY,
                );
            }
            let ign_idx = st.zones.len();
            st.zones.push(HitZone { rect: ign_btn, action: FlyoutAction::IgnoreWord(orig.clone()) });
            let hov = st.hover_idx == Some(ign_idx);
            surf.fill_rounded_rect(ign_btn, px(6.0, dpi), if hov { BG_HOVER } else { BG_CHIP });
            if let Some(ref fp) = fmt_pill {
                surf.draw_text("Игнор", fp, ign_btn, if hov { LIME } else { TEXT_SECONDARY });
            }
        } else {
            let spell_tag = match (st.status.spell_en, st.status.spell_ru) {
                (true, true) => "Словари Windows en-US + ru-RU",
                (true, false) | (false, true) => "Частичный словарь Windows",
                (false, false) => "Встроенный словарь",
            };
            if let Some(ref fm) = fmt_muted {
                surf.draw_text(
                    &format!("{spell_tag} · искл.: {}", st.config.ignored_words.len()),
                    fm,
                    D2D_RECT_F {
                        left: pad_x,
                        top: info_top,
                        right: w as f32 - pad_x,
                        bottom: info_top + info_h,
                    },
                    TEXT_MUTED,
                );
            }
        }

        let div2 = (info_top + info_h + px(6.0, dpi)).round();
        surf.fill_rect(
            D2D_RECT_F { left: pad_x, top: div2, right: w as f32 - pad_x, bottom: div2 + 1.0 },
            DIVIDER,
        );

        // 4 строки настроек в 1 клик
        let mut y = div2 + px(6.0, dpi);
        let row_h = px(31.0, dpi);
        let rows = [
            ("Режим", st.config.auto_mode.label_ru(), true, FlyoutAction::CycleAutoMode),
            ("Клавиша", st.config.hotkey_mode.label_ru(), false, FlyoutAction::CycleHotkey),
            (
                "Откат по Backspace",
                if st.config.backspace_undo { "Вкл" } else { "Выкл" },
                st.config.backspace_undo,
                FlyoutAction::ToggleBackspaceUndo,
            ),
            (
                "Пауза в играх",
                if st.config.pause_in_fullscreen { "Вкл" } else { "Выкл" },
                st.config.pause_in_fullscreen,
                FlyoutAction::ToggleFullscreenPause,
            ),
        ];

        for (lbl, val, accent_val, act) in rows {
            let row_rect = D2D_RECT_F {
                left: pad_x - px(4.0, dpi),
                top: y,
                right: w as f32 - pad_x + px(4.0, dpi),
                bottom: y + row_h,
            };
            let r_idx = st.zones.len();
            st.zones.push(HitZone { rect: row_rect, action: act });
            if st.hover_idx == Some(r_idx) {
                surf.fill_rounded_rect(row_rect, px(6.0, dpi), BG_HOVER);
            }
            if let Some(ref fl) = fmt_row_lbl {
                surf.draw_text(
                    lbl,
                    fl,
                    D2D_RECT_F { left: pad_x, top: y, right: pad_x + px(136.0, dpi), bottom: y + row_h },
                    TEXT_SECONDARY,
                );
            }
            if let Some(ref fv) = fmt_row_val {
                surf.draw_text(
                    val,
                    fv,
                    D2D_RECT_F { left: pad_x + px(130.0, dpi), top: y, right: w as f32 - pad_x, bottom: y + row_h },
                    if accent_val { LIME } else { TEXT_PRIMARY },
                );
            }
            y += row_h + px(2.0, dpi);
        }

        // Нижняя строка
        let footer_div = (h as f32 - pad_y - px(34.0, dpi)).round();
        surf.fill_rect(
            D2D_RECT_F { left: pad_x, top: footer_div, right: w as f32 - pad_x, bottom: footer_div + 1.0 },
            DIVIDER,
        );

        let btn_top = footer_div + px(6.0, dpi);
        let btn_h = px(28.0, dpi);
        let inner_w = w as f32 - pad_x * 2.0;
        let gap = px(8.0, dpi);
        let auto_w = (inner_w - gap) * 0.62;
        let quit_w = inner_w - gap - auto_w;

        let auto_rect = D2D_RECT_F { left: pad_x, top: btn_top, right: pad_x + auto_w, bottom: btn_top + btn_h };
        let auto_idx = st.zones.len();
        st.zones.push(HitZone { rect: auto_rect, action: FlyoutAction::ToggleAutostart });
        let auto_hov = st.hover_idx == Some(auto_idx);
        if auto_hov || st.autostart_on {
            surf.fill_rounded_rect(auto_rect, px(6.0, dpi), if auto_hov { BG_HOVER } else { LIME_SOFT });
        }
        if st.autostart_on {
            surf.fill_ellipse(
                Vector2 { X: auto_rect.left + px(14.0, dpi), Y: btn_top + btn_h * 0.5 },
                px(2.5, dpi),
                px(2.5, dpi),
                LIME,
            );
        }
        if let Some(ref fb) = fmt_btn {
            surf.draw_text(
                "Автозапуск",
                fb,
                D2D_RECT_F {
                    left: if st.autostart_on { auto_rect.left + px(8.0, dpi) } else { auto_rect.left },
                    top: auto_rect.top,
                    right: auto_rect.right,
                    bottom: auto_rect.bottom,
                },
                if st.autostart_on { LIME } else { TEXT_SECONDARY },
            );
        }

        let quit_rect = D2D_RECT_F { left: auto_rect.right + gap, top: btn_top, right: auto_rect.right + gap + quit_w, bottom: btn_top + btn_h };
        let quit_idx = st.zones.len();
        st.zones.push(HitZone { rect: quit_rect, action: FlyoutAction::Quit });
        let quit_hov = st.hover_idx == Some(quit_idx);
        if quit_hov {
            surf.fill_rounded_rect(quit_rect, px(6.0, dpi), BG_HOVER);
        }
        if let Some(ref fb) = fmt_btn {
            surf.draw_text("Выход", fb, quit_rect, if quit_hov { RED } else { TEXT_SECONDARY });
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<FlyoutState>;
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
            if let Some(cell) = ptr.as_ref() {
                paint_flyout(hwnd, &mut cell.borrow_mut());
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_ACTIVATE => {
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let _ = ShowWindow(hwnd, SW_HIDE);
                if let Some(cell) = ptr.as_ref() {
                    cell.borrow_mut().last_closed_at = Some(Instant::now());
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wp.0 as u16 == VK_ESCAPE.0 {
                let _ = ShowWindow(hwnd, SW_HIDE);
                if let Some(cell) = ptr.as_ref() {
                    cell.borrow_mut().last_closed_at = Some(Instant::now());
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_MOUSEMOVE => {
            if let Some(cell) = ptr.as_ref() {
                let x = (lp.0 & 0xFFFF) as i16 as f32;
                let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
                let mut st = cell.borrow_mut();
                let found = st.zones.iter().position(|z| contains(z.rect, x, y));
                if found != st.hover_idx {
                    st.hover_idx = found;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Some(cell) = ptr.as_ref() {
                let mut st = cell.borrow_mut();
                if st.hover_idx.take().is_some() {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(cell) = ptr.as_ref() {
                let x = (lp.0 & 0xFFFF) as i16 as f32;
                let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
                let (notify, msg_id, act) = {
                    let mut st = cell.borrow_mut();
                    let found = st.zones.iter().find(|z| contains(z.rect, x, y)).map(|z| z.action.clone());
                    if let Some(ref a) = found {
                        st.pending_actions.push(a.clone());
                    }
                    (st.notify_hwnd, st.action_msg, found)
                };
                if let Some(a) = act {
                    if matches!(a, FlyoutAction::Quit) {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    let _ = PostMessageW(Some(notify), msg_id, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::contains;
    use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

    #[test]
    fn hit_zone_bounds_check() {
        let r = D2D_RECT_F { left: 10.0, top: 20.0, right: 50.0, bottom: 40.0 };
        assert!(contains(r, 10.0, 20.0));
        assert!(contains(r, 30.0, 30.0));
        assert!(!contains(r, 9.9, 30.0));
        assert!(!contains(r, 30.0, 40.1));
    }
}
