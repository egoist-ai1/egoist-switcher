# Egoist Switcher

Нативный умный автопереключатель раскладки клавиатуры для Windows 10 и Windows 11 (`Rust + Win32 + Software Direct2D`).

- **Ядро:** `crates/switcher-core` (раскладки QWERTY ↔ ЙЦУКЕН, встроенный лексикон, анализатор, буфер слова и откат).
- **Windows:** `crates/switcher-win` (`WH_KEYBOARD_LL`, `SetWinEventHook`, COM `ISpellChecker` `en-US`/`ru-RU` с кэшем, `SendInput`, автозапуск).
- **UI:** `crates/switcher-app` (Software Direct2D/DirectWrite, трей, dark-glass тултип и меню).

## Обязательные правила
- Никогда не логировать набранные символы, слова или текст буфера обмена в файлы/консоль.
- Не добавлять сетевую активность (проверку обновлений, телеметрию).
- После изменений прогонять: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `deslop-please --json`.
