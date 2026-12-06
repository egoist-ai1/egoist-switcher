//! Синтез клавиатурного ввода (`SendInput` с меткой `EGOIST_SYNTH_TAG`), переключение раскладки
//! и конвертация выделенного текста с восстановлением буфера обмена.

use crate::context::{switch_window_layout, ForegroundContext};
use std::ffi::c_void;
use std::thread;
use std::time::{Duration, Instant};
use switcher_core::{swap_mixed_text, LayoutLang, SwitchDirection};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_BACK, VK_C, VK_CONTROL, VK_MENU, VK_RETURN, VK_SHIFT,
    VK_V,
};

/// Магическая метка в `dwExtraInfo`, чтобы собственный хук `WH_KEYBOARD_LL` пропускал синтезированный ввод.
pub const EGOIST_SYNTH_TAG: usize = 0xE601_5757;
const CF_UNICODETEXT_FMT: u32 = 13;

fn key_event(vk: VIRTUAL_KEY, scan: u16, flags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EGOIST_SYNTH_TAG,
            },
        },
    }
}

fn release_modifiers_if_pressed(batch: &mut Vec<INPUT>) {
    for vk in [VK_SHIFT, VK_CONTROL, VK_MENU] {
        let down = unsafe { GetAsyncKeyState(vk.0 as i32) } < 0;
        if down {
            batch.push(key_event(vk, 0, KEYEVENTF_KEYUP));
        }
    }
}

fn push_unicode_str(batch: &mut Vec<INPUT>, text: &str) {
    for unit in text.encode_utf16() {
        batch.push(key_event(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
        batch.push(key_event(
            VIRTUAL_KEY(0),
            unit,
            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
        ));
    }
}

fn send_batch(batch: &[INPUT]) {
    if batch.is_empty() {
        return;
    }
    unsafe {
        let _ = SendInput(batch, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Заменяет последнее слово в активном окне: стирает `erase_chars`, ждёт 10 мс (для Electron/Discord),
/// вводит `replacement` + разделитель и переключает раскладку окна.
pub fn replace_typed_word(
    ctx: &ForegroundContext,
    erase_chars: usize,
    replacement: &str,
    trailing_delim: Option<char>,
    target_lang: LayoutLang,
) {
    let mut erase_batch = Vec::with_capacity(erase_chars * 2 + 4);
    release_modifiers_if_pressed(&mut erase_batch);
    for _ in 0..erase_chars {
        erase_batch.push(key_event(VK_BACK, 0, Default::default()));
        erase_batch.push(key_event(VK_BACK, 0, KEYEVENTF_KEYUP));
    }
    send_batch(&erase_batch);
    // Переключаем раскладку сразу до ввода: Unicode-пакет не зависит от раскладки, а окно успевает сменить язык к следующей букве.
    switch_window_layout(ctx, target_lang);

    if erase_chars > 0 {
        thread::sleep(Duration::from_millis(10));
    }

    let mut type_batch = Vec::with_capacity(replacement.len() * 2 + 4);
    push_unicode_str(&mut type_batch, replacement);
    match trailing_delim {
        Some('\n' | '\r') => {
            send_batch(&type_batch);
            thread::sleep(Duration::from_millis(15));
            let enter = [
                key_event(VK_RETURN, 0, Default::default()),
                key_event(VK_RETURN, 0, KEYEVENTF_KEYUP),
            ];
            send_batch(&enter);
        }
        Some(delim) => {
            let mut buf = [0u8; 4];
            let s = delim.encode_utf8(&mut buf);
            push_unicode_str(&mut type_batch, s);
            send_batch(&type_batch);
        }
        None => {
            send_batch(&type_batch);
        }
    }
}

/// Конвертирует выделенный текст через Ctrl+C / Ctrl+V с бережным сохранением текстового буфера обмена.
/// Возвращает `(было, стало, направление)`, если выделение было непустым.
pub fn replace_selected_text(ctx: &ForegroundContext) -> Option<(String, String, SwitchDirection)> {
    let backup = read_clipboard_unicode();
    let seq_before = unsafe { GetClipboardSequenceNumber() };

    let mut copy = Vec::with_capacity(8);
    release_modifiers_if_pressed(&mut copy);
    copy.push(key_event(VK_CONTROL, 0, Default::default()));
    copy.push(key_event(VK_C, 0, Default::default()));
    copy.push(key_event(VK_C, 0, KEYEVENTF_KEYUP));
    copy.push(key_event(VK_CONTROL, 0, KEYEVENTF_KEYUP));
    send_batch(&copy);

    let deadline = Instant::now() + Duration::from_millis(240);
    let mut copied = false;
    while Instant::now() < deadline {
        if unsafe { GetClipboardSequenceNumber() } != seq_before {
            copied = true;
            break;
        }
        thread::sleep(Duration::from_millis(12));
    }
    if !copied {
        return None;
    }

    let selected = read_clipboard_unicode()?;
    if selected.trim().is_empty() || selected.len() > 32_768 {
        if let Some(ref prev) = backup {
            let _ = write_clipboard_unicode(prev);
        }
        return None;
    }

    let (converted, dir) = swap_mixed_text(&selected);
    if converted == selected || !write_clipboard_unicode(&converted) {
        if let Some(ref prev) = backup {
            let _ = write_clipboard_unicode(prev);
        }
        return None;
    }

    let paste = [
        key_event(VK_CONTROL, 0, Default::default()),
        key_event(VK_V, 0, Default::default()),
        key_event(VK_V, 0, KEYEVENTF_KEYUP),
        key_event(VK_CONTROL, 0, KEYEVENTF_KEYUP),
    ];
    send_batch(&paste);
    switch_window_layout(ctx, dir.target_lang());

    if let Some(prev) = backup {
        thread::sleep(Duration::from_millis(180));
        let _ = write_clipboard_unicode(&prev);
    }

    Some((selected, converted, dir))
}

fn read_clipboard_unicode() -> Option<String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let res = (|| {
            let handle: HANDLE = GetClipboardData(CF_UNICODETEXT_FMT).ok()?;
            if handle.0.is_null() {
                return None;
            }
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 1_048_576 && *ptr.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            let _ = GlobalUnlock(hglobal);
            Some(text)
        })();
        let _ = CloseClipboard();
        res
    }
}

fn write_clipboard_unicode(text: &str) -> bool {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * 2;

    unsafe {
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            return false;
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<c_void>(), ptr, byte_len);
        let _ = GlobalUnlock(hmem);

        if OpenClipboard(None).is_err() {
            let _ = GlobalFree(Some(hmem));
            return false;
        }
        let ok = EmptyClipboard().is_ok()
            && SetClipboardData(CF_UNICODETEXT_FMT, Some(HANDLE(hmem.0))).is_ok();
        let _ = CloseClipboard();
        if !ok {
            let _ = GlobalFree(Some(hmem));
        }
        ok
    }
}
