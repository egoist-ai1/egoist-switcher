//! Определение активного окна, фокуса, текущей раскладки, полноэкранного режима, паролей и имени процесса.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::c_void;
use switcher_core::LayoutLang;
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardLayoutList, LoadKeyboardLayoutW, HKL, KLF_NOTELLSHELL,
};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW,
    GetWindowRect, GetWindowThreadProcessId, PostMessageW, GA_ROOT, GUITHREADINFO, GWL_STYLE,
    WM_INPUTLANGCHANGEREQUEST, WS_CAPTION, WS_MAXIMIZE, WS_THICKFRAME,
};

const ES_PASSWORD_STYLE: i32 = 0x0020;

const STANDARD_DESKTOP_APPS: &[&str] = &[
    "explorer.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "applicationframehost.exe",
    "textinputhost.exe",
    "chrome.exe",
    "msedge.exe",
    "msedgewebview2.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "yandex.exe",
    "antigravity.exe",
    "code.exe",
    "cursor.exe",
    "windsurf.exe",
    "devenv.exe",
    "zed.exe",
    "idea64.exe",
    "telegram.exe",
    "ayugram.exe",
    "discord.exe",
    "slack.exe",
    "obsidian.exe",
    "notion.exe",
    "notepad.exe",
    "windowsterminal.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
];

/// Снимок контекста активного поля ввода.
#[derive(Debug, Clone)]
pub struct ForegroundContext {
    pub fg_hwnd: HWND,
    pub focus_hwnd: HWND,
    pub lang: Option<LayoutLang>,
    pub raw_hkl: isize,
    pub process_name: String,
    pub is_password: bool,
    pub is_fullscreen: bool,
}

impl ForegroundContext {
    /// Возвращает `true`, если процесс входит в список исключений или активна полноэкранная игра / пароль.
    pub fn should_skip_auto(&self, excluded_procs: &BTreeSet<String>, pause_fullscreen: bool) -> bool {
        if self.is_password {
            return true;
        }
        if pause_fullscreen && self.is_fullscreen {
            return true;
        }
        if !self.process_name.is_empty() && excluded_procs.contains(&self.process_name) {
            return true;
        }
        false
    }
}

/// Читает информацию об активном окне и раскладке потока фокуса.
pub fn query_foreground() -> Option<ForegroundContext> {
    let fg_hwnd = unsafe { GetForegroundWindow() };
    if fg_hwnd.0.is_null() {
        return None;
    }

    let mut fg_pid = 0u32;
    let fg_tid = unsafe { GetWindowThreadProcessId(fg_hwnd, Some(&mut fg_pid)) };

    let mut gui = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let focus_hwnd = if unsafe { GetGUIThreadInfo(fg_tid, &mut gui) }.is_ok()
        && !gui.hwndFocus.0.is_null()
    {
        gui.hwndFocus
    } else {
        fg_hwnd
    };

    let mut focus_pid = 0u32;
    let focus_tid = unsafe { GetWindowThreadProcessId(focus_hwnd, Some(&mut focus_pid)) };
    let hkl = unsafe { GetKeyboardLayout(if focus_tid != 0 { focus_tid } else { fg_tid }) };
    let primary_lang = (hkl.0 as usize) & 0x03FF;
    let lang = match primary_lang {
        0x09 => Some(LayoutLang::En),
        0x19 => Some(LayoutLang::Ru),
        _ => None,
    };

    let style = unsafe { GetWindowLongW(focus_hwnd, GWL_STYLE) };
    let focus_class = query_window_class(focus_hwnd);
    let is_edit_control = focus_class.eq_ignore_ascii_case("edit")
        || focus_class.to_ascii_lowercase().contains("richedit");
    let is_password = is_edit_control && (style & ES_PASSWORD_STYLE) != 0;

    let pid = if focus_pid != 0 { focus_pid } else { fg_pid };
    let process_name = query_process_exe_name(pid);
    let is_fullscreen = is_window_fullscreen(fg_hwnd, &process_name);

    Some(ForegroundContext {
        fg_hwnd,
        focus_hwnd,
        lang,
        raw_hkl: hkl.0 as isize,
        process_name,
        is_password,
        is_fullscreen,
    })
}

thread_local! {
    static PROC_NAME_CACHE: RefCell<(u32, String)> = const { RefCell::new((0, String::new())) };
}

fn query_process_exe_name(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    if let Some(cached) = PROC_NAME_CACHE.with(|c| {
        let g = c.borrow();
        (g.0 == pid && !g.1.is_empty()).then(|| g.1.clone())
    }) {
        return cached;
    }
    let Ok(proc_h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return String::new();
    };
    let mut buf = [0u16; 520];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(proc_h, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut size)
    }
    .is_ok();
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(proc_h) };
    if !ok || size == 0 {
        return String::new();
    }
    let full = String::from_utf16_lossy(&buf[..size as usize]);
    let name = full
        .rsplit('\\')
        .next()
        .unwrap_or("")
        .to_lowercase();
    PROC_NAME_CACHE.with(|c| {
        *c.borrow_mut() = (pid, name.clone());
    });
    name
}

/// Возвращает `true`, если в Windows включена светлая системная тема панели задач (`SystemUsesLightTheme = 1`).
pub fn is_light_taskbar() -> bool {
    let mut val = 0u32;
    let mut cb = std::mem::size_of::<u32>() as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut val as *mut u32).cast::<c_void>()),
            Some(&mut cb),
        )
    };
    err.0 == 0 && val != 0
}

fn query_window_class(hwnd: HWND) -> String {
    let mut cls_buf = [0u16; 64];
    let cls_len = unsafe { GetClassNameW(hwnd, &mut cls_buf) };
    if cls_len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&cls_buf[..cls_len as usize])
}

/// Возвращает актуальный `HKL` реального контрола фокуса (или активного окна при отсутствии `hwndFocus`).
pub fn query_active_hkl() -> HKL {
    let fg_hwnd = unsafe { GetForegroundWindow() };
    if fg_hwnd.0.is_null() {
        return HKL::default();
    }
    let fg_tid = unsafe { GetWindowThreadProcessId(fg_hwnd, None) };
    let mut gui = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let focus_tid = if unsafe { GetGUIThreadInfo(fg_tid, &mut gui) }.is_ok()
        && !gui.hwndFocus.0.is_null()
    {
        unsafe { GetWindowThreadProcessId(gui.hwndFocus, None) }
    } else {
        0
    };
    unsafe { GetKeyboardLayout(if focus_tid != 0 { focus_tid } else { fg_tid }) }
}

fn is_window_fullscreen(hwnd: HWND, process_name: &str) -> bool {
    if let Ok(state) = unsafe { SHQueryUserNotificationState() } {
        if state == QUNS_RUNNING_D3D_FULL_SCREEN {
            return true;
        }
    }
    if STANDARD_DESKTOP_APPS.contains(&process_name) {
        return false;
    }
    let cls = query_window_class(hwnd);
    if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return false;
    }
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    let has_desktop_frame = (style & WS_CAPTION.0) == WS_CAPTION.0
        || (style & WS_THICKFRAME.0) != 0
        || (style & WS_MAXIMIZE.0) != 0;
    if has_desktop_frame {
        return false;
    }
    let mut wr = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut wr) }.is_err() {
        return false;
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        return false;
    }
    let mr = mi.rcMonitor;
    wr.left <= mr.left && wr.top <= mr.top && wr.right >= mr.right && wr.bottom >= mr.bottom
}

/// Находит установленный в системе `HKL` для выбранного языка (`LANG_ENGLISH` / `LANG_RUSSIAN`).
pub fn find_hkl_for_lang(lang: LayoutLang) -> Option<HKL> {
    let target_primary: usize = match lang {
        LayoutLang::En => 0x09,
        LayoutLang::Ru => 0x19,
    };
    let mut list = [HKL::default(); 32];
    let count = unsafe { GetKeyboardLayoutList(Some(&mut list)) } as usize;
    for &h in &list[..count.min(list.len())] {
        if ((h.0 as usize) & 0x03FF) == target_primary {
            return Some(h);
        }
    }
    let klid = match lang {
        LayoutLang::En => windows::core::w!("00000409"),
        LayoutLang::Ru => windows::core::w!("00000419"),
    };
    unsafe { LoadKeyboardLayoutW(klid, KLF_NOTELLSHELL) }.ok()
}

/// Отправляет активному окну и его корневому предку запрос на смену раскладки клавиатуры на `lang`.
pub fn switch_window_layout(ctx: &ForegroundContext, lang: LayoutLang) {
    let Some(hkl) = find_hkl_for_lang(lang) else {
        return;
    };
    let lp = LPARAM(hkl.0 as isize);
    let root_hwnd = unsafe { GetAncestor(ctx.fg_hwnd, GA_ROOT) };
    if !root_hwnd.0.is_null() {
        let _ = unsafe { PostMessageW(Some(root_hwnd), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), lp) };
    }
    if ctx.fg_hwnd != root_hwnd {
        let _ = unsafe { PostMessageW(Some(ctx.fg_hwnd), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), lp) };
    }
    if !ctx.focus_hwnd.0.is_null() && ctx.focus_hwnd != ctx.fg_hwnd && ctx.focus_hwnd != root_hwnd {
        let _ = unsafe { PostMessageW(Some(ctx.focus_hwnd), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), lp) };
    }
    let _ = c_void_anchor();
}

#[inline]
fn c_void_anchor() -> *const c_void {
    std::ptr::null()
}
