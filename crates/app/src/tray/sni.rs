//! The tray of Linux: the app is a StatusNotifierItem on the session's bus (ksni), which Plasma,
//! and GNOME with its AppIndicator extension, show in their trays. Its icon is named rather than
//! drawn, `jukebox-desktop` as the app's installed icon is, so that a theme with its own (a
//! white mark) shows that one and others the app's colours; the app's own pictures go with it for
//! a desktop where the name finds nothing. A left click shows the window or puts it away, the
//! middle click plays or pauses, the wheel turns the app's volume, and the menu is the model's.
//! ksni answers the bus on a thread of its own: what is pressed is handed to the window's thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, Orientation, ToolTip};

use super::model::{self, Act, Item};
use crate::AppWindow;

/// The icon's name, the installed app's (packaging/icons, scripts/install-icon.sh).
const ICON: &str = "jukebox-desktop";

/// What the bus is told, kept by ksni on its thread and changed from the window's.
struct Published {
    id: String,
    title: String,
    items: Vec<Item>,
    tooltip: (String, String),
    pictures: Vec<Icon>,
    window: slint::Weak<AppWindow>,
    /// The wheel's turn not yet come to a notch.
    wheel: i32,
    /// Whether a tray shows the icon now: the watcher can go and come back (Plasma restarted).
    shown: Arc<AtomicBool>,
}

/// Hands [work] to the window's thread, with the window if it is still there.
fn on_window(window: &slint::Weak<AppWindow>, work: impl FnOnce(&AppWindow) + Send + 'static) {
    let window = window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(window) = window.upgrade() {
            work(&window);
        }
    });
}

impl ksni::Tray for Published {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn icon_name(&self) -> String {
        ICON.into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.pictures.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        let (title, description) = self.tooltip.clone();
        ToolTip { icon_name: ICON.into(), title, description, ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        // The token the desktop gives a click to bring a window to the front with (Wayland's
        // xdg-activation), where it has come with the click.
        let token = ksni::current_xdg_activation_token();
        on_window(&self.window, move |window| super::clicked(window, token));
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        on_window(&self.window, |window| super::act(window, Act::Toggle, None));
    }

    fn scroll(&mut self, delta: i32, orientation: Orientation) {
        if orientation != Orientation::Vertical {
            return;
        }
        let notches = model::notches(&mut self.wheel, delta);
        if notches != 0 {
            on_window(&self.window, move |_| super::turned(notches));
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.items
            .iter()
            .map(|item| match item {
                Item::Song(named) => StandardItem { label: named.clone(), enabled: false, ..Default::default() }.into(),
                Item::Rule => MenuItem::Separator,
                Item::Does { label, act, enabled } => {
                    let act = *act;
                    StandardItem {
                        label: label.clone(),
                        enabled: *enabled,
                        activate: Box::new(move |tray: &mut Self| {
                            let token = ksni::current_xdg_activation_token();
                            on_window(&tray.window, move |window| super::act(window, act, token));
                        }),
                        ..Default::default()
                    }
                    .into()
                }
            })
            .collect()
    }

    fn watcher_online(&self) {
        self.shown.store(true, Ordering::Release);
    }

    /// The tray gone (Plasma restarting, the extension turned off): the item stays on the bus to
    /// be shown again when a tray comes back, and until then closing the window ends the app.
    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        self.shown.store(false, Ordering::Release);
        true
    }
}

pub struct Sni {
    handle: Handle<Published>,
    shown: Arc<AtomicBool>,
}

impl Sni {
    /// The item on the bus, its presses going to [window]; none where no tray takes it (a
    /// desktop without one, no session bus). [apart] names a run kept apart from the user's data
    /// (JUKEBOX_DATA_DIR), whose icon must not pass for the app's own.
    pub fn start(window: &AppWindow, apart: Option<&str>) -> Option<Sni> {
        use slint::ComponentHandle;
        let shown = Arc::new(AtomicBool::new(true));
        let (id, title) = match apart {
            Some(name) => (format!("{ICON}-{name}"), format!("Jukebox ({name})")),
            None => (ICON.to_string(), "Jukebox".to_string()),
        };
        let item = Published {
            id,
            title,
            items: Vec::new(),
            tooltip: model::tooltip(None),
            pictures: pictures(),
            window: window.as_weak(),
            wheel: 0,
            shown: shown.clone(),
        };
        match item.spawn() {
            Ok(handle) => Some(Sni { handle, shown }),
            Err(error) => {
                eprintln!("no tray: {error}");
                None
            }
        }
    }
}

impl super::Drawn for Sni {
    fn draw(&self, items: &[Item], tooltip: &(String, String)) {
        let (items, tooltip) = (items.to_vec(), tooltip.clone());
        self.handle.update(move |item| {
            item.items = items;
            item.tooltip = tooltip;
        });
    }

    fn shown(&self) -> bool {
        self.shown.load(Ordering::Acquire) && !self.handle.is_closed()
    }
}

impl Drop for Sni {
    /// The icon taken off the tray at once as the app ends, rather than when the bus notices.
    fn drop(&mut self) {
        self.handle.shutdown().wait();
    }
}

/// The app's own pictures, small to large, as the bus carries them (ARGB, big-endian), for a
/// desktop whose theme has no icon by the name.
fn pictures() -> Vec<Icon> {
    let files: [&[u8]; 3] = [
        include_bytes!("../../../../packaging/icons/16x16.png"),
        include_bytes!("../../../../packaging/icons/32x32.png"),
        include_bytes!("../../../../packaging/icons/64x64.png"),
    ];
    files
        .iter()
        .filter_map(|file| image::load_from_memory_with_format(file, image::ImageFormat::Png).ok())
        .map(|picture| {
            let rgba = picture.to_rgba8();
            let (width, height) = rgba.dimensions();
            let mut data = rgba.into_raw();
            for pixel in data.chunks_exact_mut(4) {
                pixel.rotate_right(1);
            }
            Icon { width: width as i32, height: height as i32, data }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// The pictures read, each as ARGB: the alpha first.
    #[test]
    fn the_pictures_are_argb() {
        let pictures = super::pictures();
        assert_eq!(pictures.iter().map(|icon| icon.width).collect::<Vec<_>>(), [16, 32, 64]);
        let rgba = image::load_from_memory(include_bytes!("../../../../packaging/icons/16x16.png")).unwrap().to_rgba8();
        let [r, g, b, a] = rgba.get_pixel(8, 8).0;
        assert_eq!(&pictures[0].data[(8 * 16 + 8) * 4..][..4], &[a, r, g, b]);
    }
}
