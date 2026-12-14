//! Clipboard raster image validation for uploads when no copied files or text are present.
//! Untrusted bytes must match their declared format signature and stay within the size limit.
use cosmic::iced::clipboard::mime::AllowedMimeTypes;
use std::borrow::Cow;

/// Maximum accepted clipboard image size (64 MB).
pub const MAX_BYTES: usize = 64 << 20;
const UNREADABLE: &str = "The copied image could not be read.";

type Format = (&'static [&'static str], &'static str, fn(&[u8]) -> bool);

/// Supported image formats in Rex's preference order.
const FORMATS: [Format; 7] = [
    (&["image/png", "image/x-png"], "clipboard.png", |b| b.starts_with(b"\x89PNG\r\n\x1a\n")),
    (&["image/webp"], "clipboard.webp", |b| b.len() >= 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP"),
    (&["image/jpeg", "image/jpg"], "clipboard.jpg", |b| b.starts_with(&[0xFF, 0xD8, 0xFF])),
    (&["image/gif"], "clipboard.gif", |b| b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")),
    (&["image/bmp", "image/x-ms-bmp"], "clipboard.bmp", |b| b.starts_with(b"BM")),
    (&["image/tiff"], "clipboard.tiff", |b| b.starts_with(b"II*\0") || b.starts_with(b"MM\0*")),
    (&["image/avif"], "clipboard.avif", |b| b.len() >= 12 && &b[4..8] == b"ftyp" && matches!(&b[8..12], b"avif" | b"avis")),
];

/// Raw bytes and MIME type read for the first matching clipboard image format.
#[derive(Clone)]
pub struct Offered {
    mime: String,
    bytes: Vec<u8>,
}

impl AllowedMimeTypes for Offered {
    fn allowed() -> Cow<'static, [String]> {
        FORMATS.iter().flat_map(|(mimes, ..)| mimes.iter().map(|m| (*m).to_owned())).collect()
    }
}

impl TryFrom<(Vec<u8>, String)> for Offered {
    type Error = ();
    fn try_from((bytes, mime): (Vec<u8>, String)) -> Result<Self, ()> {
        Ok(Self { mime, bytes })
    }
}

impl Offered {
    /// Validate magic bytes and size limit, returning `(filename, bytes)`.
    pub fn image(self) -> Result<(&'static str, Vec<u8>), String> {
        let known = FORMATS.iter().find(|(mimes, ..)| mimes.contains(&self.mime.as_str()));
        let (_, name, starts) = known.ok_or_else(|| UNREADABLE.to_owned())?;
        if self.bytes.len() > MAX_BYTES {
            return Err(format!("The copied image is larger than {} MB.", MAX_BYTES >> 20));
        }
        if !starts(&self.bytes) {
            return Err(UNREADABLE.to_owned());
        }
        Ok((name, self.bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(mime: &str, bytes: &[u8]) -> Result<(&'static str, Vec<u8>), String> {
        Offered::try_from((bytes.to_vec(), mime.to_owned())).unwrap().image()
    }

    #[test]
    fn names_each_format_as_rex_does_in_its_order() {
        let allowed = Offered::allowed();
        assert_eq!(&allowed[..3], ["image/png", "image/x-png", "image/webp"], "PNG first, as Rex prefers");
        assert_eq!(offered("image/png", b"\x89PNG\r\n\x1a\nrest").unwrap().0, "clipboard.png");
        assert_eq!(offered("image/jpg", &[0xFF, 0xD8, 0xFF, 0xE0]).unwrap().0, "clipboard.jpg");
        assert_eq!(offered("image/webp", b"RIFF\0\0\0\0WEBPVP8 ").unwrap().0, "clipboard.webp");
        assert_eq!(offered("image/avif", b"\0\0\0\x1cftypavif").unwrap().0, "clipboard.avif");
        assert_eq!(offered("image/tiff", b"MM\0*").unwrap().0, "clipboard.tiff");
    }

    #[test]
    fn refuses_bytes_that_are_not_the_image_they_claim() {
        assert!(offered("image/png", b"GIF89a").is_err());
        assert!(offered("image/png", b"").is_err());
        assert!(offered("image/webp", b"RIFF").is_err(), "too short to say");
        assert!(offered("text/plain", b"\x89PNG\r\n\x1a\n").is_err(), "not an image type");
        let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
        big.resize(MAX_BYTES + 1, 0);
        assert_eq!(offered("image/png", &big).unwrap_err(), "The copied image is larger than 64 MB.");
    }
}
