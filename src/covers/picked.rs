//! A picture somebody chose of their own (the phone's ImagePicker, `pickImageAsync`): a list's
//! picture, a song's cover chosen on its details, one cover for songs chosen together. Kept in
//! the app's artwork folder as the phone keeps it, so that the shared database points at a copy
//! of the app's own and the original can go.

use std::path::{Path, PathBuf};

/// The longest edge a picture chosen is kept at (ImagePicker.MAX_EDGE): covers are drawn at the
/// head's size at the largest, and a photograph would be kept whole for it.
const PICTURE_EDGE: u32 = 1_200;
/// How a picture chosen is kept, as the phone keeps it (Bitmap.compress JPEG at 90).
const PICTURE_QUALITY: u8 = 90;

/// The kinds of file offered in the system's dialog for a picture.
pub const KINDS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];

/// [source] copied into [folder] as the phone's ImagePicker.adopt keeps a picture chosen: named
/// after the SHA-256 of the bytes picked (the same picture twice is one file), decoded and made
/// no longer than [PICTURE_EDGE] on its longest edge, written as JPEG; its `file://` address, or
/// none where it is no picture.
pub fn adopt(source: &Path, folder: &Path) -> Option<String> {
    let bytes = std::fs::read(source).ok()?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
    let name: String = digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    let target: PathBuf = folder.join(format!("{name}.jpg"));
    let address = |path: &Path| url::Url::from_file_path(path).ok().map(String::from);
    if std::fs::metadata(&target).is_ok_and(|kept| kept.is_file() && kept.len() > 0) {
        return address(&target);
    }
    let picture = image::load_from_memory(&bytes).ok()?;
    let longest = picture.width().max(picture.height());
    let picture = if longest > PICTURE_EDGE {
        let scale = PICTURE_EDGE as f64 / longest as f64;
        let width = ((picture.width() as f64 * scale) as u32).max(1);
        let height = ((picture.height() as f64 * scale) as u32).max(1);
        picture.resize_exact(width, height, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    std::fs::create_dir_all(folder).ok()?;
    let mut written = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut written, PICTURE_QUALITY);
    picture.to_rgb8().write_with_encoder(encoder).ok()?;
    // Through a file beside it, so that the name exists only once there is all of it behind it.
    let part = folder.join(format!("{name}.jpg.part"));
    std::fs::write(&part, &written).ok()?;
    std::fs::rename(&part, &target).ok()?;
    address(&target)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture chosen is kept as the phone keeps one: under the SHA-256 of what was picked, as
    /// JPEG, no longer than its longest edge allows; the same picture twice is the one file; what
    /// is no picture is kept nowhere.
    #[test]
    fn keeps_a_picture_as_the_phone_does() {
        let home = std::env::temp_dir().join(format!("jukebox-adopt-{}", std::process::id()));
        let folder = home.join("album-artwork");
        let source = home.join("wide.png");
        std::fs::create_dir_all(&home).unwrap();
        image::RgbImage::from_pixel(2400, 600, image::Rgb([200, 40, 40])).save(&source).unwrap();
        let bytes = std::fs::read(&source).unwrap();
        let name: String = ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let uri = adopt(&source, &folder).unwrap();
        let kept = folder.join(format!("{name}.jpg"));
        assert_eq!(uri, url::Url::from_file_path(&kept).unwrap().to_string());
        let read = image::open(&kept).unwrap();
        assert_eq!((read.width(), read.height()), (1200, 300));
        assert_eq!(adopt(&source, &folder).unwrap(), uri);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        let text = home.join("words.png");
        std::fs::write(&text, "no picture").unwrap();
        assert_eq!(adopt(&text, &folder), None);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
