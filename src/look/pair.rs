//! What is chosen and the pair that follows the system's light and dark (the phone's
//! registry.ts systemThemesFrom, themeChoiceFrom, resolveTheme and index.tsx pairCrossed): the
//! choice is a theme or `system`, the pair a theme for each side, any theme either side.

/// The pair's sides before any is chosen (SYSTEM_LIGHT, SYSTEM_DARK).
pub const SYSTEM_LIGHT: &str = "light";
pub const SYSTEM_DARK: &str = "dark";

/// The app as it comes (DEFAULT_THEME_CHOICE): Night glass.
pub const DEFAULT_CHOICE: &str = "glass";

/// Following the system's light and dark, as a choice is kept.
pub const SYSTEM: &str = "system";

/// The pair kept (systemThemesFrom): a side not naming a theme is the plain one.
pub fn pair_from(light: Option<&str>, dark: Option<&str>, all: &[&str]) -> (String, String) {
    let named = |stored: Option<&str>, otherwise: &str| -> String {
        stored.filter(|id| all.contains(id)).unwrap_or(otherwise).to_string()
    };
    (named(light, SYSTEM_LIGHT), named(dark, SYSTEM_DARK))
}

/// The choice kept (themeChoiceFrom): `system`, a theme, or Night glass for anything else.
pub fn choice_from(stored: Option<&str>, all: &[&str]) -> String {
    match stored {
        Some(SYSTEM) => SYSTEM.to_string(),
        Some(id) if all.contains(&id) => id.to_string(),
        _ => DEFAULT_CHOICE.to_string(),
    }
}

/// The theme shown for [choice]: the pair's side for the system's [dark], else itself.
pub fn resolved<'a>(choice: &'a str, dark: bool, pair: &'a (String, String)) -> &'a str {
    if choice != SYSTEM {
        return choice;
    }
    if dark { &pair.1 } else { &pair.0 }
}

/// Whether a side of the pair is the other way up (pairCrossed): allowed, only said.
pub fn crossed(pair: &(String, String), dark_of: impl Fn(&str) -> bool) -> bool {
    dark_of(&pair.0) || !dark_of(&pair.1)
}
