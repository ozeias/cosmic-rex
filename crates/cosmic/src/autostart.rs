//! Open at login: this app's XDG autostart entry (`~/.config/autostart`). Turning it off marks
//! the entry `Hidden=true`, which the XDG spec reads as removed, so no file is ever deleted.
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

const FILE: &str = "io.github.ShaneBreazeale.cosmic_rex.desktop";
/// Upper bound on autostart file size we will read (larger files are ignored and treated as off).
const MAX_LEN: u64 = 64 * 1024;

/// Returns `$XDG_CONFIG_HOME/autostart/<FILE>`, falling back to `~/.config/autostart/<FILE>`
/// when unset or relative (per the XDG spec).
pub fn path() -> Option<PathBuf> {
    path_from(std::env::var_os("XDG_CONFIG_HOME"), std::env::var_os("HOME"))
}

fn path_from(config: Option<std::ffi::OsString>, home: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let absolute = |dir: std::ffi::OsString| Some(PathBuf::from(dir)).filter(|p| p.is_absolute());
    let config = config.and_then(absolute).or_else(|| home.and_then(absolute).map(|h| h.join(".config")))?;
    Some(config.join("autostart").join(FILE))
}

/// Whether the entry at `path` opens the app at login.
pub fn enabled(path: &Path) -> bool {
    let small = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_LEN);
    small && std::fs::read_to_string(path).is_ok_and(|text| opens(&text))
}

/// Atomically writes the autostart entry in its enabled or disabled state.
pub fn set(path: &Path, on: bool) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no autostart folder"))?;
    std::fs::create_dir_all(dir)?;
    // Our own fresh file, so two copies of the app never write through each other's half-done entry.
    let partial = dir.join(format!(".{FILE}.{}.partial", std::process::id()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&partial)?;
    let written = file.write_all(entry(on).as_bytes()).and_then(|()| std::fs::rename(&partial, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

fn entry(on: bool) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Cosmic Rex\nComment=Opens Cosmic Rex at login\nExec=cosmic-rex\n\
         Icon=io.github.ShaneBreazeale.cosmic_rex\nTerminal=false\nX-GNOME-Autostart-enabled={on}\nHidden={}\n",
        !on
    )
}

/// An entry opens if it has a `[Desktop Entry]` group that doesn't hide it or turn it off.
fn opens(text: &str) -> bool {
    let (mut group, mut found) = (false, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            group = line == "[Desktop Entry]";
            found |= group;
        } else if group && let Some((key, value)) = line.split_once('=') {
            let (key, value) = (key.trim(), value.trim());
            if (key == "Hidden" && value == "true") || (key == "X-GNOME-Autostart-enabled" && value == "false") {
                return false;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_goes_in_the_xdg_config_folder_or_under_home() {
        let at = |config: Option<&str>, home: Option<&str>| path_from(config.map(Into::into), home.map(Into::into));
        let file = |dir: &str| Some(Path::new(dir).join("autostart").join(FILE));
        assert_eq!(at(Some("/x/config"), Some("/home/me")), file("/x/config"));
        assert_eq!(at(Some("relative"), Some("/home/me")), file("/home/me/.config"), "a relative folder is ignored");
        assert_eq!(at(None, Some("/home/me")), file("/home/me/.config"));
        assert_eq!(at(None, Some("me")), None);
        assert_eq!(at(None, None), None);
    }

    #[test]
    fn an_entry_opens_unless_hidden_or_turned_off_in_its_own_group() {
        assert!(opens(&entry(true)) && !opens(&entry(false)));
        assert!(opens("[Desktop Entry]\nExec=cosmic-rex\n"));
        assert!(!opens("[Desktop Entry]\nHidden = true\n"));
        assert!(!opens("[Desktop Entry]\nX-GNOME-Autostart-enabled=false\n"));
        assert!(opens("[Desktop Entry]\n[Desktop Action x]\nHidden=true\n"), "another group's keys don't count");
        assert!(!opens("") && !opens("Exec=cosmic-rex\n"), "an empty or groupless file is not an entry");
    }

    #[test]
    fn turning_it_off_rewrites_the_entry_instead_of_deleting_it() {
        // Fixed path rewritten on each test run.
        let path = std::env::temp_dir().join("cosmic-rex-autostart-test").join("autostart").join(FILE);
        set(&path, true).unwrap();
        assert!(enabled(&path));
        set(&path, false).unwrap();
        assert!(path.is_file() && !enabled(&path));
        assert!(!enabled(&path.with_file_name("missing.desktop")));
    }
}
