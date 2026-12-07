#![windows_subsystem = "windows"]

mod ui;

use crate::ui::d2d::D2DContext;
use crate::ui::flyout::{FlyoutAction, FlyoutWindow};
use crate::ui::tooltip::TooltipWindow;
use crate::ui::tray::{build_app_icon, TrayController};
use std::cell::RefCell;
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use switcher_core::{AutoMode, DecisionEngine, RectI, SwitcherConfig};
use switcher_win::autostart;
use switcher_win::logging::{config_path, log_line};
use switcher_win::{EngineService, WindowsSpellOracle};
use windows::core::w;
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, SetConsoleOutputCP, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW, FindWindowW,
    GetCursorPos, GetMessageW, GetWindowLongPtrW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SendMessageW, SetWindowLongPtrW, TranslateMessage, CREATESTRUCTW,
    GWLP_USERDATA, HICON, ICON_BIG, ICON_SMALL, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
    WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONUP, WM_NCCREATE, WM_POWERBROADCAST, WM_RBUTTONUP,
    WM_SETICON, WM_SETTINGCHANGE, WNDCLASSEXW,
};

const WM_STATE_REFRESH: u32 = WM_APP + 1;
const WM_FLYOUT_ACTION: u32 = WM_APP + 2;
const WM_TRAY_CALLBACK: u32 = WM_APP + 3;

const NIN_SELECT: u32 = 0x0400;
const NIN_KEYSELECT: u32 = 0x0401;
const NIN_POPUPOPEN: u32 = 0x0406;
const NIN_POPUPCLOSE: u32 = 0x0407;

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
const HOST_CLASS_NAME: windows::core::PCWSTR = w!("EgoistSwitcher_Host");

fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn write_cli_line(text: &str) {
    let has_std = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) }
        .map(|h| !h.is_invalid() && !h.0.is_null())
        .unwrap_or(false);
    if has_std {
        println!("{text}");
        return;
    }
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_ok() {
            let _ = SetConsoleOutputCP(65001);
        }
    }
    if let Ok(mut con) = OpenOptions::new().write(true).open("CONOUT$") {
        let _ = writeln!(con, "{text}");
    }
}

fn run_cli(args: &[String]) -> i32 {
    match args.first().map(String::as_str).unwrap_or("") {
        "--help" | "-h" => {
            write_cli_line(&format!("Egoist Switcher v{}", env!("CARGO_PKG_VERSION")));
            write_cli_line("  --version         Показать версию");
            write_cli_line("  --check <слова>   Проверить автопереключение на тестовых словах");
            write_cli_line("  --quit            Завершить запущенный экземпляр");
            0
        }
        "--version" | "-v" => {
            write_cli_line(&format!("Egoist Switcher {}", env!("CARGO_PKG_VERSION")));
            0
        }
        "--quit" => {
            if let Ok(hwnd) = unsafe { FindWindowW(HOST_CLASS_NAME, None) } {
                if !hwnd.0.is_null() {
                    let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                    for _ in 0..40 {
                        std::thread::sleep(Duration::from_millis(50));
                        let alive = unsafe { FindWindowW(HOST_CLASS_NAME, None) }
                            .map(|h| !h.0.is_null())
                            .unwrap_or(false);
                        if !alive {
                            return 0;
                        }
                    }
                    return 1;
                }
            }
            0
        }
        "--check" => {
            let words = &args[1..];
            if words.is_empty() {
                write_cli_line("Укажите одно или несколько слов после --check");
                return 2;
            }
            let co_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            let oracle = WindowsSpellOracle::new();
            let cfg = SwitcherConfig::load_or_default(&config_path());
            let empty_sess = std::collections::BTreeSet::new();
            write_cli_line(&format!(
                "Словари Windows: en-US={}, ru-RU={}",
                oracle.has_system_en(),
                oracle.has_system_ru()
            ));
            for w in words {
                match DecisionEngine::decide(
                    w,
                    AutoMode::SmartBidirectional,
                    &cfg.ignored_words,
                    &empty_sess,
                    &oracle,
                ) {
                    Some(d) => write_cli_line(&format!("  {w} -> {} ({:?})", d.replacement, d.direction)),
                    None => write_cli_line(&format!("  {w} -> [оставить как есть]")),
                }
            }
            drop(oracle);
            if co_ok {
                unsafe { CoUninitialize() };
            }
            0
        }
        other => {
            write_cli_line(&format!("Неизвестный аргумент: {other}"));
            2
        }
    }
}

struct AppState {
    hwnd: HWND,
    d2d: Rc<D2DContext>,
    config: SwitcherConfig,
    tray: TrayController,
    tooltip: Option<TooltipWindow>,
    flyout: Option<FlyoutWindow>,
    engine: Option<EngineService>,
    app_icon: Option<HICON>,
    last_tray_toggle: Option<Instant>,
}

impl AppState {
    fn current_dpi(&self) -> u32 {
        let d = unsafe { GetDpiForWindow(self.hwnd) };
        if d == 0 { 96 } else { d }
    }

    fn tray_anchor(&self) -> RectI {
        if let Some(r) = self.tray.icon_rect() {
            return r;
        }
        let mut pt = POINT::default();
        let _ = unsafe { GetCursorPos(&mut pt) };
        RectI { left: pt.x - 16, top: pt.y - 20, right: pt.x + 16, bottom: pt.y + 12 }
    }

    fn sync_ui(&mut self) {
        let status = self
            .engine
            .as_ref()
            .map(EngineService::status)
            .unwrap_or_default();
        let active = self.config.enabled && status.hook_active;
        let light_taskbar = switcher_win::context::is_light_taskbar();
        self.tray.sync(&self.d2d, active, light_taskbar);
        if let Some(ref flyout) = self.flyout {
            if flyout.is_visible() {
                flyout.update_data(&self.config, &status, autostart::is_enabled());
            }
        }
    }

    fn show_tooltip(&mut self) {
        if self.flyout.as_ref().is_some_and(FlyoutWindow::is_visible) {
            return;
        }
        let status = self
            .engine
            .as_ref()
            .map(EngineService::status)
            .unwrap_or_default();
        let anchor = self.tray_anchor();
        let dpi = self.current_dpi();
        if let Some(ref tip) = self.tooltip {
            tip.show(anchor, &self.config, &status, dpi);
        }
    }

    fn toggle_flyout(&mut self) {
        if let Some(ref tip) = self.tooltip {
            tip.hide();
        }
        let (vis, closed) = match self.flyout {
            Some(ref f) => (f.is_visible(), f.just_closed()),
            None => return,
        };
        if vis {
            if let Some(ref f) = self.flyout {
                f.hide();
            }
            trim_working_set();
            return;
        }
        if closed {
            return;
        }
        let status = self
            .engine
            .as_ref()
            .map(EngineService::status)
            .unwrap_or_default();
        let anchor = self.tray_anchor();
        let dpi = self.current_dpi();
        if let Some(ref f) = self.flyout {
            f.show(anchor, &self.config, &status, autostart::is_enabled(), dpi);
        }
    }

    fn handle_actions(&mut self) {
        let actions = self
            .flyout
            .as_ref()
            .map(FlyoutWindow::take_actions)
            .unwrap_or_default();
        if actions.is_empty() {
            return;
        }
        let mut save_cfg = false;
        for act in actions {
            match act {
                FlyoutAction::ToggleEnabled => {
                    self.config.enabled = !self.config.enabled;
                    save_cfg = true;
                }
                FlyoutAction::CycleAutoMode => {
                    self.config.auto_mode = self.config.auto_mode.next();
                    save_cfg = true;
                }
                FlyoutAction::CycleHotkey => {
                    self.config.hotkey_mode = self.config.hotkey_mode.next();
                    save_cfg = true;
                }
                FlyoutAction::ToggleBackspaceUndo => {
                    self.config.backspace_undo = !self.config.backspace_undo;
                    save_cfg = true;
                }
                FlyoutAction::ToggleFullscreenPause => {
                    self.config.pause_in_fullscreen = !self.config.pause_in_fullscreen;
                    save_cfg = true;
                }
                FlyoutAction::IgnoreWord(w) => {
                    self.config.add_ignored_word(&w);
                    save_cfg = true;
                }
                FlyoutAction::ToggleAutostart => {
                    let target = !autostart::is_enabled();
                    autostart::set_enabled(target);
                }
                FlyoutAction::Quit => {
                    let _ = unsafe { PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                    return;
                }
            }
        }
        if save_cfg {
            let _ = self.config.save(&config_path());
            if let Some(ref eng) = self.engine {
                eng.update_config(self.config.clone());
            }
        }
        self.sync_ui();
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.engine = None;
        self.tooltip = None;
        self.flyout = None;
        self.tray.remove();
        if let Some(ico) = self.app_icon.take() {
            unsafe {
                let _ = DestroyIcon(ico);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(run_cli(&args));
    }

    std::panic::set_hook(Box::new(|info| {
        log_line(&format!("PANIC: {info}"));
    }));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

    let mutex = unsafe { CreateMutexW(None, true, w!("Local\\EgoistSwitcher_SingleInstance_v1")) };
    if unsafe { windows::Win32::Foundation::GetLastError() } == ERROR_ALREADY_EXISTS {
        log_line("Повторный запуск отклонён: приложение уже запущено");
        unsafe { CoUninitialize() };
        return;
    }
    let _mutex_guard = mutex;

    let Ok(d2d) = D2DContext::new().map(Rc::new) else {
        log_line("Критическая ошибка инициализации Direct2D");
        unsafe { CoUninitialize() };
        return;
    };
    let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
        unsafe { CoUninitialize() };
        return;
    };

    static HOST_REGISTERED: AtomicBool = AtomicBool::new(false);
    if !HOST_REGISTERED.swap(true, Ordering::SeqCst) {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(host_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: HOST_CLASS_NAME,
            ..Default::default()
        };
        unsafe { RegisterClassExW(&wc) };
    }

    TASKBAR_CREATED_MSG.store(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }, Ordering::Relaxed);
    let config = SwitcherConfig::load_or_default(&config_path());
    let app_icon = build_app_icon(&d2d);

    let state = Box::new(RefCell::new(AppState {
        hwnd: HWND::default(),
        d2d: Rc::clone(&d2d),
        config: config.clone(),
        tray: TrayController::new(HWND::default(), WM_TRAY_CALLBACK),
        tooltip: None,
        flyout: None,
        engine: None,
        app_icon,
        last_tray_toggle: None,
    }));

    let state_ptr = Box::into_raw(state);
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            Default::default(),
            HOST_CLASS_NAME,
            w!("Egoist Switcher"),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            Some(state_ptr.cast::<c_void>()),
        )
    }) else {
        unsafe {
            drop(Box::from_raw(state_ptr));
            CoUninitialize();
        }
        return;
    };

    if let Some(ico) = app_icon {
        unsafe {
            let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(ico.0 as isize)));
            let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(ico.0 as isize)));
        }
    }

    let dpi = {
        let mut st = unsafe { &*state_ptr }.borrow_mut();
        st.hwnd = hwnd;
        st.tray = TrayController::new(hwnd, WM_TRAY_CALLBACK);
        st.current_dpi()
    };

    let tooltip = TooltipWindow::new(Rc::clone(&d2d), dpi).ok();
    let flyout = FlyoutWindow::new(Rc::clone(&d2d), hwnd, WM_FLYOUT_ACTION, dpi).ok();

    {
        let mut st = unsafe { &*state_ptr }.borrow_mut();
        st.tooltip = tooltip;
        st.flyout = flyout;
        let hwnd_raw = hwnd.0 as usize;
        st.engine = Some(EngineService::start(
            config,
            Arc::new(move || {
                let target = HWND(hwnd_raw as *mut c_void);
                let _ = unsafe { PostMessageW(Some(target), WM_STATE_REFRESH, WPARAM(0), LPARAM(0)) };
            }),
        ));
        st.sync_ui();
    }

    trim_working_set();

    log_line(&format!("Egoist Switcher v{} запущен", env!("CARGO_PKG_VERSION")));

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        let _ = unsafe { TranslateMessage(&msg) };
        unsafe { DispatchMessageW(&msg) };
    }

    unsafe {
        drop(Box::from_raw(state_ptr));
        CoUninitialize();
    }
    log_line("Egoist Switcher завершил работу");
}

unsafe extern "system" fn host_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<AppState>;
    if msg == WM_NCCREATE {
        let cs = lp.0 as *const CREATESTRUCTW;
        if !cs.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
        }
        return LRESULT(1);
    }
    let Some(cell) = ptr.as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };

    let tc_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
    if msg == tc_msg && msg != 0 {
        let mut st = cell.borrow_mut();
        st.tray = TrayController::new(hwnd, WM_TRAY_CALLBACK);
        st.sync_ui();
        return LRESULT(0);
    }

    match msg {
        WM_STATE_REFRESH => {
            cell.borrow_mut().sync_ui();
            LRESULT(0)
        }
        WM_FLYOUT_ACTION => {
            cell.borrow_mut().handle_actions();
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let event = (lp.0 & 0xFFFF) as u32;
            match event {
                NIN_POPUPOPEN => cell.borrow_mut().show_tooltip(),
                NIN_POPUPCLOSE => {
                    if let Some(ref tip) = cell.borrow().tooltip {
                        tip.hide();
                    }
                }
                WM_LBUTTONUP | WM_RBUTTONUP | NIN_SELECT | NIN_KEYSELECT => {
                    let mut st = cell.borrow_mut();
                    let recently = st
                        .last_tray_toggle
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(180));
                    if !recently {
                        st.last_tray_toggle = Some(Instant::now());
                        st.toggle_flyout();
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            cell.borrow_mut().sync_ui();
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            let ev = wp.0 as u32;
            if ev == PBT_APMRESUMEAUTOMATIC || ev == PBT_APMRESUMESUSPEND {
                if let Some(ref engine) = cell.borrow().engine {
                    engine.reset_state();
                }
            }
            LRESULT(1)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
