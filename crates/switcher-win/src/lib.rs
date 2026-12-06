//! Платформенный слой Windows для Egoist Switcher: системный ISpellChecker,
//! определение контекста окна, глобальный хук клавиатуры, SendInput и автозапуск.

pub mod autostart;
pub mod context;
pub mod hook;
pub mod logging;
pub mod replacer;
pub mod spellcheck;

pub use hook::{EngineService, HookStatus};
pub use spellcheck::WindowsSpellOracle;
