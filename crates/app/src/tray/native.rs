//! The tray of Windows and macOS: Slint's own SystemTrayIcon (ui/tray.slint `JukeboxTray`), its
//! icon the app's picture, a click on it the window shown or put away, its menu the model's.
//! Built on Linux too, where the app is its own StatusNotifierItem (sni.rs), so that what is only
//! run elsewhere is still read by the compiler here.

#![cfg_attr(target_os = "linux", allow(dead_code))]

use slint::{ComponentHandle, ModelRc, VecModel};

use super::model::{self, Act, Item};
use crate::{AppWindow, JukeboxTray, TrayLine};

pub struct Native {
    tray: JukeboxTray,
}

impl Native {
    /// The icon in the tray, its presses going to [window]; none where the system has no tray.
    pub fn start(window: &AppWindow) -> Option<Native> {
        let tray = JukeboxTray::new().map_err(|error| eprintln!("no tray: {error}")).ok()?;
        tray.set_name("Jukebox".into());
        let weak = window.as_weak();
        tray.on_pressed(move || {
            if let Some(window) = weak.upgrade() {
                super::clicked(&window, None);
            }
        });
        let weak = window.as_weak();
        tray.on_chose(move |place| {
            if let (Some(window), Some(act)) = (weak.upgrade(), Act::at(place)) {
                super::act(&window, act, None);
            }
        });
        Some(Native { tray })
    }
}

impl super::Drawn for Native {
    fn draw(&self, items: &[Item], tooltip: &(String, String)) {
        let line = |item: &Item| match item {
            Item::Song(named) => TrayLine { label: named.as_str().into(), enabled: false, act: 0 },
            Item::Does { label, act, enabled } => TrayLine { label: label.as_str().into(), enabled: *enabled, act: act.place() },
            Item::Rule => TrayLine::default(),
        };
        let mut groups = model::groups(items);
        let foot = groups.pop().unwrap_or_default();
        let middle = groups.pop().unwrap_or_default();
        let head: Vec<Item> = groups.into_iter().flatten().collect();
        let lines = |group: &[Item]| ModelRc::new(VecModel::from(group.iter().map(line).collect::<Vec<_>>()));
        self.tray.set_head(lines(&head));
        self.tray.set_middle(lines(&middle));
        self.tray.set_foot(lines(&foot));
        let (name, song) = tooltip;
        self.tray.set_said(if song.is_empty() { name.clone() } else { format!("{name}\n{song}") }.into());
    }

    /// Slint's icon is there from when it is made; a system without a tray would have refused it.
    fn shown(&self) -> bool {
        true
    }
}
