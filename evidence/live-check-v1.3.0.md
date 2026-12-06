# Живая проверка Egoist Switcher v1.3.0 (2026-12-06)

## Среда и ресурсы
- **Установленный бинарник:** `C:\Users\Egoist\AppData\Local\Programs\EgoistSwitcher\EgoistSwitcher.exe`
- **Версия CLI (`--version`):** `Egoist Switcher 1.3.0`
- **Активный процесс (`SessionId=1`):** `PID 8580`, `PrivateMB = 5.66–5.89 MB`.
- **Системные словари:** `Windows ISpellChecker` (`en-US=true`, `ru-RU=true`).

## Автоматические проверки
- `cargo test --workspace`: **15/15 passed** (`EgoistSwitcher`: 1, `switcher-core`: 12, `switcher-win`: 2, `Doc-tests`: 0).
- `cargo clippy --workspace --all-targets -- -D warnings`: **0 предупреждений**.
- `deslop-please --json`: **`count: 0`, `ok: true`**.

## Проверка CLI `--check` (20 контрольных слов)
`vlf -> мда`, `e; -> уж`, `nj; -> тож`, `pf -> за`, `bp -> из`, `ns -> ты`, `ds -> вы`, `ult -> где`, `ofc -> щас`, `tot -> еще`, `ghbdnt -> привте`, `rfrjqnj -> какойто`, `ytf -> неа`, `dfot -> ваще`, `djot -> воще`, `bpb -> изи`, `gjy -> пон`, `rjhjx -> короч`, `deepseek -> [оставить как есть]`, `kubernetes -> [оставить как есть]`.

## Сквозной интерактивный тест в развёрнутом окне (`SessionId=1`, без хоткеев)
1. **`vlf e;`** → **`"мда уж"`** (автозамена `vlf ` → `мда `, переключение на RU и ввод `уж`).
2. **`e;`** без пробела на паузе 450 мс → **`"уж"`**.
3. **`ult ns `** (быстрая слепая печать 25 мс/клавиша!) → **`"где ты "`**.
4. **`pf xtv `** → **`"за чем "`**.
5. **`ghbdnt `** (опечатка без словаря!) → **`"привте "`**.
6. **`deepseek kubernetes `** → **`"deepseek kubernetes "`**.
