//! Parsing for drag-and-drop and clipboard file lists: `text/uri-list` (RFC 2483) and GNOME's
//! `x-special/gnome-copied-files`. Only `file:` URIs naming an absolute local path are accepted.
use cosmic::iced::clipboard::mime::AllowedMimeTypes;
use std::{borrow::Cow, ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

pub const URI_LIST: &str = "text/uri-list";
pub const GNOME_COPIED: &str = "x-special/gnome-copied-files";
/// Maximum files accepted per drop or paste (longer lists are refused rather than truncated).
pub const MAX_FILES: usize = 100;

/// Raw file-list bytes read from the clipboard for [`paths`].
pub struct Copied(pub Vec<u8>);

impl AllowedMimeTypes for Copied {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec![URI_LIST.to_owned(), GNOME_COPIED.to_owned()])
    }
}

impl TryFrom<(Vec<u8>, String)> for Copied {
    type Error = ();
    fn try_from((data, _): (Vec<u8>, String)) -> Result<Self, ()> {
        Ok(Self(data))
    }
}

/// Extract local file paths in order, skipping non-file entries (web URLs, remote hosts, GNOME's copy/cut header).
pub fn paths(data: &[u8]) -> Result<Vec<PathBuf>, String> {
    let text = std::str::from_utf8(data).map_err(|_| "The file list could not be read.".to_owned())?;
    // One past the limit is enough to refuse, without decoding the rest of a huge list.
    let paths: Vec<PathBuf> =
        text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(local).take(MAX_FILES + 1).collect();
    if paths.len() > MAX_FILES {
        return Err(format!("At most {MAX_FILES} files can be sent at a time."));
    }
    Ok(paths)
}

/// Parse and percent-decode a local `file:///path` or `file://localhost/path` URI.
fn local(uri: &str) -> Option<PathBuf> {
    let (scheme, rest) = uri.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let path = match rest.strip_prefix("//") {
        Some(rest) => {
            let (host, path) = rest.split_at(rest.find('/')?);
            (host.is_empty() || host.eq_ignore_ascii_case("localhost")).then_some(path)?
        }
        None => rest,
    };
    // Reject bare query or fragment delimiters, which are invalid in encoded file URIs.
    if !path.starts_with('/') || path.contains(['?', '#']) {
        return None;
    }
    let bytes = decode(path)?;
    (!bytes.contains(&0)).then(|| PathBuf::from(OsString::from_vec(bytes)))
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            // Exactly two hex digits (from_str_radix would also take a sign, as in `%+f`).
            let digit = |b: Option<u8>| char::from(b?).to_digit(16);
            out.push((digit(bytes.next())? * 16 + digit(bytes.next())?) as u8);
        } else {
            out.push(b);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<String> {
        paths(text.as_bytes()).unwrap().iter().map(|p| p.display().to_string()).collect()
    }

    #[test]
    fn reads_local_files_in_order_and_decodes_them() {
        let list = "# from Files\r\nfile:///tmp/a.png\r\nFILE://LocalHost/tmp/My%20Shot%20%C3%A9.png\r\n\r\nfile:/tmp/c\n";
        assert_eq!(read(list), ["/tmp/a.png", "/tmp/My Shot é.png", "/tmp/c"]);
    }

    #[test]
    fn skips_what_is_not_a_file_here() {
        let list = "copy\nhttps://example.com/a.png\nfile://otherbox/tmp/a\nfile:///tmp/q?x=1\nfile:///tmp/f#top\n\
                    file://tmp\nfile:relative\nfile:///tmp/bad%zz\nfile:///tmp/cut%2\nfile:///tmp/sign%+f\nfile:///tmp/nul%00x\nfile:///tmp/ok";
        assert_eq!(read(list), ["/tmp/ok"], "GNOME's copy line, web links and malformed entries are left out");
    }

    #[test]
    fn a_non_utf8_name_survives_decoding() {
        let path = &paths(b"file:///tmp/%FF.bin").unwrap()[0];
        assert_eq!(path.as_os_str().as_encoded_bytes(), b"/tmp/\xFF.bin");
    }

    #[test]
    fn refuses_unreadable_or_overlong_lists() {
        assert!(paths(b"file:///tmp/\xFF").is_err());
        let many = (0..=MAX_FILES).map(|i| format!("file:///tmp/{i}\n")).collect::<String>();
        assert_eq!(paths(many.as_bytes()).unwrap_err(), "At most 100 files can be sent at a time.");
        assert_eq!(paths(b"").unwrap(), Vec::<PathBuf>::new());
    }
}
