//! The window's three columns (ui/columns.slint): how wide the tree down the left
//! and the player down the right are, as last dragged, kept on this computer alone (a phone has
//! no columns: the key is not one data/sync-settings.json lists, so it never travels).

use slint::ComponentHandle;

use crate::{AppWindow, Columns, settings};

/// The key the two widths are kept under: `<tree>,<player>` in the window's units.
pub const KEY: &str = "desktop:columns";

/// The two widths kept in [kept], where it reads as two of them.
pub fn read(kept: Option<&str>) -> Option<(f32, f32)> {
    let (nav, player) = kept?.split_once(',')?;
    let (nav, player) = (nav.trim().parse::<f32>().ok()?, player.trim().parse::<f32>().ok()?);
    (nav.is_finite() && player.is_finite() && nav > 0.0 && player > 0.0).then_some((nav, player))
}

/// The two widths as they are kept.
pub fn written(nav: f32, player: f32) -> String {
    format!("{},{}", nav.round(), player.round())
}

/// The widths kept put on [window], and each width let go of kept.
pub fn attach(window: &AppWindow) {
    let columns = window.global::<Columns>();
    if let Some((nav, player)) = read(settings::read(KEY).as_deref()) {
        columns.set_nav_width(nav);
        columns.set_player_width(player);
    }
    let weak = window.as_weak();
    columns.on_kept(move || {
        if let Some(window) = weak.upgrade() {
            let columns = window.global::<Columns>();
            settings::write(KEY, &written(columns.get_nav_width(), columns.get_player_width()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widths_read_back_as_written() {
        assert_eq!(read(Some(&written(248.4, 360.0))), Some((248.0, 360.0)));
        assert_eq!(read(Some("x,3")), None);
        assert_eq!(read(Some("-4,300")), None);
        assert_eq!(read(None), None);
    }
}

/// Makes [window] as large as gives its page, between the two columns as they start, [width] by
/// [height]: for a test that was written for the page being the whole window.
#[cfg(test)]
pub fn page_size(window: &AppWindow, width: f32, height: f32) {
    let columns = window.global::<Columns>();
    window.window().set_size(slint::LogicalSize::new(width + columns.get_nav_width() + columns.get_player_width(), height));
}
