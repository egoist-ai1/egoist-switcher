//! Тёмное стеклянное меню Egoist Switcher в стиле Egoist DS (Lagom),
//! визуально и типографически унифицированное с Egoist Display и Egoist Battery.

use crate::ui::d2d::{D2DContext, Surface, TextAlign, Weight};
use crate::ui::theme::{
    BG_GLASS_TINT, BG_HOVER, BG_SURFACE, DIVIDER, LINE, LINE_STRONG, RED, RED_SOFT, SUCCESS,
    SURFACE_2, SURFACE_3, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{apply_win11_card_chrome, monitor_work_area, trim_working_set};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use switcher_core::{clamp_popup_rect, format_replacements_ru, RectI, SizeI, SwitcherConfig};
use switcher_win::HookStatus;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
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
    acrylic: bool,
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
            acrylic: false,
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
        state.borrow_mut().acrylic = apply_win11_card_chrome(hwnd);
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
            (px(320.0, st.dpi).round() as i32, px(280.0, st.dpi).round() as i32)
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
        trim_working_set();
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

fn inset_rect(r: D2D_RECT_F, d: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left + d,
        top: r.top + d,
        right: r.right - d,
        bottom: r.bottom - d,
    }
}

/// Рисует кнопку/чип Lagom с ровной 1px внутренней обводкой без выхода за границы.
fn draw_outlined_surface(
    surf: &Surface,
    rect: D2D_RECT_F,
    radius: f32,
    fill: D2D1_COLOR_F,
    border: Option<D2D1_COLOR_F>,
) {
    surf.fill_rounded_rect(rect, radius, fill);
    if let Some(stroke) = border {
        surf.stroke_rounded_rect(inset_rect(rect, 0.5), (radius - 0.5).max(1.0), stroke, 1.0);
    }
}

struct DotLabel<'a> {
    text: &'a str,
    fmt: &'a IDWriteTextFormat,
    text_color: D2D1_COLOR_F,
    dot_color: Option<D2D1_COLOR_F>,
}

/// Рисует по центру кнопки аккуратную связку `● Текст` (или только `Текст`).
fn draw_centered_dot_label(
    d2d: &D2DContext,
    surf: &Surface,
    rect: D2D_RECT_F,
    label: DotLabel<'_>,
    dpi: u32,
) {
    let Some(dot) = label.dot_color else {
        surf.draw_text_tabular(d2d, label.text, label.fmt, rect, label.text_color);
        return;
    };
    let dot_r = px(2.5, dpi);
    let dot_d = dot_r * 2.0;
    let gap = px(6.0, dpi);
    let pad = px(6.0, dpi);
    let avail_w = (rect.right - rect.left - pad * 2.0).max(1.0);
    let (tw, _) = d2d.measure_text_tabular(label.text, label.fmt);
    let text_w = tw.ceil().min((avail_w - dot_d - gap).max(1.0));
    let group_w = dot_d + gap + text_w;
    let start_x = rect.left + pad + ((avail_w - group_w) * 0.5).max(0.0);
    let cy = (rect.top + rect.bottom) * 0.5;

    surf.fill_ellipse(
        Vector2 {
            X: start_x + dot_r,
            Y: cy,
        },
        dot_r,
        dot_r,
        dot,
    );
    let text_left = start_x + dot_d + gap;
    let text_right = (text_left + text_w + 2.0)
        .min(rect.right - px(2.0, dpi))
        .max(text_left + 1.0);
    surf.draw_text_tabular(
        d2d,
        label.text,
        label.fmt,
        D2D_RECT_F {
            left: text_left,
            top: rect.top,
            right: text_right,
            bottom: rect.bottom,
        },
        label.text_color,
    );
}

fn paint_divider(surf: &Surface, pad_x: f32, w: i32, y: f32) {
    let yy = y.round();
    surf.fill_rect(
        D2D_RECT_F {
            left: pad_x,
            top: yy,
            right: w as f32 - pad_x,
            bottom: yy + 1.0,
        },
        DIVIDER,
    );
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

    let surf_res = if st.acrylic {
        Surface::new_transparent(&st.d2d, w, h)
    } else {
        Surface::new_opaque(&st.d2d, w, h)
    };
    if let Ok(surf) = surf_res {
        surf.begin(if st.acrylic { BG_GLASS_TINT } else { BG_SURFACE });

        let pad_x = px(16.0, dpi);
        let pad_y = px(14.0, dpi);
        let disp = st.d2d.display_font();
        let ui = st.d2d.ui_font();

        let fmt_title = st.d2d.text_format(disp, px(14.5, dpi), Weight::SemiBold, TextAlign::Left).ok();
        let fmt_count = st.d2d.text_format(ui, px(12.0, dpi), Weight::Regular, TextAlign::Right).ok();
        let fmt_row_lbl = st.d2d.text_format(ui, px(13.0, dpi), Weight::Regular, TextAlign::Left).ok();
        let fmt_row_val = st.d2d.text_format(ui, px(12.5, dpi), Weight::Medium, TextAlign::Right).ok();
        let fmt_muted = st.d2d.text_format(ui, px(11.5, dpi), Weight::Regular, TextAlign::Left).ok();
        let fmt_btn = st.d2d.text_format(ui, px(12.0, dpi), Weight::Medium, TextAlign::Center).ok();

        // Шапка (единая геометрия и типографика с Egoist Display и Battery)
        let header_h = px(28.0, dpi);
        if let Some(ref ft) = fmt_title {
            surf.draw_text(
                "Egoist Switcher",
                ft,
                D2D_RECT_F {
                    left: pad_x,
                    top: pad_y,
                    right: pad_x + px(154.0, dpi),
                    bottom: pad_y + header_h,
                },
                TEXT_PRIMARY,
            );
        }
        if let Some(ref fc) = fmt_count {
            let count_txt = format_replacements_ru(st.status.replacements_count);
            surf.draw_text_tabular(
                &st.d2d,
                &count_txt,
                fc,
                D2D_RECT_F {
                    left: pad_x + px(150.0, dpi),
                    top: pad_y,
                    right: w as f32 - pad_x,
                    bottom: pad_y + header_h,
                },
                TEXT_MUTED,
            );
        }

        let div1 = pad_y + header_h + px(4.0, dpi);
        paint_divider(&surf, pad_x, w, div1);

        // Компактная строка последнего исправления или статуса словаря
        let info_top = div1 + px(6.0, dpi);
        let info_h = px(26.0, dpi);
        if let Some((ref orig, ref repl)) = st.status.last_summary {
            let ign_btn = D2D_RECT_F {
                left: w as f32 - pad_x - px(64.0, dpi),
                top: info_top + px(1.0, dpi),
                right: w as f32 - pad_x,
                bottom: info_top + info_h - px(1.0, dpi),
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
            st.zones.push(HitZone {
                rect: ign_btn,
                action: FlyoutAction::IgnoreWord(orig.clone()),
            });
            let hov = st.hover_idx == Some(ign_idx);
            draw_outlined_surface(
                &surf,
                ign_btn,
                px(6.0, dpi),
                if hov { SURFACE_3 } else { SURFACE_2 },
                Some(if hov { LINE_STRONG } else { LINE }),
            );
            if let Some(ref fb) = fmt_btn {
                surf.draw_text(
                    "Игнор",
                    fb,
                    ign_btn,
                    if hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
                );
            }
        } else {
            let spell_tag = match (st.status.spell_en, st.status.spell_ru) {
                (true, true) => "Словари Windows en-US · ru-RU",
                (true, false) | (false, true) => "Частичный словарь Windows",
                (false, false) => "Встроенный словарь",
            };
            if let Some(ref fm) = fmt_muted {
                surf.draw_text_tabular(
                    &st.d2d,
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

        let div2 = info_top + info_h + px(6.0, dpi);
        paint_divider(&surf, pad_x, w, div2);

        // 4 строки настроек в 1 клик (спокойный контраст + семантическая точка активности)
        let mut y = div2 + px(8.0, dpi);
        let row_h = px(30.0, dpi);
        let rows = [
            ("Режим", st.config.auto_mode.label_ru(), None, FlyoutAction::CycleAutoMode),
            ("Клавиша", st.config.hotkey_mode.label_ru(), None, FlyoutAction::CycleHotkey),
            (
                "Откат по Backspace",
                if st.config.backspace_undo { "Вкл" } else { "Выкл" },
                Some(st.config.backspace_undo),
                FlyoutAction::ToggleBackspaceUndo,
            ),
            (
                "Пауза в играх",
                if st.config.pause_in_fullscreen { "Вкл" } else { "Выкл" },
                Some(st.config.pause_in_fullscreen),
                FlyoutAction::ToggleFullscreenPause,
            ),
        ];

        for (lbl, val, toggle_on, act) in rows {
            let row_rect = D2D_RECT_F {
                left: pad_x - px(6.0, dpi),
                top: y,
                right: w as f32 - pad_x + px(6.0, dpi),
                bottom: y + row_h,
            };
            let r_idx = st.zones.len();
            st.zones.push(HitZone { rect: row_rect, action: act });
            let row_hov = st.hover_idx == Some(r_idx);
            if row_hov {
                surf.fill_rounded_rect(row_rect, px(8.0, dpi), BG_HOVER);
            }
            if let Some(ref fl) = fmt_row_lbl {
                surf.draw_text(
                    lbl,
                    fl,
                    D2D_RECT_F {
                        left: pad_x,
                        top: y,
                        right: pad_x + px(142.0, dpi),
                        bottom: y + row_h,
                    },
                    if row_hov { TEXT_PRIMARY } else { TEXT_SECONDARY },
                );
            }
            let val_col = match toggle_on {
                Some(false) => TEXT_MUTED,
                _ => TEXT_PRIMARY,
            };
            if let Some(ref fv) = fmt_row_val {
                if toggle_on == Some(true) {
                    let (vw, _) = st.d2d.measure_text_tabular(val, fv);
                    let dot_r = px(2.5, dpi);
                    surf.fill_ellipse(
                        Vector2 {
                            X: w as f32 - pad_x - vw.ceil() - px(6.0, dpi) - dot_r,
                            Y: y + row_h * 0.5,
                        },
                        dot_r,
                        dot_r,
                        SUCCESS,
                    );
                }
                surf.draw_text_tabular(
                    &st.d2d,
                    val,
                    fv,
                    D2D_RECT_F {
                        left: pad_x + px(136.0, dpi),
                        top: y,
                        right: w as f32 - pad_x,
                        bottom: y + row_h,
                    },
                    val_col,
                );
            }
            y += row_h + px(2.0, dpi);
        }

        // Нижняя 3-кнопочная строка действий (1-в-1 с Egoist Display и Egoist Battery)
        let btn_h = px(30.0, dpi);
        let footer_div = (h as f32 - pad_y - btn_h - px(7.0, dpi)).round();
        paint_divider(&surf, pad_x, w, footer_div);

        let btn_top = footer_div + px(7.0, dpi);
        let inner_w = w as f32 - pad_x * 2.0;
        let btn_gap = px(6.0, dpi);
        let w_power = (inner_w - btn_gap * 2.0) * 0.34;
        let w_auto = (inner_w - btn_gap * 2.0) * 0.40;
        let w_quit = inner_w - btn_gap * 2.0 - w_power - w_auto;
        let quit_left = pad_x + w_power + btn_gap + w_auto + btn_gap;

        let active = st.config.enabled && st.status.hook_active;
        let buttons = [
            (
                D2D_RECT_F {
                    left: pad_x,
                    top: btn_top,
                    right: pad_x + w_power,
                    bottom: btn_top + btn_h,
                },
                if active { "Активен" } else { "Пауза" },
                active,
                FlyoutAction::ToggleEnabled,
                false,
            ),
            (
                D2D_RECT_F {
                    left: pad_x + w_power + btn_gap,
                    top: btn_top,
                    right: pad_x + w_power + btn_gap + w_auto,
                    bottom: btn_top + btn_h,
                },
                "Автозапуск",
                st.autostart_on,
                FlyoutAction::ToggleAutostart,
                false,
            ),
            (
                D2D_RECT_F {
                    left: quit_left,
                    top: btn_top,
                    right: quit_left + w_quit,
                    bottom: btn_top + btn_h,
                },
                "Выход",
                false,
                FlyoutAction::Quit,
                true,
            ),
        ];

        for (rect, label, pill_active, act, is_quit) in buttons {
            let b_idx = st.zones.len();
            st.zones.push(HitZone { rect, action: act });
            let hovered = st.hover_idx == Some(b_idx);
            if is_quit {
                if hovered {
                    surf.fill_rounded_rect(rect, px(8.0, dpi), RED_SOFT);
                }
            } else if pill_active {
                let fill = if hovered { SURFACE_3 } else { SURFACE_2 };
                let border = if hovered { LINE_STRONG } else { LINE };
                draw_outlined_surface(&surf, rect, px(8.0, dpi), fill, Some(border));
            } else if hovered {
                surf.fill_rounded_rect(rect, px(8.0, dpi), BG_HOVER);
            }

            let txt_col = if is_quit {
                if hovered { RED } else { TEXT_MUTED }
            } else if pill_active || hovered {
                TEXT_PRIMARY
            } else {
                TEXT_MUTED
            };
            if let Some(ref fb) = fmt_btn {
                draw_centered_dot_label(
                    &st.d2d,
                    &surf,
                    rect,
                    DotLabel {
                        text: label,
                        fmt: fb,
                        text_color: txt_col,
                        dot_color: pill_active.then_some(SUCCESS),
                    },
                    dpi,
                );
            }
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
                trim_working_set();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wp.0 as u16 == VK_ESCAPE.0 {
                let _ = ShowWindow(hwnd, SW_HIDE);
                if let Some(cell) = ptr.as_ref() {
                    cell.borrow_mut().last_closed_at = Some(Instant::now());
                }
                trim_working_set();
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
        let r = D2D_RECT_F {
            left: 10.0,
            top: 20.0,
            right: 50.0,
            bottom: 40.0,
        };
        assert!(contains(r, 10.0, 20.0));
        assert!(contains(r, 30.0, 30.0));
        assert!(!contains(r, 9.9, 30.0));
        assert!(!contains(r, 30.0, 40.1));
    }
}
