//! Глобальный перехват клавиатуры `WH_KEYBOARD_LL`, сброс по реальному клику `WH_MOUSE_LL`
//! и смене окна (`SetWinEventHook`), а также рабочий поток проверки слов с Windows `ISpellChecker`.

use crate::context::{query_active_hkl, query_foreground, switch_window_layout};
use crate::logging::log_line;
use crate::replacer::{replace_selected_text, replace_typed_word, EGOIST_SYNTH_TAG};
use crate::spellcheck::WindowsSpellOracle;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use switcher_core::{HotkeyMode, InputEvent, KeyOutcome, LayoutLang, SwitcherConfig, TypingTracker};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, ToUnicodeEx, HKL, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE,
    VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LBUTTON, VK_LEFT, VK_LSHIFT, VK_LWIN, VK_MBUTTON,
    VK_MENU, VK_NEXT, VK_PAUSE, VK_PRIOR, VK_RBUTTON, VK_RETURN, VK_RIGHT, VK_RSHIFT, VK_RWIN,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, EVENT_SYSTEM_FOREGROUND, HHOOK,
    KBDLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const DOUBLE_SHIFT_MAX_MS: u64 = 380;
const VERDICT_WAIT_MS: u64 = 75;
const IDLE_AUTO_MS: u64 = 450;

const CLAIM_PENDING: u8 = 0;
const CLAIM_INTERCEPTED: u8 = 1;
const CLAIM_PASSED_TO_WINDOW: u8 = 2;

const HOTKEY_BOTH: u8 = 0;
const HOTKEY_PAUSE: u8 = 1;
const HOTKEY_DOUBLE_SHIFT: u8 = 2;

fn encode_hotkey_mode(mode: HotkeyMode) -> u8 {
    match mode {
        HotkeyMode::Both => HOTKEY_BOTH,
        HotkeyMode::Pause => HOTKEY_PAUSE,
        HotkeyMode::DoubleShift => HOTKEY_DOUBLE_SHIFT,
    }
}

fn decode_hotkey_mode(raw: u8) -> HotkeyMode {
    match raw {
        HOTKEY_PAUSE => HotkeyMode::Pause,
        HOTKEY_DOUBLE_SHIFT => HotkeyMode::DoubleShift,
        _ => HotkeyMode::Both,
    }
}

/// Живой статус движка для отображения в меню и тултипе.
#[derive(Debug, Clone, Default)]
pub struct HookStatus {
    pub hook_active: bool,
    pub spell_en: bool,
    pub spell_ru: bool,
    pub replacements_count: u64,
    pub last_summary: Option<(String, String)>,
}

#[derive(Debug)]
enum WorkerCmd {
    UpdateConfig(Arc<SwitcherConfig>),
    ResetWord,
    Key {
        vk: u32,
        scan: u32,
        shift_down: bool,
        caps_on: bool,
    },
    BackspacePop,
    Backspace {
        reply: mpsc::SyncSender<bool>,
        claim: Arc<AtomicU8>,
    },
    Delimiter {
        ch: char,
        reply: mpsc::SyncSender<bool>,
        claim: Arc<AtomicU8>,
    },
    ManualHotkey,
    Stop,
}

struct HookShared {
    enabled: AtomicBool,
    hotkey_mode: AtomicU8,
    auto_undo_armed: AtomicBool,
    status: Mutex<HookStatus>,
    cmd_tx: mpsc::Sender<WorkerCmd>,
    hotkey_down_seen: AtomicBool,
    shift_solo_armed: AtomicBool,
    shift_other_key_pressed: AtomicBool,
    last_shift_tap_ms: Mutex<Option<u64>>,
    last_fg_hwnd: AtomicUsize,
    started_at: Instant,
    on_state_change: Arc<dyn Fn() + Send + Sync>,
}

static GLOBAL_SHARED: Mutex<Option<Arc<HookShared>>> = Mutex::new(None);

/// Управляет низкоуровневым хуком клавиатуры, кликов мыши, сменой окна и фоновым оракулом орфографии.
pub struct EngineService {
    shared: Arc<HookShared>,
    kb_hook: Option<HHOOK>,
    mouse_hook: Option<HHOOK>,
    event_hooks: Vec<HWINEVENTHOOK>,
    worker: Option<JoinHandle<()>>,
}

impl EngineService {
    /// Запускает фоновый поток проверки слов и устанавливает лёгкие Win32-хуки на поток UI.
    pub fn start(
        initial_config: SwitcherConfig,
        on_state_change: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<WorkerCmd>();
        let init_enabled = initial_config.enabled;
        let init_hotkey = encode_hotkey_mode(initial_config.hotkey_mode);
        let shared = Arc::new(HookShared {
            enabled: AtomicBool::new(init_enabled),
            hotkey_mode: AtomicU8::new(init_hotkey),
            auto_undo_armed: AtomicBool::new(false),
            status: Mutex::new(HookStatus::default()),
            cmd_tx: tx,
            hotkey_down_seen: AtomicBool::new(false),
            shift_solo_armed: AtomicBool::new(false),
            shift_other_key_pressed: AtomicBool::new(false),
            last_shift_tap_ms: Mutex::new(None),
            last_fg_hwnd: AtomicUsize::new(0),
            started_at: Instant::now(),
            on_state_change,
        });

        if let Ok(mut g) = GLOBAL_SHARED.lock() {
            *g = Some(Arc::clone(&shared));
        }

        let shared_worker = Arc::clone(&shared);
        let worker_cfg = Arc::new(initial_config);
        let worker = thread::spawn(move || run_worker(shared_worker, worker_cfg, rx));

        let kb_hook =
            unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0) }.ok();
        let mouse_hook =
            unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), None, 0) }.ok();

        let mut event_hooks = Vec::with_capacity(1);
        let h = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if !h.0.is_null() {
            event_hooks.push(h);
        }

        let hook_ok = kb_hook.is_some();
        if let Ok(mut st) = shared.status.lock() {
            st.hook_active = hook_ok;
        }
        if hook_ok {
            log_line("Перехват клавиатуры WH_KEYBOARD_LL установлен");
        } else {
            log_line("ОШИБКА: не удалось установить WH_KEYBOARD_LL");
        }

        Self {
            shared,
            kb_hook,
            mouse_hook,
            event_hooks,
            worker: Some(worker),
        }
    }

    pub fn update_config(&self, next: SwitcherConfig) {
        self.shared.enabled.store(next.enabled, Ordering::Relaxed);
        self.shared
            .hotkey_mode
            .store(encode_hotkey_mode(next.hotkey_mode), Ordering::Relaxed);
        let _ = self.shared.cmd_tx.send(WorkerCmd::UpdateConfig(Arc::new(next)));
        (self.shared.on_state_change)();
    }

    pub fn status(&self) -> HookStatus {
        self.shared
            .status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

impl Drop for EngineService {
    fn drop(&mut self) {
        if let Some(h) = self.kb_hook.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(h);
            }
        }
        if let Some(m) = self.mouse_hook.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(m);
            }
        }
        for hw in self.event_hooks.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(hw);
            }
        }
        if let Ok(mut g) = GLOBAL_SHARED.lock() {
            *g = None;
        }
        let _ = self.shared.cmd_tx.send(WorkerCmd::Stop);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

unsafe extern "system" fn ll_mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wp.0 as u32;
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN {
            if let Ok(guard) = GLOBAL_SHARED.try_lock() {
                if let Some(ref shared) = *guard {
                    let _ = shared.cmd_tx.send(WorkerCmd::ResetWord);
                }
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    let raw = hwnd.0 as usize;
    if raw == 0 {
        return;
    }
    let Ok(guard) = GLOBAL_SHARED.try_lock() else {
        return;
    };
    let Some(ref shared) = *guard else {
        return;
    };
    let prev = shared.last_fg_hwnd.swap(raw, Ordering::Relaxed);
    if prev != raw {
        let _ = shared.cmd_tx.send(WorkerCmd::ResetWord);
    }
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wp, lp);
    }
    let kb = &*(lp.0 as *const KBDLLHOOKSTRUCT);
    if kb.dwExtraInfo == EGOIST_SYNTH_TAG {
        return CallNextHookEx(None, code, wp, lp);
    }

    let Ok(guard) = GLOBAL_SHARED.try_lock() else {
        return CallNextHookEx(None, code, wp, lp);
    };
    let Some(shared) = guard.as_ref().map(Arc::clone) else {
        return CallNextHookEx(None, code, wp, lp);
    };
    drop(guard);

    let msg = wp.0 as u32;
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    let vk = kb.vkCode as u16;

    let enabled = shared.enabled.load(Ordering::Relaxed);
    let hotkey_mode = decode_hotkey_mode(shared.hotkey_mode.load(Ordering::Relaxed));

    if !enabled {
        return CallNextHookEx(None, code, wp, lp);
    }

    // Двойной Shift: при нажатии любой другой клавиши обнуляем серию, чтобы `Shift+A -> Shift` не срабатывало.
    if matches!(hotkey_mode, HotkeyMode::DoubleShift | HotkeyMode::Both) {
        if vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0 {
            if is_down && !shared.shift_solo_armed.load(Ordering::Relaxed) {
                shared.shift_solo_armed.store(true, Ordering::Relaxed);
                shared.shift_other_key_pressed.store(false, Ordering::Relaxed);
            } else if is_up {
                let was_armed = shared.shift_solo_armed.swap(false, Ordering::Relaxed);
                let dirty = shared.shift_other_key_pressed.swap(false, Ordering::Relaxed);
                if was_armed && !dirty {
                    let now_ms = shared.started_at.elapsed().as_millis() as u64;
                    if let Ok(mut prev) = shared.last_shift_tap_ms.lock() {
                        if let Some(t) = prev.take() {
                            if now_ms.saturating_sub(t) <= DOUBLE_SHIFT_MAX_MS {
                                let _ = shared.cmd_tx.send(WorkerCmd::ManualHotkey);
                                return CallNextHookEx(None, code, wp, lp);
                            }
                        }
                        *prev = Some(now_ms);
                    }
                }
            }
            return CallNextHookEx(None, code, wp, lp);
        } else if is_down {
            shared.shift_other_key_pressed.store(true, Ordering::Relaxed);
            if let Ok(mut prev) = shared.last_shift_tap_ms.try_lock() {
                *prev = None;
            }
        }
    }

    if vk == VK_PAUSE.0 && matches!(hotkey_mode, HotkeyMode::Pause | HotkeyMode::Both) {
        if is_down && !shared.hotkey_down_seen.swap(true, Ordering::Relaxed) {
            let _ = shared.cmd_tx.send(WorkerCmd::ManualHotkey);
        } else if is_up {
            shared.hotkey_down_seen.store(false, Ordering::Relaxed);
        }
        return LRESULT(1);
    }

    if !is_down {
        return CallNextHookEx(None, code, wp, lp);
    }

    let mod_held = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0
        || GetAsyncKeyState(VK_MENU.0 as i32) < 0
        || GetAsyncKeyState(VK_LWIN.0 as i32) < 0
        || GetAsyncKeyState(VK_RWIN.0 as i32) < 0;
    if mod_held || is_navigation_vk(vk) {
        let _ = shared.cmd_tx.send(WorkerCmd::ResetWord);
        return CallNextHookEx(None, code, wp, lp);
    }

    if vk == VK_BACK.0 {
        if !shared.auto_undo_armed.load(Ordering::Relaxed) {
            let _ = shared.cmd_tx.send(WorkerCmd::BackspacePop);
            return CallNextHookEx(None, code, wp, lp);
        }
        let (rtx, rrx) = mpsc::sync_channel(1);
        let claim = Arc::new(AtomicU8::new(CLAIM_PENDING));
        if shared
            .cmd_tx
            .send(WorkerCmd::Backspace {
                reply: rtx,
                claim: Arc::clone(&claim),
            })
            .is_ok()
            && wait_intercept_decision(&rrx, &claim)
        {
            return LRESULT(1);
        }
        return CallNextHookEx(None, code, wp, lp);
    }

    if vk == VK_SPACE.0 || vk == VK_RETURN.0 {
        let delim = if vk == VK_SPACE.0 { ' ' } else { '\n' };
        let (rtx, rrx) = mpsc::sync_channel(1);
        let claim = Arc::new(AtomicU8::new(CLAIM_PENDING));
        if shared
            .cmd_tx
            .send(WorkerCmd::Delimiter {
                ch: delim,
                reply: rtx,
                claim: Arc::clone(&claim),
            })
            .is_ok()
            && wait_intercept_decision(&rrx, &claim)
        {
            return LRESULT(1);
        }
        return CallNextHookEx(None, code, wp, lp);
    }

    // В самом хуке никаких тяжелых системных вызовов (OpenProcess/GetGUIThreadInfo) — передаём сырой код клавиши!
    let shift_down = GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
    let caps_on = (GetKeyState(VK_CAPITAL.0 as i32) & 0x0001) != 0;
    let _ = shared.cmd_tx.send(WorkerCmd::Key {
        vk: kb.vkCode,
        scan: kb.scanCode,
        shift_down,
        caps_on,
    });

    CallNextHookEx(None, code, wp, lp)
}

/// Атомарное согласование между хуком и рабочим потоком: либо хук гасит клавишу, либо worker ничего не заменяет.
fn wait_intercept_decision(rrx: &mpsc::Receiver<bool>, claim: &AtomicU8) -> bool {
    match rrx.recv_timeout(Duration::from_millis(VERDICT_WAIT_MS)) {
        Ok(true) => true,
        _ => {
            // Если worker не успел захватить CLAIM_INTERCEPTED — фиксируем CLAIM_PASSED_TO_WINDOW и пропускаем клавишу.
            match claim.compare_exchange(
                CLAIM_PENDING,
                CLAIM_PASSED_TO_WINDOW,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => false,
                Err(CLAIM_INTERCEPTED) => true,
                Err(_) => false,
            }
        }
    }
}

fn is_navigation_vk(vk: u16) -> bool {
    vk == VK_LEFT.0
        || vk == VK_RIGHT.0
        || vk == VK_UP.0
        || vk == VK_DOWN.0
        || vk == VK_HOME.0
        || vk == VK_END.0
        || vk == VK_PRIOR.0
        || vk == VK_NEXT.0
        || vk == VK_ESCAPE.0
        || vk == VK_DELETE.0
        || vk == VK_TAB.0
}

fn translate_key_in_worker(vk: u32, scan: u32, shift_down: bool, caps_on: bool, hkl: HKL) -> Option<char> {
    let mut state = [0u8; 256];
    if shift_down {
        state[VK_SHIFT.0 as usize] = 0x80;
    }
    if caps_on {
        state[VK_CAPITAL.0 as usize] = 0x01;
    }
    let mut buf = [0u16; 4];
    let n = unsafe { ToUnicodeEx(vk, scan, &state, &mut buf, 0x04, Some(hkl)) };
    (n == 1).then(|| char::from_u32(buf[0] as u32)).flatten()
}

fn has_held_modifier_or_mouse_button() -> bool {
    unsafe {
        GetAsyncKeyState(VK_SHIFT.0 as i32) < 0
            || GetAsyncKeyState(VK_CONTROL.0 as i32) < 0
            || GetAsyncKeyState(VK_MENU.0 as i32) < 0
            || GetAsyncKeyState(VK_LWIN.0 as i32) < 0
            || GetAsyncKeyState(VK_RWIN.0 as i32) < 0
            || GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
            || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0
            || GetAsyncKeyState(VK_MBUTTON.0 as i32) < 0
    }
}

fn run_worker(
    shared: Arc<HookShared>,
    mut cfg: Arc<SwitcherConfig>,
    rx: mpsc::Receiver<WorkerCmd>,
) {
    let co_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let oracle = WindowsSpellOracle::new();
    oracle.warmup();
    if let Ok(mut st) = shared.status.lock() {
        st.spell_en = oracle.has_system_en();
        st.spell_ru = oracle.has_system_ru();
    }
    log_line(&format!(
        "Словарь инициализирован и прогрет: Windows en-US={}, ru-RU={}",
        oracle.has_system_en(),
        oracle.has_system_ru()
    ));
    (shared.on_state_change)();

    let mut tracker = TypingTracker::new();

    loop {
        shared
            .auto_undo_armed
            .store(tracker.has_pending_auto_undo(), Ordering::Relaxed);
        let next_cmd = if tracker.can_check_idle() {
            match rx.recv_timeout(Duration::from_millis(IDLE_AUTO_MS)) {
                Ok(cmd) => Some(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let now_ms = shared.started_at.elapsed().as_millis() as u64;
                    let allowed = cfg.enabled
                        && !has_held_modifier_or_mouse_button()
                        && query_foreground()
                            .filter(|ctx| {
                                !ctx.should_skip_auto(&cfg.excluded_processes, cfg.pause_in_fullscreen)
                            })
                            .map(|ctx| {
                                if let KeyOutcome::ReplaceWord {
                                    erase_chars,
                                    replacement,
                                    trailing_delim,
                                    direction,
                                } = tracker.handle(InputEvent::IdleTick, &cfg, &oracle, now_ms)
                                {
                                    replace_typed_word(
                                        &ctx,
                                        erase_chars,
                                        &replacement,
                                        trailing_delim,
                                        direction.target_lang(),
                                    );
                                    sync_status(&shared, &tracker);
                                }
                            })
                            .is_some();
                    if !allowed {
                        let _ = tracker.handle(InputEvent::IdleTick, &cfg, &oracle, now_ms);
                    }
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            }
        };

        let Some(cmd) = next_cmd else { continue };
        let now_ms = shared.started_at.elapsed().as_millis() as u64;
        match cmd {
            WorkerCmd::Stop => break,
            WorkerCmd::UpdateConfig(next) => {
                cfg = next;
            }
            WorkerCmd::ResetWord => {
                let _ = tracker.handle(InputEvent::ResetWord, &cfg, &oracle, now_ms);
            }
            WorkerCmd::Key {
                vk,
                scan,
                shift_down,
                caps_on,
            } => {
                let hkl = query_active_hkl();
                if let Some(ch) = translate_key_in_worker(vk, scan, shift_down, caps_on, hkl) {
                    let _ = tracker.handle(InputEvent::Char(ch), &cfg, &oracle, now_ms);
                }
            }
            WorkerCmd::BackspacePop => {
                let _ = tracker.handle(InputEvent::BackspacePop, &cfg, &oracle, now_ms);
            }
            WorkerCmd::Backspace { reply, claim } => {
                let outcome = tracker.handle(InputEvent::Backspace, &cfg, &oracle, now_ms);
                if let KeyOutcome::UndoLast {
                    erase_chars,
                    restore_text,
                    restore_direction,
                } = outcome
                {
                    let won = claim
                        .compare_exchange(
                            CLAIM_PENDING,
                            CLAIM_INTERCEPTED,
                            Ordering::SeqCst,
                            Ordering::SeqCst,
                        )
                        .is_ok();
                    let _ = reply.send(won);
                    if won {
                        if let Some(ctx) = query_foreground() {
                            if !ctx.is_password {
                                replace_typed_word(
                                    &ctx,
                                    erase_chars,
                                    &restore_text,
                                    None,
                                    restore_direction.target_lang(),
                                );
                            }
                        }
                        sync_status(&shared, &tracker);
                    } else {
                        let _ = tracker.handle(InputEvent::ResetWord, &cfg, &oracle, now_ms);
                    }
                } else {
                    let _ = claim.compare_exchange(
                        CLAIM_PENDING,
                        CLAIM_PASSED_TO_WINDOW,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    );
                    let _ = reply.send(false);
                }
            }
            WorkerCmd::Delimiter { ch, reply, claim } => {
                let fg = query_foreground();
                let allowed = cfg.enabled
                    && fg
                        .as_ref()
                        .is_some_and(|ctx| !ctx.should_skip_auto(&cfg.excluded_processes, cfg.pause_in_fullscreen));

                let outcome = if allowed {
                    tracker.handle(InputEvent::Delimiter(ch), &cfg, &oracle, now_ms)
                } else {
                    tracker.handle(InputEvent::ResetWord, &cfg, &oracle, now_ms)
                };

                if let (
                    Some(ctx),
                    KeyOutcome::ReplaceWord {
                        erase_chars,
                        replacement,
                        trailing_delim,
                        direction,
                    },
                ) = (fg, outcome)
                {
                    let won = claim
                        .compare_exchange(
                            CLAIM_PENDING,
                            CLAIM_INTERCEPTED,
                            Ordering::SeqCst,
                            Ordering::SeqCst,
                        )
                        .is_ok();
                    let _ = reply.send(won);
                    if won {
                        replace_typed_word(
                            &ctx,
                            erase_chars,
                            &replacement,
                            trailing_delim,
                            direction.target_lang(),
                        );
                        sync_status(&shared, &tracker);
                    } else {
                        // Хук уже пропустил разделитель по таймауту — сбрасываем слово и не портим текст!
                        let _ = tracker.handle(InputEvent::ResetWord, &cfg, &oracle, now_ms);
                    }
                } else {
                    let _ = claim.compare_exchange(
                        CLAIM_PENDING,
                        CLAIM_PASSED_TO_WINDOW,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    );
                    let _ = reply.send(false);
                }
            }
            WorkerCmd::ManualHotkey => {
                let Some(ctx) = query_foreground() else { continue };
                if ctx.is_password {
                    let next = match ctx.lang {
                        Some(LayoutLang::Ru) => LayoutLang::En,
                        _ => LayoutLang::Ru,
                    };
                    switch_window_layout(&ctx, next);
                    continue;
                }

                match tracker.handle(InputEvent::ManualHotkey, &cfg, &oracle, now_ms) {
                    KeyOutcome::ReplaceWord {
                        erase_chars,
                        replacement,
                        trailing_delim,
                        direction,
                    } => {
                        replace_typed_word(
                            &ctx,
                            erase_chars,
                            &replacement,
                            trailing_delim,
                            direction.target_lang(),
                        );
                        sync_status(&shared, &tracker);
                    }
                    KeyOutcome::UndoLast {
                        erase_chars,
                        restore_text,
                        restore_direction,
                    } => {
                        replace_typed_word(
                            &ctx,
                            erase_chars,
                            &restore_text,
                            None,
                            restore_direction.target_lang(),
                        );
                        sync_status(&shared, &tracker);
                    }
                    KeyOutcome::Nothing => {
                        if replace_selected_text(&ctx).is_some() {
                            // Выделенный текст успешно перекодирован
                        } else {
                            let next = match ctx.lang {
                                Some(LayoutLang::Ru) => LayoutLang::En,
                                _ => LayoutLang::Ru,
                            };
                            switch_window_layout(&ctx, next);
                        }
                    }
                }
            }
        }
    }

    // COM-объекты ISpellChecker должны освобождаться строго до CoUninitialize.
    drop(oracle);
    if co_ok {
        unsafe { CoUninitialize() };
    }
}

fn sync_status(shared: &HookShared, tracker: &TypingTracker) {
    let (count, last_summary) = tracker.stats();
    if let Ok(mut st) = shared.status.lock() {
        st.replacements_count = count;
        st.last_summary = last_summary;
    }
    (shared.on_state_change)();
}
