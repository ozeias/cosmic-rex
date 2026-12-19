//! The saved boxes (servers) and one connection to each.
use crate::{Host, Problem, Snapshot, Wake};
use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use std::{
    io::Write as _,
    path::{Path, PathBuf},
};

/// How many identity tints there are; the frontend picks the colours.
pub const TINTS: u8 = 6;

/// Endpoint for in-app shells (no Rex server), used by setup steps and `--endpoint local`.
pub const LOCAL: &str = "local";
const LOCAL_LABEL: &str = "Shells in this app";
const THIS_COMPUTER: &str = "This Computer";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxConfig {
    /// Stable and local; never an address.
    pub id: String,
    pub label: String,
    /// Two characters, unique, shown wherever typing can reach this box.
    pub monogram: String,
    #[serde(default)]
    pub tint: u8,
    /// `unix:///path`, `ssh://user@host`, `https://host`, or [`LOCAL`].
    pub endpoint: String,
    #[serde(default = "yes")]
    pub connect_on_start: bool,
    /// Default shell for new sessions, tabs, and splits (`None` uses the remote login shell).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// Default working directory for new sessions on this machine (`None` uses the server's default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Icon shown beside the host name (unknown values deserialize as [`HostIcon::Auto`]).
    #[serde(default, skip_serializing_if = "HostIcon::is_auto")]
    pub icon: HostIcon,
}
fn yes() -> bool {
    true
}

/// The picture beside a host's name, chosen in its settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostIcon {
    Desktop,
    Laptop,
    Server,
    Display,
    Tablet,
    /// A desktop for this computer, a server for any other.
    #[default]
    #[serde(other)]
    Auto,
}

impl HostIcon {
    pub const CHOICES: [Self; 5] = [Self::Desktop, Self::Laptop, Self::Server, Self::Display, Self::Tablet];
    fn is_auto(&self) -> bool {
        *self == Self::Auto
    }
}

impl BoxConfig {
    /// A new box named after its address, with a monogram and tint no other box has if possible.
    pub fn new(label: &str, endpoint: &str, others: &[BoxConfig]) -> Result<Self, String> {
        let endpoint = normalize(endpoint)?;
        let label = match label.trim() {
            "" if endpoint == LOCAL => LOCAL_LABEL.to_owned(),
            "" => {
                let host = rex_rune::settings::endpoint_label(&endpoint);
                // A tailnet machine is known by its first name.
                match host.split_once('.') {
                    Some((name, rest)) if rest.ends_with(".ts.net") => name.to_owned(),
                    _ => host,
                }
            }
            given => given.to_owned(),
        };
        let label = crate::plain(&label, 32);
        let id = (1..)
            .map(|n| format!("box-{n}"))
            .find(|id| others.iter().all(|o| &o.id != id))
            .expect("unbounded");
        let tint = (0..TINTS).find(|t| others.iter().all(|o| o.tint != *t)).unwrap_or(0);
        let new = Self {
            id,
            monogram: monogram(&label, others),
            label,
            tint,
            endpoint,
            connect_on_start: true,
            shell: None,
            folder: None,
            icon: HostIcon::Auto,
        };
        check(&new, others)?;
        Ok(new)
    }

    /// Return an updated copy checked like a new box, keeping its id, tint, start-up choice,
    /// shell, folder, and monogram (unless renamed).
    pub fn edited(&self, label: &str, endpoint: &str, others: &[BoxConfig]) -> Result<Self, String> {
        let rest: Vec<BoxConfig> = others.iter().filter(|o| o.id != self.id).cloned().collect();
        let fresh = Self::new(label, endpoint, &rest)?;
        if self.is_local() && !fresh.is_local() {
            return Err("Its shells would end. Add the other machine as a new box instead".into());
        }
        // The app's own shells are not kept between runs, so the box would be gone.
        if !self.is_local() && fresh.is_local() {
            return Err("Add shells in this app as a new box instead".into());
        }
        if self.is_this_computer() && !fresh.is_this_computer() {
            return Err("This Computer always points to the local Rex server. Use Add Remote Host for other machines".into());
        }
        let monogram = if fresh.label == self.label { self.monogram.clone() } else { fresh.monogram };
        Ok(Self {
            id: self.id.clone(),
            monogram,
            tint: self.tint,
            connect_on_start: self.connect_on_start,
            shell: self.shell.clone(),
            folder: self.folder.clone(),
            icon: self.icon,
            ..fresh
        })
    }

    pub fn with_shell(self, given: &str) -> Result<Self, String> {
        Ok(Self { shell: default_shell(given)?, ..self })
    }

    pub fn with_folder(self, given: &str) -> Result<Self, String> {
        Ok(Self { folder: default_folder(given)?, ..self })
    }
}

const SHELL_MAX: usize = 256;

/// Validate a default shell (single program name or path, no arguments, empty for login shell).
pub fn default_shell(given: &str) -> Result<Option<String>, String> {
    let given = given.trim();
    if given.chars().count() > SHELL_MAX {
        return Err(format!("Keep the shell under {SHELL_MAX} characters"));
    }
    if given.chars().any(char::is_whitespace) || crate::plain(given, SHELL_MAX) != given {
        return Err("Enter one shell name or path, without arguments".into());
    }
    Ok((!given.is_empty()).then(|| given.to_owned()))
}

/// Validate a default folder using the core's path rules (`recent_paths::valid`), or empty for the server's default.
pub fn default_folder(given: &str) -> Result<Option<String>, String> {
    use rex_rune::settings::recent_paths::{PATH_MAX, refused};
    let given = given.trim();
    if given.is_empty() {
        return Ok(None);
    }
    if given.len() > PATH_MAX {
        return Err(format!("Keep the folder path under {PATH_MAX} bytes"));
    }
    if given.chars().any(refused) {
        return Err("Enter a folder path without control characters".into());
    }
    if !given.starts_with('/') {
        return Err("Enter a full path, starting with /".into());
    }
    Ok(Some(given.to_owned()))
}

impl BoxConfig {
    /// Its icon, with [`HostIcon::Auto`] resolved by where it is.
    pub fn shown_icon(&self) -> HostIcon {
        self.icon_shown(self.icon)
    }
    /// `icon` as this box shows it: Auto is this computer's or a server's.
    pub fn icon_shown(&self, icon: HostIcon) -> HostIcon {
        match icon {
            HostIcon::Auto if self.is_this_computer() || self.is_local() => HostIcon::Desktop,
            HostIcon::Auto => HostIcon::Server,
            chosen => chosen,
        }
    }
    /// In-app shells (no Rex server). They exit when the app closes.
    pub fn is_local(&self) -> bool {
        self.endpoint == LOCAL
    }
    /// The local Rex server box (always first, started on launch if needed).
    pub fn is_this_computer(&self) -> bool {
        self.endpoint == crate::local_endpoint()
    }
    /// Reached with `ssh`, so it can take this computer's key.
    pub fn is_ssh(&self) -> bool {
        self.endpoint.starts_with("ssh://")
    }
}

/// Accept `user@host` as SSH and `local` as this computer; otherwise require a full address the
/// core understands.
fn normalize(endpoint: &str) -> Result<String, String> {
    let given = endpoint.trim();
    if given.is_empty() {
        return Err("Enter an address, such as ssh://user@host".into());
    }
    if given.eq_ignore_ascii_case(LOCAL) {
        return Ok(LOCAL.to_owned());
    }
    let endpoint =
        if given.contains("://") { given.to_owned() } else { format!("ssh://{given}") };
    rex_rune::settings::validate_host("box", &endpoint).map_err(|e| crate::plain(&e.to_string(), 200))?;
    crate::setup::ssh_target(&endpoint)?;
    // Parse with the same URL parser the core uses so the checked host matches what it connects to
    // (for example, `http://example.com\.ts.net` resolves to host `example.com`).
    if let Ok(url) = url::Url::parse(&endpoint)
        && matches!(url.scheme(), "http" | "ws" | "https" | "wss")
    {
        if !url.username().is_empty() || url.password().is_some() {
            return Err("Leave names and passwords out of web addresses".into());
        }
        if matches!(url.scheme(), "http" | "ws") && !url.host().is_some_and(private) {
            return Err("Plain http is only allowed to this computer or a Tailscale address; use https:// or ssh://".into());
        }
    }
    Ok(endpoint)
}

/// Loopback, or a tailnet (encrypted by Tailscale).
fn private(host: url::Host<&str>) -> bool {
    match host {
        url::Host::Ipv4(ip) => ip.is_loopback() || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])),
        url::Host::Ipv6(ip) => ip.is_loopback(),
        url::Host::Domain(name) => name == "localhost" || name.ends_with(".ts.net"),
    }
}

fn monogram(label: &str, others: &[BoxConfig]) -> String {
    let letters: Vec<char> =
        label.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect();
    let free = |m: &str| others.iter().all(|o| o.monogram != m);
    let first = letters.first().copied().unwrap_or('B');
    letters
        .iter()
        .skip(1)
        .copied()
        .chain('1'..='9')
        .chain('A'..='Z')
        .map(|second| format!("{first}{second}"))
        .find(|m| free(m))
        .unwrap_or_else(|| format!("{first}?"))
}

fn check(new: &BoxConfig, others: &[BoxConfig]) -> Result<(), String> {
    let clash = |o: &&BoxConfig| o.id != new.id && o.label.eq_ignore_ascii_case(&new.label);
    if new.label.trim().is_empty() {
        return Err("Enter a name".into());
    }
    if others.iter().any(|o| clash(&o)) {
        return Err(format!("A box named {} already exists", new.label));
    }
    if others.iter().any(|o| o.id != new.id && o.endpoint == new.endpoint) {
        return Err("That address is already in the list".into());
    }
    Ok(())
}

/// Ensure the local Rex server box is first and drop any saved in-app shell entries.
/// If a saved box already points to the local endpoint, keep its label and move it to the front.
fn with_this_computer(saved: Vec<BoxConfig>) -> Vec<BoxConfig> {
    let (here, others): (Vec<BoxConfig>, Vec<BoxConfig>) =
        saved.into_iter().filter(|c| !c.is_local()).partition(BoxConfig::is_this_computer);
    let first = here.into_iter().next().or_else(|| {
        let endpoint = crate::local_endpoint();
        // Saved boxes may hold both names, so numbered ones follow.
        let names = [THIS_COMPUTER.to_owned(), rex_rune::settings::local_host_label()];
        let numbered = (2..).map(|n| format!("{THIS_COMPUTER} {n}"));
        names.into_iter().chain(numbered).take(1000).find_map(|label| BoxConfig::new(&label, &endpoint, &others).ok())
    });
    first.into_iter().chain(others).collect()
}

pub struct Boxes {
    path: Option<PathBuf>,
    boxes: Vec<(BoxConfig, Option<Host>)>,
    /// Boxes whose connection stopped retrying, as last seen, by id.
    paused: HashMap<String, Snapshot>,
    theme: Option<crate::Colors>,
    prefs: Prefs,
}

/// Settings propagated to every box connection, including boxes connected later.
#[derive(Clone, Copy)]
struct Prefs {
    cursor: crate::CursorShape,
    undo: u32,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { cursor: crate::CursorShape::Block, undo: rex_rune::connection::DEFAULT_UNDO_CLOSE_SECS }
    }
}

/// Connect to a box unless its saved address fails validation (e.g., from a hand-edited file),
/// returning the validation error instead of dialing.
fn open(config: &BoxConfig, session: Option<String>, theme: Option<&crate::Colors>, prefs: Prefs) -> Result<Host, String> {
    normalize(&config.endpoint)?;
    let host = Host::connect(config.endpoint.clone(), session, theme);
    host.set_cursor_style(prefs.cursor);
    host.set_undo_close(prefs.undo);
    host.set_shell(config.shell.clone());
    host.set_folder(config.folder.clone());
    Ok(host)
}

/// Each retry of these is another refused login on the box, which can get this computer
/// banned there (fail2ban and the like), and only the person can fix them.
fn stuck(problem: &Problem) -> bool {
    matches!(problem, Problem::Auth | Problem::UnknownHostKey | Problem::ChangedHostKey)
}

impl Boxes {
    /// `$XDG_CONFIG_HOME/cosmic-rex/boxes.json`
    pub fn default_path() -> Option<PathBuf> {
        crate::config_home().map(|dir| dir.join("cosmic-rex/boxes.json"))
    }

    /// A missing file is an empty list. A broken one is an error, so it is never overwritten.
    /// Invalid shell or folder values are dropped on load. A box with an invalid address stays
    /// listed so the user can fix it, but is not auto-connected on startup.
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut configs: Vec<BoxConfig> = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("{} could not be read: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("{} could not be read: {e}", path.display())),
        };
        for c in &mut configs {
            c.shell = c.shell.take().and_then(|s| default_shell(&s).ok().flatten());
            c.folder = c.folder.take().and_then(|f| default_folder(&f).ok().flatten());
            match normalize(&c.endpoint) {
                Ok(endpoint) => c.endpoint = endpoint,
                Err(_) => c.connect_on_start = false,
            }
        }
        Ok(Self {
            path: Some(path.to_owned()),
            boxes: with_this_computer(configs).into_iter().map(|c| (c, None)).collect(),
            paused: HashMap::new(),
            theme: None,
            prefs: Prefs::default(),
        })
    }

    /// Boxes for this run only; nothing is written.
    pub fn temporary(configs: Vec<BoxConfig>) -> Self {
        let boxes = configs.into_iter().map(|c| (c, None)).collect();
        Self { path: None, boxes, paused: HashMap::new(), theme: None, prefs: Prefs::default() }
    }

    /// Fallback containing only the local Rex server when the saved config cannot be read.
    pub fn unsaved() -> Self {
        Self::temporary(with_this_computer(Vec::new()))
    }

    pub fn configs(&self) -> Vec<BoxConfig> {
        self.boxes.iter().map(|(c, _)| c.clone()).collect()
    }
    pub fn iter(&self) -> impl Iterator<Item = &BoxConfig> {
        self.boxes.iter().map(|(c, _)| c)
    }
    pub fn config(&self, id: &str) -> Option<&BoxConfig> {
        self.boxes.iter().map(|(c, _)| c).find(|c| c.id == id)
    }
    pub fn host(&self, id: &str) -> Option<&Host> {
        self.boxes.iter().find(|(c, _)| c.id == id).and_then(|(_, h)| h.as_ref())
    }

    pub fn add(&mut self, new: BoxConfig) -> Result<(), String> {
        check(&new, &self.configs())?;
        self.boxes.push((new, None));
        self.save().inspect_err(|_| {
            self.boxes.pop();
        })
    }

    /// Save an edited box. A new address drops the old connection and, if there was one, opens
    /// one to the new address; nothing on either machine changes.
    pub fn replace(&mut self, edited: BoxConfig) -> Result<(), String> {
        let Some(at) = self.boxes.iter().position(|(c, _)| c.id == edited.id) else {
            return Err("That box is no longer in the list".into());
        };
        let others: Vec<BoxConfig> =
            self.configs().into_iter().filter(|c| c.id != edited.id).collect();
        check(&edited, &others)?;
        let old = std::mem::replace(&mut self.boxes[at].0, edited);
        if let Err(error) = self.save() {
            self.boxes[at].0 = old;
            return Err(error);
        }
        let (config, host) = &mut self.boxes[at];
        if config.endpoint != old.endpoint {
            self.paused.remove(&config.id);
        }
        if config.endpoint != old.endpoint && host.take().is_some() {
            *host = open(config, None, self.theme.as_ref(), self.prefs).ok();
        }
        if let Some(host) = host.as_ref() {
            host.set_shell(config.shell.clone());
            host.set_folder(config.folder.clone());
        }
        Ok(())
    }

    /// Remove a saved box locally without affecting the remote machine. The local Rex server cannot be removed.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let Some(at) = self.boxes.iter().position(|(c, _)| c.id == id) else { return Ok(()) };
        if self.boxes[at].0.is_this_computer() {
            return Err("The local Rex server cannot be removed".into());
        }
        let removed = self.boxes.remove(at);
        if let Err(error) = self.save() {
            self.boxes.insert(at, removed);
            return Err(error);
        }
        self.paused.remove(id);
        Ok(())
    }

    /// Move a box to `slot` and save. The local Rex server stays pinned at index 0.
    pub fn move_box(&mut self, id: &str, slot: usize) -> Result<(), String> {
        let Some(from) = self.boxes.iter().position(|(c, _)| c.id == id) else { return Ok(()) };
        let first = usize::from(self.boxes.first().is_some_and(|(c, _)| c.is_this_computer()));
        if from < first {
            return Ok(());
        }
        let to = slot.clamp(first, self.boxes.len() - 1);
        if to == from {
            return Ok(());
        }
        let moving = self.boxes.remove(from);
        self.boxes.insert(to, moving);
        self.save().inspect_err(|_| {
            let moved = self.boxes.remove(to);
            self.boxes.insert(from, moved);
        })
    }

    /// Connect in the background, if not already.
    pub fn connect(&mut self, id: &str, session: Option<String>) {
        self.paused.remove(id);
        if let Some((config, host)) = self.boxes.iter_mut().find(|(c, _)| c.id == id)
            && host.is_none()
        {
            match open(config, session, self.theme.as_ref(), self.prefs) {
                Ok(opened) => *host = Some(opened),
                Err(why) => {
                    let status = crate::plain(&format!("Not connected: {why}. Fix the address in Edit Host."), 400);
                    self.paused.insert(id.to_owned(), Snapshot { status, ..Snapshot::default() });
                }
            }
        }
    }
    pub fn connect_on_start(&mut self) {
        for (config, host) in &mut self.boxes {
            if config.connect_on_start && host.is_none() {
                *host = open(config, None, self.theme.as_ref(), self.prefs).ok();
            }
        }
    }
    /// Declare terminal colors to all connected and future hosts (no-op if unchanged).
    pub fn set_theme(&mut self, theme: Option<crate::Colors>) {
        if self.theme == theme {
            return;
        }
        self.theme = theme;
        for host in self.live() {
            host.set_theme(self.theme.as_ref());
        }
    }
    /// The cursor every box's terminals show until their program asks for a shape.
    pub fn set_cursor_style(&mut self, shape: crate::CursorShape) {
        if self.prefs.cursor == shape {
            return;
        }
        self.prefs.cursor = shape;
        for host in self.live() {
            host.set_cursor_style(shape);
        }
    }
    /// Set how long servers hold closed items for Undo close, in seconds (0 disables undo).
    pub fn set_undo_close(&mut self, secs: u32) {
        self.prefs.undo = secs;
        for host in self.live() {
            host.set_undo_close(secs);
        }
    }
    /// Close cleanly, so the server drops this client at once.
    pub fn disconnect(&mut self, id: &str) {
        self.paused.remove(id);
        if let Some((_, host)) = self.boxes.iter_mut().find(|(c, _)| c.id == id) {
            *host = None;
        }
    }

    /// Reconnect all active Rex boxes after waking from sleep. Local shells and paused boxes are left untouched.
    pub fn recheck_all(&self) {
        self.live().for_each(Host::reconnect);
    }

    /// Every box with a connection open.
    fn live(&self) -> impl Iterator<Item = &Host> {
        self.boxes.iter().filter_map(|(_, host)| host.as_ref())
    }

    pub fn snapshots(&self) -> Vec<(String, Snapshot)> {
        self.boxes.iter().filter_map(|(c, _)| Some((c.id.clone(), self.snapshot(&c.id)?))).collect()
    }

    pub fn snapshot(&self, id: &str) -> Option<Snapshot> {
        self.host(id).map(Host::snapshot).or_else(|| self.paused.get(id).cloned())
    }

    /// Stop retrying a box whose login keeps being refused, keeping what was last seen with
    /// why. Connecting again, or a fix that reconnects, starts it afresh.
    pub fn pause_stuck(&mut self) {
        for (config, host) in &mut self.boxes {
            // A snapshot hands over bells, copies and yanks once, so only a box being paused takes one.
            if !host.as_ref().and_then(Host::problem).is_some_and(|p| stuck(&p)) {
                continue;
            }
            let Some(now) = host.as_ref().map(Host::snapshot) else { continue };
            // Checked again on what is kept: a retry may have got in since.
            if now.connected || !now.problem.as_ref().is_some_and(stuck) {
                continue;
            }
            *host = None;
            let status = format!("{} · Paused, since each retry is another refused login there.", now.status);
            self.paused.insert(config.id.clone(), Snapshot { status: crate::plain(&status, 400), ..now });
        }
    }

    pub fn wakes(&self) -> Vec<(String, Wake)> {
        self.boxes
            .iter()
            .filter_map(|(c, h)| Some((c.id.clone(), h.as_ref()?)))
            .flat_map(|(id, h)| h.wakes().into_iter().map(move |w| (id.clone(), w)))
            .collect()
    }

    fn save(&self) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        write(path, &self.configs()).map_err(|e| format!("{} could not be saved: {e}", path.display()))
    }
}

/// Replace the file atomically (mode 0600), creating a new parent directory with mode 0700.
fn write(path: &Path, configs: &[BoxConfig]) -> std::io::Result<()> {
    let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut folder = std::fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(dir)?;
    let temporary = path.with_extension(format!("json.{}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let result = options.open(&temporary).and_then(|mut file| {
        file.write_all(&serde_json::to_vec_pretty(configs)?)?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hosts_icon_is_chosen_kept_through_edits_and_read_leniently() {
        let far = BoxConfig::new("forge", "me@forge", &[]).unwrap();
        let here = BoxConfig::new("", &crate::local_endpoint(), std::slice::from_ref(&far)).unwrap();
        assert_eq!((far.shown_icon(), here.shown_icon()), (HostIcon::Server, HostIcon::Desktop), "by where it is");
        let laptop = BoxConfig { icon: HostIcon::Laptop, ..far.clone() };
        assert_eq!(laptop.edited("anvil", "me@anvil", &[]).unwrap().shown_icon(), HostIcon::Laptop);
        let text = serde_json::to_string(&laptop).unwrap();
        assert!(text.contains(r#""icon":"laptop""#), "{text}");
        assert!(!serde_json::to_string(&far).unwrap().contains("icon"), "Auto is not written");
        let odd = text.replace(r#""icon":"laptop""#, r#""icon":"toaster""#);
        assert_eq!(serde_json::from_str::<BoxConfig>(&odd).unwrap().icon, HostIcon::Auto, "an unknown name is Auto");
    }

    #[test]
    fn this_computers_rex_server_is_always_the_first_box() {
        let fresh = with_this_computer(Vec::new());
        assert_eq!(fresh.len(), 1);
        assert!(fresh[0].is_this_computer() && fresh[0].connect_on_start);
        assert_eq!(fresh[0].label, "This Computer");
        // Added by hand before: kept as it is, moved first, never doubled.
        let far = BoxConfig::new("forge", "me@forge", &[]).unwrap();
        let mine = BoxConfig::new("cachyos", &crate::local_endpoint(), std::slice::from_ref(&far)).unwrap();
        assert_eq!(with_this_computer(vec![far.clone(), mine.clone()]), [mine, far.clone()]);
        // The app's own shells, once offered as "This computer", give way to it.
        let shells = BoxConfig {
            id: "box-7".into(),
            label: "This computer".into(),
            monogram: "TH".into(),
            tint: 0,
            endpoint: LOCAL.into(),
            connect_on_start: true,
            shell: None,
            folder: None,
            icon: Default::default(),
        };
        let replaced = with_this_computer(vec![shells, far.clone()]);
        assert_eq!(replaced.len(), 2);
        assert!(replaced[0].is_this_computer() && replaced[0].label == "This Computer");
        assert_eq!(replaced[1], far);
        // Both its names taken by other boxes: a number tells it apart.
        let attic = BoxConfig::new("This Computer", "me@attic", &[]).unwrap();
        let shed = BoxConfig::new(&rex_rune::settings::local_host_label(), "me@shed", std::slice::from_ref(&attic)).unwrap();
        let numbered = with_this_computer(vec![attic, shed]);
        assert_eq!((numbered.len(), numbered[0].label.as_str()), (3, "This Computer 2"));
    }

    #[test]
    fn this_computer_can_be_renamed_but_not_removed_or_pointed_elsewhere() {
        let mut boxes = Boxes::unsaved();
        let here = boxes.configs()[0].clone();
        assert!(boxes.remove(&here.id).is_err());
        assert_eq!(boxes.configs(), std::slice::from_ref(&here));
        assert!(here.edited("cachyos", &here.endpoint, &boxes.configs()).is_ok());
        assert!(here.edited("", "me@forge", &boxes.configs()).is_err());
        assert!(BoxConfig::new("", &here.endpoint, &boxes.configs()).is_err(), "only one");
    }

    #[test]
    fn the_apps_own_shells_are_one_box_that_keeps_its_shells() {
        let here = BoxConfig::new("", " Local ", &[]).unwrap();
        assert!(here.is_local() && !here.is_this_computer());
        assert_eq!((here.endpoint.as_str(), here.label.as_str()), (LOCAL, "Shells in this app"));
        assert!(BoxConfig::new("again", "local", std::slice::from_ref(&here)).is_err(), "only one");
        assert!(here.edited("laptop", "local", std::slice::from_ref(&here)).is_ok(), "renaming is fine");
        assert!(here.edited("", "me@forge", std::slice::from_ref(&here)).is_err(), "its shells would end");
        let forge = BoxConfig::new("forge", "me@forge", &[]).unwrap();
        assert!(forge.edited("forge", "local", &[]).is_err(), "nor does a saved box become shells that are not kept");
        assert!(!BoxConfig::new("", "ssh://local", &[]).unwrap().is_local());
    }

    #[test]
    fn an_edit_keeps_identity_and_is_checked_like_a_new_box() {
        let a = BoxConfig::new("", "ssh://shane@100.122.107.79", &[]).unwrap();
        let b = BoxConfig::new("forge", "me@forge", std::slice::from_ref(&a)).unwrap();
        let all = [a.clone(), b.clone()];
        // Same name, new address: everything else stays.
        let moved = a.edited(&a.label, "https://mini-rex.tail1234.ts.net", &all).unwrap();
        assert_eq!(moved.endpoint, "https://mini-rex.tail1234.ts.net");
        assert_eq!((&moved.id, &moved.label, &moved.monogram, moved.tint), (&a.id, &a.label, &a.monogram, a.tint));
        // A blank name is taken from the new address, and the monogram follows it.
        let renamed = a.edited("", "https://mini-rex.tail1234.ts.net", &all).unwrap();
        assert_eq!(renamed.label, "mini-rex");
        assert_eq!(renamed.monogram, "MI");
        // Its own old values never clash with itself; another box's do.
        assert!(a.edited(&a.label, &a.endpoint, &all).is_ok());
        assert!(a.edited("FORGE", &a.endpoint, &all).is_err());
        assert!(a.edited(&a.label, "me@forge", &all).is_err());
        assert!(a.edited(&a.label, "http://example.com", &all).is_err());
    }

    #[test]
    fn replacing_a_box_saves_the_edit_and_refuses_a_clash() {
        let a = BoxConfig::new("mini", "ssh://shane@100.122.107.79", &[]).unwrap();
        let b = BoxConfig::new("forge", "me@forge", std::slice::from_ref(&a)).unwrap();
        let mut boxes = Boxes::temporary(vec![a.clone(), b.clone()]);
        let fixed = a.edited("mini", "https://mini-rex.tail1234.ts.net", &boxes.configs()).unwrap();
        boxes.replace(fixed.clone()).unwrap();
        assert_eq!(boxes.config(&a.id), Some(&fixed));
        // Built against a stale list, a clash is still caught when saved.
        let clash = BoxConfig { endpoint: b.endpoint.clone(), ..fixed.clone() };
        assert!(boxes.replace(clash).is_err());
        assert_eq!(boxes.config(&a.id), Some(&fixed));
        let gone = BoxConfig { id: "box-99".into(), ..fixed };
        assert!(boxes.replace(gone).is_err());
    }

    #[test]
    fn addresses_are_normalized_and_unsafe_ones_refused() {
        assert_eq!(normalize("me@forge").unwrap(), "ssh://me@forge");
        for ok in [
            "https://rex.tail1234.ts.net",
            "http://build.tail1234.ts.net:7297",
            "http://127.0.0.1:7297",
            "http://100.100.1.2:7297",
            "http://[::1]:7297",
            "unix:///run/rex/server.sock",
        ] {
            assert!(normalize(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "http://example.com",
            "ws://10.0.0.5:7297",
            "https://user:secret@example.com",
            "http://127.0.0.1@example.com",
            "http://localhost.example.com",
            "http://100.200.1.2",
            "ftp://example.com",
            "unix://relative",
        ] {
            assert!(normalize(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn plain_http_is_judged_by_the_host_the_core_would_reach() {
        // Backslashes start the path in URL parsing, so these connect to the first host in cleartext.
        for bad in [
            r"http://example.com\.ts.net:7297",
            r"ws://example.com\x.localhost",
            r"HTTP://example.com\.ts.net",
            r"ws://evil.example\@100.64.0.1",
        ] {
            assert!(normalize(bad).is_err(), "{bad}");
        }
        assert!(normalize("wss://me@rex.tail1234.ts.net").is_err());
        assert!(normalize("https://:secret@rex.tail1234.ts.net").is_err());
        // Normalized loopback and tailnet addresses are allowed.
        assert!(normalize("http://0x7f.1:7297").is_ok());
        assert!(normalize("http://BUILD.tail1234.TS.NET").is_ok());
        assert!(normalize("http://[0:0:0:0:0:0:0:1]:7297").is_ok());
        // IPv4-mapped loopback and trailing-dot localhost are rejected.
        assert!(normalize("http://[::ffff:127.0.0.1]").is_err());
        assert!(normalize("http://localhost.").is_err());
    }

    #[test]
    fn ssh_names_are_plain_words() {
        for ok in [
            "ssh://me@forge",
            "ssh://first.last@corp.example@forge.tail1234.ts.net:2222",
            "ssh://deploy_bot+ci@build-01",
            "ssh://me@[fe80::1%eth0]:22",
            "me@100.122.107.79",
        ] {
            assert!(normalize(ok).is_ok(), "{ok}");
        }
        for bad in [
            "ssh://$(touch${IFS}x)@forge",
            "ssh://me@forge;id",
            "ssh://me@forge|id",
            "ssh://`id`@forge",
            "ssh://me'@forge",
            "ssh://me@forge&",
            "me@for\u{0}ge",
        ] {
            assert!(normalize(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn identities_are_unique() {
        let mut all: Vec<BoxConfig> = Vec::new();
        for (label, at) in [("studio", "ssh://a"), ("stable", "ssh://b"), ("st", "ssh://c"), ("", "ssh://forge")] {
            let new = BoxConfig::new(label, at, &all).unwrap();
            assert!(all.iter().all(|o| o.monogram != new.monogram && o.tint != new.tint && o.id != new.id));
            all.push(new);
        }
        assert_eq!(all[0].monogram, "ST");
        assert_eq!(all[3].label, "forge");
        let tailnet = BoxConfig::new("", "https://mini-rex.tail1234.ts.net", &[]).unwrap();
        assert_eq!(tailnet.label, "mini-rex");
        assert!(BoxConfig::new("STUDIO", "ssh://z", &all).is_err(), "same name");
        assert!(BoxConfig::new("other", "ssh://a", &all).is_err(), "same address");
    }

    #[test]
    fn the_store_round_trips_privately_and_never_overwrites_a_broken_file() {
        let dir = std::env::temp_dir().join(format!("cosmic-rex-boxes-{}", std::process::id()));
        let path = dir.join("boxes.json");
        let mut boxes = Boxes::load(&path).unwrap();
        let here = boxes.configs();
        assert!(here.len() == 1 && here[0].is_this_computer(), "a new list starts with this computer");
        let studio = BoxConfig::new("studio", "ssh://studio", &here).unwrap();
        boxes.add(studio.clone()).unwrap();
        assert_eq!(Boxes::load(&path).unwrap().configs(), boxes.configs());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
        boxes.remove(&studio.id).unwrap();
        assert_eq!(Boxes::load(&path).unwrap().configs(), here);
        std::fs::write(&path, "{oops").unwrap();
        assert!(Boxes::load(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{oops");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn boxes_reorder_below_this_computer_and_the_order_is_saved() {
        let dir = std::env::temp_dir().join(format!("cosmic-rex-order-{}", std::process::id()));
        let path = dir.join("boxes.json");
        let mut boxes = Boxes::load(&path).unwrap();
        for name in ["studio", "forge", "attic"] {
            let new = BoxConfig::new(name, &format!("ssh://{name}"), &boxes.configs()).unwrap();
            boxes.add(new).unwrap();
        }
        let names = |b: &Boxes| b.iter().skip(1).map(|c| c.label.clone()).collect::<Vec<_>>();
        let id = |b: &Boxes, name: &str| b.iter().find(|c| c.label == name).unwrap().id.clone();
        let attic = id(&boxes, "attic");
        boxes.move_box(&attic, 1).unwrap();
        assert_eq!(names(&boxes), ["attic", "studio", "forge"]);
        boxes.move_box(&attic, 0).unwrap();
        assert_eq!(names(&boxes), ["attic", "studio", "forge"], "nothing goes above this computer");
        let studio = id(&boxes, "studio");
        boxes.move_box(&studio, 99).unwrap();
        assert_eq!(names(&boxes), ["attic", "forge", "studio"], "past the end is the end");
        let here = boxes.iter().next().unwrap().id.clone();
        boxes.move_box(&here, 2).unwrap();
        assert!(boxes.iter().next().unwrap().is_this_computer(), "this computer doesn't move");
        assert_eq!(names(&Boxes::load(&path).unwrap()), ["attic", "forge", "studio"]);
        boxes.move_box("box-gone", 1).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_default_shell_is_one_program_kept_through_edits_and_saved() {
        assert_eq!(default_shell("  "), Ok(None), "empty is the server's login shell");
        assert_eq!(default_shell(" /usr/bin/fish "), Ok(Some("/usr/bin/fish".into())));
        assert_eq!(default_shell("zsh"), Ok(Some("zsh".into())));
        for bad in ["zsh -l", "bash\t-i", "fi\nsh", "sh\u{7}", "zsh\u{202e}", "a\u{200b}b"] {
            assert!(default_shell(bad).is_err(), "{bad:?}");
        }
        assert!(default_shell(&"x".repeat(SHELL_MAX)).is_ok());
        assert!(default_shell(&"x".repeat(SHELL_MAX + 1)).is_err());
        let dir = std::env::temp_dir().join(format!("cosmic-rex-shell-{}", std::process::id()));
        let path = dir.join("boxes.json");
        let mut boxes = Boxes::load(&path).unwrap();
        let new = BoxConfig::new("forge", "ssh://forge", &boxes.configs()).unwrap().with_shell("fish").unwrap();
        boxes.add(new.clone()).unwrap();
        let renamed = new.edited("anvil", "ssh://forge", &boxes.configs()).unwrap();
        assert_eq!(renamed.shell.as_deref(), Some("fish"), "a new name keeps the shell");
        boxes.replace(renamed.with_shell("").unwrap()).unwrap();
        boxes.replace(boxes.config(&new.id).unwrap().clone().with_shell("/bin/zsh").unwrap()).unwrap();
        let loaded = Boxes::load(&path).unwrap();
        assert_eq!(loaded.config(&new.id).unwrap().shell.as_deref(), Some("/bin/zsh"));
        // One written by hand that the form would refuse is dropped.
        let written = std::fs::read_to_string(&path).unwrap().replace("/bin/zsh", "zsh -c evil");
        let written = written.replace("\"shell\"", "\"folder\":\"relative/dir\",\"shell\"");
        std::fs::write(&path, written).unwrap();
        let loaded = Boxes::load(&path).unwrap();
        assert_eq!((&loaded.config(&new.id).unwrap().shell, &loaded.config(&new.id).unwrap().folder), (&None, &None));
        // Invalid saved addresses skip startup connect and stay listed for editing.
        assert!(loaded.config(&new.id).unwrap().connect_on_start);
        let written = std::fs::read_to_string(&path).unwrap().replace("ssh://forge", "ssh://$(evil)@forge");
        std::fs::write(&path, written).unwrap();
        let loaded = Boxes::load(&path).unwrap();
        let kept = loaded.config(&new.id).unwrap();
        assert_eq!((kept.endpoint.as_str(), kept.connect_on_start), ("ssh://$(evil)@forge", false));
        // Manual connect also refuses the invalid address and shows why.
        let mut loaded = loaded;
        loaded.connect(&new.id, None);
        assert!(loaded.host(&new.id).is_none());
        let shown = loaded.snapshot(&new.id).unwrap();
        assert!(!shown.connected && shown.status.starts_with("Not connected: ") && shown.status.ends_with("Edit Host."));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_default_folder_is_a_full_path_kept_through_edits() {
        assert_eq!(default_folder(" "), Ok(None), "empty is the server's default");
        assert_eq!(default_folder(" /home/me/Work Space "), Ok(Some("/home/me/Work Space".into())));
        for bad in ["~/src", "src", "./x", "/tmp/a\nb", "/tmp/\u{202e}x", "/\u{7}"] {
            assert!(default_folder(bad).is_err(), "{bad:?}");
        }
        use rex_rune::settings::recent_paths::PATH_MAX;
        assert!(default_folder(&format!("/{}", "x".repeat(PATH_MAX - 1))).is_ok());
        assert!(default_folder(&format!("/{}", "x".repeat(PATH_MAX))).is_err());
        let new = BoxConfig::new("forge", "ssh://forge", &[]).unwrap().with_folder("/srv/app").unwrap();
        let renamed = new.edited("anvil", "ssh://forge", std::slice::from_ref(&new)).unwrap();
        assert_eq!(renamed.folder.as_deref(), Some("/srv/app"), "a new name keeps the folder");
        assert_eq!(renamed.with_folder("").unwrap().folder, None);
    }

    #[test]
    fn only_refused_logins_stop_retrying() {
        assert!(stuck(&Problem::Auth) && stuck(&Problem::UnknownHostKey) && stuck(&Problem::ChangedHostKey));
        assert!(!stuck(&Problem::NoServer { start: true, install: false }), "a server may start");
    }

    #[test]
    fn one_unreachable_box_does_not_affect_another() {
        let make = |n: u8| BoxConfig {
            id: format!("box-{n}"),
            label: format!("b{n}"),
            monogram: format!("B{n}"),
            tint: n,
            endpoint: format!("unix:///nonexistent/{n}.sock"),
            connect_on_start: n == 1,
            shell: None,
            folder: None,
            icon: Default::default(),
        };
        let mut boxes = Boxes::temporary(vec![make(1), make(2)]);
        boxes.connect_on_start();
        assert!(boxes.host("box-1").is_some() && boxes.host("box-2").is_none());
        boxes.connect("box-2", None);
        boxes.disconnect("box-1");
        assert_eq!(boxes.snapshots().len(), 1);
        assert_eq!(boxes.snapshots()[0].0, "box-2");
    }

    #[test]
    fn rechecking_after_a_wake_leaves_this_computers_shells_running() {
        let make = |id: &str, endpoint: &str| BoxConfig {
            id: id.into(),
            label: id.into(),
            monogram: id[..2].to_uppercase(),
            tint: 0,
            endpoint: endpoint.into(),
            connect_on_start: true,
            shell: None,
            folder: None,
            icon: Default::default(),
        };
        let mut boxes =
            Boxes::temporary(vec![make("here", LOCAL), make("far", "unix:///nonexistent/far.sock")]);
        boxes.connect_on_start();
        let shell = |b: &Boxes| {
            b.snapshot("here").and_then(|s| s.panes.into_iter().find(|p| p.live())).map(|p| p.block)
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while shell(&boxes).is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let before = shell(&boxes).expect("a shell on this computer");
        boxes.recheck_all();
        assert_eq!(shell(&boxes), Some(before), "the same shell, still live");
        assert!(boxes.snapshot("far").is_some_and(|s| !s.connected));
    }
}
