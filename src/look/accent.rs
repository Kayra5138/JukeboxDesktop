//! The system's own accent colour, for System colours (look::worked): where the phone asks
//! Android for the ramps it made from the wallpaper, the desktop asks the system for the one
//! colour its own controls are drawn in, and makes the ramps from it as Android does. On Linux the
//! XDG portal's `accent-color` (GNOME, Plasma 6 and the rest), else Plasma's own setting in
//! kdeglobals; on Windows the accent of the window frames; on macOS the accent chosen in System
//! Settings. None where the system says nothing: the theme is then the default of its side.

use crate::colour::to_hex;

/// The accent colour as `#rrggbb`, asked of the system now; none where it has none to give.
pub fn system_accent() -> Option<String> {
    asked()
}

#[cfg(target_os = "linux")]
fn asked() -> Option<String> {
    portal().or_else(|| {
        let home = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config")))?;
        kde_accent(&std::fs::read_to_string(home.join("kdeglobals")).ok()?)
    })
}

/// The portal's `org.freedesktop.appearance` `accent-color`: red, green and blue from nought to
/// one, any of them outside that when the desktop has none set.
#[cfg(target_os = "linux")]
fn portal() -> Option<String> {
    use dbus::arg::{RefArg, Variant};
    let bus = dbus::blocking::Connection::new_session().ok()?;
    let portal = bus.with_proxy("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", std::time::Duration::from_millis(500));
    // ReadOne, and Read on a portal older than it, which wraps the answer in one more variant.
    let read: (Variant<Box<dyn RefArg>>,) = portal
        .method_call("org.freedesktop.portal.Settings", "ReadOne", ("org.freedesktop.appearance", "accent-color"))
        .or_else(|_| portal.method_call("org.freedesktop.portal.Settings", "Read", ("org.freedesktop.appearance", "accent-color")))
        .ok()?;
    fn numbers(arg: &dyn RefArg, out: &mut Vec<f64>) {
        match arg.as_f64() {
            Some(number) => out.push(number),
            None => arg.as_iter().into_iter().flatten().for_each(|inner| numbers(inner, out)),
        }
    }
    let mut parts = Vec::new();
    numbers(&read.0.0, &mut parts);
    portal_accent(&parts)
}

/// The portal's answer read: three parts from nought to one, a colour; anything else, none.
pub fn portal_accent(parts: &[f64]) -> Option<String> {
    let [r, g, b] = parts else { return None };
    [r, g, b].iter().all(|part| (0.0..=1.0).contains(*part)).then(|| to_hex([r * 255.0, g * 255.0, b * 255.0]))
}

/// Plasma's accent in kdeglobals: `[General] AccentColor=r,g,b`, else the colour a selection is
/// drawn in, which is what Plasma's accent is when the colour scheme chooses it.
pub fn kde_accent(kdeglobals: &str) -> Option<String> {
    let mut group = "";
    let (mut accent, mut selection) = (None, None);
    for line in kdeglobals.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            group = name;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        match (group, key.trim()) {
            ("General", "AccentColor") => accent = rgb_of(value),
            ("Colors:Selection", "BackgroundNormal") => selection = rgb_of(value),
            _ => {}
        }
    }
    accent.or(selection)
}

/// `r,g,b` (and an alpha after, if any) as `#rrggbb`.
fn rgb_of(value: &str) -> Option<String> {
    let parts: Vec<f64> = value.split(',').map(|part| part.trim().parse::<u8>().map(f64::from)).collect::<Result<_, _>>().ok()?;
    matches!(parts.len(), 3 | 4).then(|| to_hex([parts[0], parts[1], parts[2]]))
}

/// Windows keeps the accent of the window frames as 0xAABBGGRR (DWM's AccentColor).
#[cfg(target_os = "windows")]
fn asked() -> Option<String> {
    use std::os::windows::process::CommandExt;
    // No console window flashed up for it (CREATE_NO_WINDOW).
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Microsoft\Windows\DWM", "/v", "AccentColor"])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    windows_accent(&String::from_utf8_lossy(&out.stdout))
}

/// `reg query`'s answer read: the value's `0xAABBGGRR`.
pub fn windows_accent(answer: &str) -> Option<String> {
    let word = answer.lines().find(|line| line.contains("AccentColor"))?.split_whitespace().last()?;
    let value = u32::from_str_radix(word.trim_start_matches("0x"), 16).ok()?;
    let part = |shift: u32| f64::from((value >> shift) & 0xff);
    Some(to_hex([part(0), part(8), part(16)]))
}

#[cfg(target_os = "macos")]
fn asked() -> Option<String> {
    let out = std::process::Command::new("defaults").args(["read", "-g", "AppleAccentColor"]).output().ok()?;
    // Never set: the blue of "multicolour", the default.
    Some(mac_accent(out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).as_deref()))
}

/// macOS's accent by its number (`AppleAccentColor`), as its controls draw it
/// (NSColor.controlAccentColor); none written, the default blue.
pub fn mac_accent(number: Option<&str>) -> String {
    match number.and_then(|n| n.parse::<i32>().ok()) {
        Some(-1) => "#8c8c8c",
        Some(0) => "#ff5257",
        Some(1) => "#f7821b",
        Some(2) => "#ffc600",
        Some(3) => "#62ba46",
        Some(5) => "#a550a7",
        Some(6) => "#f74f9e",
        _ => "#007aff",
    }
    .to_string()
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn asked() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plasmas_accent_is_read_from_kdeglobals() {
        let file = "[Colors:Selection]\nBackgroundNormal=61,174,233\n\n[General]\nAccentColor=184,51,106\nColorScheme=BreezeDark\n";
        assert_eq!(kde_accent(file).as_deref(), Some("#b8336a"));
        // Chosen by the colour scheme: the selection's colour.
        assert_eq!(kde_accent("[Colors:Selection]\nBackgroundNormal=61,174,233\n[General]\nName=x").as_deref(), Some("#3daee9"));
        assert_eq!(kde_accent("[General]\nAccentColor=nonsense"), None);
        assert_eq!(kde_accent(""), None);
    }

    #[test]
    fn the_portals_accent_is_three_parts_from_nought_to_one() {
        assert_eq!(portal_accent(&[1.0, 0.5, 0.0]).as_deref(), Some("#ff8000"));
        // None set: outside the range.
        assert_eq!(portal_accent(&[-1.0, -1.0, -1.0]), None);
        assert_eq!(portal_accent(&[0.2, 0.2]), None);
    }

    #[test]
    fn windows_and_macos_say_theirs_in_their_own_way() {
        let reg = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\DWM\r\n    AccentColor    REG_DWORD    0xffd77800\r\n\r\n";
        assert_eq!(windows_accent(reg).as_deref(), Some("#0078d7"));
        assert_eq!(windows_accent("ERROR: nothing"), None);
        assert_eq!(mac_accent(Some("5")), "#a550a7");
        assert_eq!(mac_accent(None), "#007aff");
    }
}
