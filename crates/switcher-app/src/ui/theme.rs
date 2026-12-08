//! Единая тёмная палитра Egoist DS (режим Lagom) поверх Windows 11 Acrylic.
//! Значения соответствуют `tokens/tokens.json` v1.2.0 и совпадают с Egoist Display и Egoist Battery.

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

pub const fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    rgba(r, g, b, 1.0)
}

/// Глубокая база `graphite-900` (`#0E0E0F`).
pub const BG_DEEP: D2D1_COLOR_F = rgb(14, 14, 15);
/// Плотная тёпло-графитовая вуаль поверх системного Acrylic DWM (`#0E0E0F` @ 88% -> визуально `#141416`).
pub const BG_GLASS_TINT: D2D1_COLOR_F = rgba(14, 14, 15, 0.88);
/// Фоллбэк без системного Acrylic — `surface-1` / `graphite-850` (`#141416`).
pub const BG_SURFACE: D2D1_COLOR_F = rgb(20, 20, 22);
/// Ступень чипов и активных переключателей — `surface-2` / `graphite-800` (`#1C1C1E`).
pub const SURFACE_2: D2D1_COLOR_F = rgb(28, 28, 30);
/// Ступень наведения на приподнятые элементы — `surface-3` / `graphite-700` (`#26262A`).
pub const SURFACE_3: D2D1_COLOR_F = rgb(38, 38, 42);

/// Мягкий hover для призрачных кнопок и строк (`#14EDEBE6`, как в меню «Пуск»).
pub const BG_HOVER: D2D1_COLOR_F = rgba(237, 235, 230, 0.08);
/// Контур карточек и чипов — `line` / `graphite-700` (`#26262A`).
pub const LINE: D2D1_COLOR_F = rgb(38, 38, 42);
/// Усиленный контур при наведении — `line-strong` / `graphite-600` (`#3A3A3D`).
pub const LINE_STRONG: D2D1_COLOR_F = rgb(58, 58, 61);
/// Внутренний разделитель внутри поверхности.
pub const DIVIDER: D2D1_COLOR_F = rgba(237, 235, 230, 0.085);

/// Основной текст — `graphite-100` (`#EDEBE6`).
pub const TEXT_PRIMARY: D2D1_COLOR_F = rgb(237, 235, 230);
/// Вторичный текст — `graphite-300` (`#B5B3AD`).
pub const TEXT_SECONDARY: D2D1_COLOR_F = rgb(181, 179, 173);
/// Подписи и метаданные — `graphite-400` (`#8C8A85`).
pub const TEXT_MUTED: D2D1_COLOR_F = rgb(140, 138, 133);
/// Приглушённый цвет для светлой темы — `graphite-500` (`#646460`).
pub const TEXT_FAINT: D2D1_COLOR_F = rgb(100, 100, 96);

/// Семантика активного состояния — `success-500` (`#6FD08C`).
pub const SUCCESS: D2D1_COLOR_F = rgb(111, 208, 140);
/// Семантика опасного действия — `danger-500` (`#FF5A4E`).
pub const RED: D2D1_COLOR_F = rgb(255, 90, 78);
/// Мягкая подложка опасного действия при наведении.
pub const RED_SOFT: D2D1_COLOR_F = rgba(255, 90, 78, 0.14);

/// Цвет тонкой DWM-рамки окна Win11 в формате `0x00BBGGRR` (`#26262A` = `--line`).
pub const DWM_BORDER_COLORREF: u32 = 0x002A_2626;

/// Контрастный цвет монохромной векторной иконки на панели задач с учётом темы Windows.
pub fn taskbar_fg(light_taskbar: bool) -> D2D1_COLOR_F {
    if light_taskbar {
        BG_DEEP
    } else {
        TEXT_PRIMARY
    }
}

/// Приглушённый цвет иконки на панели задач для состояния паузы.
pub fn taskbar_muted(light_taskbar: bool) -> D2D1_COLOR_F {
    if light_taskbar {
        TEXT_FAINT
    } else {
        TEXT_MUTED
    }
}
