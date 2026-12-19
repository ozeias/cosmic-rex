//! Freedesktop desktop notifications over the session D-Bus (one replaceable notification per
//! tab, closed when viewed, lazy bus connection).
use futures_util::{
    StreamExt as _,
    future::{self, Either},
    stream::{self, BoxStream},
};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    pin::pin,
    time::Duration,
};

const DEST: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const NAME: &str = "Cosmic Rex";
const APP_ID: &str = "io.github.ShaneBreazeale.cosmic_rex";
/// Max tracked tab notifications (oldest evicted so silent daemons cannot grow memory).
const REMEMBERED: usize = 64;
/// Max length accepted for a Wayland activation token.
const TOKEN_MAX: usize = 512;

/// Notification target: a tab, a session (when tab is unknown), or a box.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub id: String,
    pub session: Option<String>,
    pub window: Option<String>,
}

impl Target {
    pub fn tab(id: &str, session: &str, window: &str) -> Self {
        Self { id: id.to_owned(), session: Some(session.to_owned()), window: Some(window.to_owned()) }
    }

    pub fn machine(id: &str) -> Self {
        Self { id: id.to_owned(), session: None, window: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub summary: String,
    pub body: String,
    pub target: Option<Target>,
    /// Maps to critical freedesktop urgency (Blocked, Error, or machine problem).
    pub urgent: bool,
    /// Replace any prior replaceable notification for the same target (false for standalone program notices).
    pub replace: bool,
}

#[derive(Clone)]
pub enum Command {
    Send(Note),
    /// Close any notification posted for this now-visible tab.
    Seen(Target),
    Test,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Notification clicked with optional Wayland activation token.
    Clicked(Target, Option<String>),
    Tested(Result<(), String>),
}

#[derive(Default)]
struct Ledger {
    /// Active notifications as (id, target, replaceable), oldest first.
    live: Vec<(u32, Target, bool)>,
    clicked: Vec<u32>,
}

impl Ledger {
    fn target(&self, id: u32) -> Option<&Target> {
        self.live.iter().find(|(live, ..)| *live == id).map(|(_, t, _)| t)
    }

    fn knows(&self, target: &Target) -> bool {
        self.live.iter().any(|(_, t, _)| t == target)
    }

    fn replaces(&self, target: &Target) -> u32 {
        self.live.iter().find(|(_, t, replace)| *replace && t == target).map_or(0, |(id, ..)| *id)
    }

    fn sent(&mut self, id: u32, replaced: u32, target: Target, replace: bool) {
        self.live.retain(|(live, ..)| *live != replaced && *live != id);
        // A replacement can reuse a previously clicked ID and must be clickable again.
        self.clicked.retain(|c| *c != replaced && *c != id);
        self.live.push((id, target, replace));
        if self.live.len() > REMEMBERED {
            let (forgotten, ..) = self.live.remove(0);
            self.clicked.retain(|c| *c != forgotten);
        }
    }

    /// Remove and return notification IDs for `target` so failed closes are not retried.
    fn seen(&mut self, target: &Target) -> Vec<u32> {
        let ids: Vec<u32> = self.live.iter().filter(|(_, t, _)| t == target).map(|(id, ..)| *id).collect();
        self.live.retain(|(id, ..)| !ids.contains(id));
        self.clicked.retain(|id| !ids.contains(id));
        ids
    }

    /// Return `target` at most once per notification ID while keeping it tracked until seen.
    fn click(&mut self, id: u32) -> Option<Target> {
        let target = self.target(id)?.clone();
        if self.clicked.contains(&id) {
            return None;
        }
        self.clicked.push(id);
        Some(target)
    }

    fn closed(&mut self, id: u32) {
        self.live.retain(|(live, ..)| *live != id);
        self.clicked.retain(|c| *c != id);
    }
}

/// Strip NUL bytes and escape markup characters when the daemon supports `body-markup`.
fn body(text: &str, markup: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\0' => {}
            '&' if markup => out.push_str("&amp;"),
            '<' if markup => out.push_str("&lt;"),
            '>' if markup => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// True if the daemon replied with a method error (meaning the D-Bus connection is still healthy).
fn answered(e: &zbus::Error) -> bool {
    use zbus::fdo::Error as F;
    match e {
        zbus::Error::MethodError(..) => true,
        zbus::Error::FDO(f) => !matches!(
            **f,
            F::ServiceUnknown(_) | F::NameHasNoOwner(_) | F::NoReply(_) | F::Timeout(_) | F::TimedOut(_) | F::NoServer(_)
                | F::Disconnected(_)
        ),
        _ => false,
    }
}

/// Short user-facing error message without raw daemon internals.
fn reason(e: &zbus::Error) -> String {
    use zbus::fdo::Error as F;
    match e {
        zbus::Error::FDO(f) if matches!(**f, F::ServiceUnknown(_) | F::NameHasNoOwner(_)) => "No notification service is running",
        zbus::Error::FDO(f) if matches!(**f, F::NoReply(_) | F::Timeout(_) | F::TimedOut(_)) => {
            "The notification service did not answer"
        }
        zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut => "The notification service did not answer",
        _ if answered(e) => "The notification service refused it",
        _ => "Could not reach the notification service",
    }
    .to_owned()
}

struct Bus {
    proxy: zbus::Proxy<'static>,
    signals: zbus::proxy::SignalStream<'static>,
    markup: bool,
}

/// Connect to the notification daemon and pin to its unique bus name so restarts fail cleanly
/// instead of reusing IDs.
async fn connect() -> zbus::Result<Bus> {
    let conn = zbus::connection::Builder::session().method_timeout(Duration::from_secs(3)).build().await?;
    let named = zbus::Proxy::new(&conn, DEST, PATH, DEST).await?;
    let _: (String, String, String, String) = named.call("GetServerInformation", &()).await?;
    let owner = zbus::fdo::DBusProxy::new(&conn).await?.get_name_owner(zbus::names::BusName::try_from(DEST)?).await?;
    let proxy = zbus::Proxy::new_owned(conn, owner.to_string(), PATH, DEST).await?;
    let markup = proxy.call::<_, _, Vec<String>>("GetCapabilities", &()).await.is_ok_and(|c| c.iter().any(|c| c == "body-markup"));
    let signals = proxy.receive_all_signals().await?;
    Ok(Bus { proxy, signals, markup })
}

impl Bus {
    async fn send(&self, note: &Note, replaces: u32) -> zbus::Result<u32> {
        let hints = HashMap::from([
            ("desktop-entry", zbus::Variant::from(APP_ID)),
            ("urgency", zbus::Variant::from(if note.urgent { 2u8 } else { 1u8 })),
        ]);
        let actions: &[&str] = if note.target.is_some() { &["default", "Show"] } else { &[] };
        let summary = note.summary.replace('\0', "");
        let body = body(&note.body, self.markup);
        self.proxy.call("Notify", &(NAME, replaces, APP_ID, summary, body, actions, hints, -1i32)).await
    }

    async fn close(&self, id: u32) -> zbus::Result<()> {
        self.proxy.call("CloseNotification", &(id,)).await
    }
}

/// Subscription key wrapping the command receiver (constant hash keeps a single worker).
pub struct Worker(pub flume::Receiver<Command>);

impl Hash for Worker {
    fn hash<H: Hasher>(&self, h: &mut H) {
        "notifications".hash(h);
    }
}

struct Desk {
    commands: flume::Receiver<Command>,
    bus: Option<Bus>,
    ledger: Ledger,
    /// Pending Wayland activation tokens sent just before ActionInvoked.
    tokens: HashMap<u32, String>,
}

enum Input {
    Command(Command),
    Signal(zbus::Message),
    Lost,
}

pub fn run(w: &Worker) -> BoxStream<'static, Event> {
    let desk = Desk { commands: w.0.clone(), bus: None, ledger: Ledger::default(), tokens: HashMap::new() };
    stream::unfold(desk, |mut desk| async move {
        let event = desk.next().await?;
        Some((event, desk))
    })
    .filter_map(future::ready)
    .boxed()
}

impl Desk {
    async fn next(&mut self) -> Option<Option<Event>> {
        let input = match &mut self.bus {
            Some(bus) => match future::select(pin!(self.commands.recv_async()), bus.signals.next()).await {
                Either::Left((command, _)) => Input::Command(command.ok()?),
                Either::Right((Some(signal), _)) => Input::Signal(signal),
                Either::Right((None, _)) => Input::Lost,
            },
            None => Input::Command(self.commands.recv_async().await.ok()?),
        };
        Some(match input {
            Input::Command(command) => self.execute(command).await,
            Input::Signal(signal) => self.signal(&signal),
            Input::Lost => {
                self.forget();
                None
            }
        })
    }

    /// Drop tracked IDs after losing the bus connection.
    fn forget(&mut self) {
        self.bus = None;
        self.ledger = Ledger::default();
        self.tokens.clear();
    }

    async fn execute(&mut self, command: Command) -> Option<Event> {
        if let Command::Seen(target) = &command
            && !self.ledger.knows(target)
        {
            return None;
        }
        let test = matches!(command, Command::Test);
        let again = (self.bus.is_some() && !matches!(command, Command::Seen(_))).then(|| command.clone());
        let mut result = self.apply(command).await;
        // A restarted daemon leaves the pinned name dead: reconnect once instead of dropping this notice.
        if let Some(command) = again
            && result.as_ref().is_err_and(|e| !answered(e))
        {
            self.forget();
            result = self.apply(command).await;
        }
        if let Err(e) = &result {
            eprintln!("desktop notification not sent: {e}");
            if !answered(e) {
                self.forget();
            }
        }
        self.tokens.retain(|id, _| self.ledger.target(*id).is_some());
        test.then(|| Event::Tested(result.map_err(|e| reason(&e))))
    }

    async fn apply(&mut self, command: Command) -> zbus::Result<()> {
        if self.bus.is_none() {
            let bus = connect().await?;
            self.forget();
            self.bus = Some(bus);
        }
        let Some(bus) = &self.bus else { return Ok(()) };
        match command {
            Command::Send(note) => {
                let replaces = note.target.as_ref().filter(|_| note.replace).map_or(0, |t| self.ledger.replaces(t));
                let id = bus.send(&note, replaces).await?;
                if let Some(target) = note.target {
                    self.ledger.sent(id, replaces, target, note.replace);
                }
            }
            Command::Test => {
                let note = Note {
                    summary: "Cosmic Rex test notification".into(),
                    body: "Desktop notifications reach this desktop.".into(),
                    target: None,
                    urgent: false,
                    replace: false,
                };
                bus.send(&note, 0).await?;
            }
            Command::Seen(target) => {
                for id in self.ledger.seen(&target) {
                    // A daemon refusal means the notification is already gone.
                    match bus.close(id).await {
                        Err(e) if !answered(&e) => return Err(e),
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    fn signal(&mut self, signal: &zbus::Message) -> Option<Event> {
        let header = signal.header();
        match header.member()?.as_str() {
            "ActivationToken" => {
                let (id, token): (u32, String) = signal.body().deserialize().ok()?;
                if self.ledger.target(id).is_some() && token.len() <= TOKEN_MAX {
                    self.tokens.insert(id, token);
                }
                None
            }
            "ActionInvoked" => {
                let (id, action): (u32, String) = signal.body().deserialize().ok()?;
                let target = (action == "default").then(|| self.ledger.click(id)).flatten()?;
                Some(Event::Clicked(target, self.tokens.remove(&id)))
            }
            "NotificationClosed" => {
                let (id, _reason): (u32, u32) = signal.body().deserialize().ok()?;
                self.ledger.closed(id);
                self.tokens.remove(&id);
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(window: &str) -> Target {
        Target::tab("box", "s", window)
    }

    #[test]
    fn one_notification_per_tab_replaced_closed_when_seen_and_clicked_once() {
        let mut l = Ledger::default();
        assert_eq!(l.replaces(&target("1")), 0, "nothing to replace yet");
        l.sent(7, 0, target("1"), true);
        l.sent(8, 0, target("2"), true);
        assert_eq!(l.replaces(&target("1")), 7);
        l.sent(7, 7, target("1"), true);
        assert_eq!(l.live.len(), 2, "replaced, not added");
        assert_eq!(l.click(7), Some(target("1")));
        assert_eq!(l.click(7), None, "a click is followed once");
        assert_eq!(l.click(99), None, "not ours");
        assert_eq!(l.seen(&target("1")), [7]);
        assert_eq!(l.seen(&target("1")), Vec::<u32>::new(), "a close is never tried twice");
        l.closed(8);
        assert_eq!(l.target(8), None, "dismissed on the desktop");
        l.sent(9, 0, target("3"), true);
        l.click(9);
        l.sent(9, 9, target("3"), true);
        assert_eq!(l.click(9), Some(target("3")), "a replacement is a new notification");
    }

    #[test]
    fn a_programs_own_notification_is_never_replaced_but_closes_with_its_tab() {
        let mut l = Ledger::default();
        l.sent(1, 0, target("1"), false);
        assert_eq!(l.replaces(&target("1")), 0, "a program's message stays");
        assert!(l.knows(&target("1")));
        l.sent(2, 0, target("1"), true);
        assert_eq!(l.replaces(&target("1")), 2, "only the state update is replaced");
        assert_eq!(l.seen(&target("1")), [1, 2], "seeing the tab closes both");
        l.sent(3, 0, Target::machine("box"), true);
        assert_eq!(l.replaces(&Target::machine("box")), 3);
        assert_eq!(l.replaces(&target("1")), 0, "a box's note is not its tab's");
    }

    #[test]
    fn the_oldest_is_forgotten_past_the_limit() {
        let mut l = Ledger::default();
        for id in 1..=u32::try_from(REMEMBERED).unwrap() + 1 {
            l.sent(id, 0, target(&id.to_string()), true);
        }
        assert_eq!(l.live.len(), REMEMBERED);
        assert_eq!(l.target(1), None);
        assert!(l.target(2).is_some());
    }

    #[test]
    fn program_text_is_escaped_only_where_the_service_reads_markup() {
        let text = "猫 &amp; <\0b>done</b>\n'\"";
        assert_eq!(body(text, true), "猫 &amp;amp; &lt;b&gt;done&lt;/b&gt;\n'\"");
        assert_eq!(body(text, false), "猫 &amp; <b>done</b>\n'\"");
    }

    #[test]
    fn only_a_reply_from_the_service_keeps_the_connection_and_reasons_stay_short() {
        let refused: zbus::Error = zbus::fdo::Error::Failed("private daemon details".into()).into();
        assert!(answered(&refused));
        assert_eq!(reason(&refused), "The notification service refused it");
        let gone: zbus::Error = zbus::fdo::Error::ServiceUnknown("x".into()).into();
        assert!(!answered(&gone));
        assert_eq!(reason(&gone), "No notification service is running");
        let slow: zbus::Error = std::io::Error::from(std::io::ErrorKind::TimedOut).into();
        assert!(!answered(&slow));
        assert_eq!(reason(&slow), "The notification service did not answer");
    }

    /// Posts one test notification on this desktop and closes it at once:
    /// `cargo test -p cosmic-rex -- --ignored desktop`.
    #[test]
    #[ignore = "posts a notification on this desktop"]
    fn desktop_round_trip() {
        let (tx, rx) = flume::unbounded();
        let note = Note { summary: "Cosmic Rex check".into(), body: "Closes by itself.".into(), target: Some(target("t")), urgent: false, replace: true };
        tx.send(Command::Send(note)).unwrap();
        tx.send(Command::Seen(target("t"))).unwrap();
        drop(tx);
        let mut desk = Desk { commands: rx, bus: None, ledger: Ledger::default(), tokens: HashMap::new() };
        let done = cosmic::iced::futures::executor::block_on(async {
            assert!(desk.next().await.is_some());
            assert!(desk.bus.is_some(), "reached the notification service");
            assert_eq!(desk.ledger.live.len(), 1, "sent");
            assert!(desk.next().await.is_some());
            assert!(desk.ledger.live.is_empty(), "closed");
            desk.bus.is_some()
        });
        assert!(done, "still connected after closing");
    }
}
