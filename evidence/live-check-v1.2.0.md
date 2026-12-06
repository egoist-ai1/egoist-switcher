# Живая проверка Egoist Switcher v1.2.0 (2026-12-06)

## Среда и ресурсы
- **Установленный бинарник:** `C:\Users\Egoist\AppData\Local\Programs\EgoistSwitcher\EgoistSwitcher.exe`
- **Версия CLI (`--version`):** `Egoist Switcher 1.2.0`
- **Активный процесс (`SessionId=1`):** `PID 2508`, `PrivateMB = 5.57–5.88 MB`, `WorkingSetMB = 2.83 MB`.
- **Системные словари:** `Windows ISpellChecker` (`en-US=true`, `ru-RU=true`).

## Автоматические проверки
- `cargo test --workspace`: **15/15 passed** (`EgoistSwitcher`: 1, `switcher-core`: 12, `switcher-win`: 2, `Doc-tests`: 0).
- `cargo clippy --workspace --all-targets -- -D warnings`: **0 предупреждений**.
- `deslop-please --json`: **`count: 0`, `ok: true`**.

## Сквозной интерактивный тест в развёрнутом окне (`SessionId=1`, без хоткеев)
1. **`ghbdtn `** → **`"привет "`**, раскладка сменилась `0x4090409` → **`0x4190419`**.
2. **`ghbdtn`** + пауза без пробела → **`"привет"`**.
3. **`rfr-nj `** → **`"как-то "`**.
4. **`ghbdtn/ `** → **`"привет. "`**.
5. **`discord `** → **`"discord "`**.
