//! Terminal link detection and opening.
//!
//! Only web and mail schemes (`https`, `http`, `ftp`, `mailto`) are allowed. Output can come
//! from any machine, so `file:` and other local or arbitrary handlers never open.
use crate::Frame;
use std::process::{Command, Stdio};

const SCHEMES: [&str; 4] = ["https", "http", "ftp", "mailto"];

/// A link span in frame `(col, row)` coordinates (may wrap across rows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Normalized by the URL parser (ASCII, no control characters).
    pub uri: String,
    pub start: (u16, u16),
    pub end: (u16, u16),
}

impl Frame {
    /// Return the link at `(col, row)`, preferring OSC 8 hyperlinks over plain URLs.
    pub fn link_at(&self, col: u16, row: u16) -> Option<Link> {
        let cols = usize::from(self.0.cols.max(1));
        if col >= self.0.cols {
            return None;
        }
        let link = self.0.link_at(usize::from(row) * cols + usize::from(col))?;
        // Without file or app options the core finds only web and mail links.
        let rex_rune::links::Target::Url(uri) = link.target else { return None };
        let at = |i: usize| ((i % cols) as u16, (i / cols) as u16);
        Some(Link { uri, start: at(link.start), end: at(link.end) })
    }
}

fn openable(uri: &str) -> Option<url::Url> {
    url::Url::parse(uri).ok().filter(|u| SCHEMES.contains(&u.scheme()))
}

/// Open a link with `xdg-open` after re-checking its scheme.
pub async fn open_link(uri: String) -> Result<(), String> {
    let url = openable(&uri).ok_or_else(|| "only web and mail links open".to_owned())?;
    let (done, wait) = flume::bounded(1);
    std::thread::Builder::new()
        .name("cosmic-rex-open-link".into())
        .spawn(move || {
            // Passed as a single argument that always starts with an allowed scheme, never '-'.
            let status = Command::new("xdg-open")
                .arg(url.as_str())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = done.send(match status {
                Ok(s) if s.success() => Ok(()),
                Ok(s) => Err(s.to_string()),
                Err(e) => Err(e.to_string()),
            });
        })
        .map_err(|e| e.to_string())?;
    wait.recv_async().await.unwrap_or_else(|_| Err("the opener stopped".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ghostty_vt::{Terminal, terminal::Options};
    use rex_rune::terminal::Renderer;
    use std::sync::Arc;

    fn frame(cols: u16, text: &str) -> Frame {
        let mut terminal = Terminal::new(Options { cols, rows: 4, max_scrollback: 0 }).unwrap();
        terminal.vt_write(text.as_bytes());
        Frame(Arc::new(Renderer::new().unwrap().frame(&terminal).unwrap()))
    }

    #[test]
    fn a_written_url_is_found_without_its_trailing_punctuation_and_across_a_wrap() {
        let f = frame(20, "see https://example.com/a.");
        let link = f.link_at(6, 0).unwrap();
        assert_eq!((link.uri.as_str(), link.start, link.end), ("https://example.com/a", (4, 0), (4, 1)));
        assert_eq!(f.link_at(5, 1), None, "the full stop is not part of it");
        assert_eq!(f.link_at(2, 0), None);
        assert_eq!(f.link_at(20, 0), None, "past the last column");
        let f = frame(60, "(mailto:me@example.org) ftp://files.example/x)");
        assert_eq!(f.link_at(3, 0).unwrap().uri, "mailto:me@example.org");
        assert_eq!(f.link_at(30, 0).unwrap().uri, "ftp://files.example/x");
    }

    #[test]
    fn a_program_link_wins_over_its_text_and_other_schemes_are_not_links() {
        let f = frame(40, "\x1b]8;;https://real.example/\x1b\\https://shown.example\x1b]8;;\x1b\\ end");
        let link = f.link_at(0, 0).unwrap();
        assert_eq!((link.uri.as_str(), link.start, link.end), ("https://real.example/", (0, 0), (20, 0)));
        let f = frame(40, "\x1b]8;;file:///etc/passwd\x1b\\https://looks.safe\x1b]8;;\x1b\\");
        assert_eq!(f.link_at(3, 0), None, "a program link that may not open hides its text");
        assert_eq!(frame(40, "file:///etc/passwd ssh://host").link_at(2, 0), None);
    }

    #[test]
    fn only_web_and_mail_links_may_open() {
        for ok in ["https://example.com", "HTTP://Example.com/x y", "ftp://a.example", "mailto:a@b.example"] {
            assert!(openable(ok).is_some(), "{ok}");
        }
        for no in ["file:///etc/passwd", "ssh://host", "javascript:alert(1)", "-x", "", "vscode://open"] {
            assert!(openable(no).is_none(), "{no}");
        }
        let normalised = openable("https://example.com/a\tb\n").unwrap();
        assert!(!normalised.as_str().chars().any(char::is_control));
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let refused = runtime.block_on(open_link("file:///etc/passwd".into()));
        assert_eq!(refused, Err("only web and mail links open".to_owned()));
    }
}
