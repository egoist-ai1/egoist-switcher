# Живая проверка Egoist Switcher v1.1.0 (2026-12-06)

## Условия среды владельца
- **ОС:** Windows 11 с включённым автоскрытием панели задач (`HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3`, байт `8 = 3`).
- **Установленный бинарник:** `C:\Users\Egoist\AppData\Local\Programs\EgoistSwitcher\EgoistSwitcher.exe`
- **Версия CLI (`--version`):** `Egoist Switcher 1.1.0`
- **Активный процесс (`SessionId=1`):** `PID 26840`, `PrivateMB = 6.09–6.34 MB`.
- **Системные словари:** `Windows ISpellChecker` (`en-US=true`, `ru-RU=true`, прогрев при старте рабочего потока).

## Автоматические проверки сборки
- `cargo test --workspace`: **14/14 passed** (`EgoistSwitcher`: 1, `switcher-core`: 11, `switcher-win`: 2, `Doc-tests`: 0).
- `cargo clippy --workspace --all-targets -- -D warnings`: **0 предупреждений**.
- `deslop-please --json`: **`count: 0`, `ok: true`**.

## Сквозной интерактивный тест в развёрнутом окне (`SessionId=1`, без хоткеев)
Тестовое окно `System.Windows.Forms.Form` (`WindowState = Maximized`) + `TextBox`, раскладка `0x0409` (`EN`), немаркированные нажатия `SendInput` (`dwExtraInfo = 0`):

1. **Автоисправление по пробелу (`ghbdtn `):** получено **`"привет "`**, раскладка окна сменилась с `0x4090409` на **`0x4190419`**.
2. **Автоисправление по паузе 550 мс без пробела (`ghbdtn`):** получено **`"привет"`**.
3. **Сохранение реальных английских слов (`discord `):** получено **`"discord "`**.
