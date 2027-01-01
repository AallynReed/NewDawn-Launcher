//! The Updates tab: what each version of the game, the launcher and the server changed. The server
//! gives its log to the Network, which adds the launcher's own. Nothing about the player is sent.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::time::{Duration, Instant};

use iced::widget::text::Wrapping;
use iced::widget::{Column, button, column, container, row, scrollable, space};
use iced::{Alignment, Length, Padding, Task};
use serde::Deserialize;
use ureq::Agent;

use crate::app::{self, Launcher, work};
use crate::keys::reach;
use crate::look::{self, Role, strong, words};
use crate::tabs::Heading;
use crate::view::{Part, steady, tab};
use crate::{network, server};

const ANSWER_MAX: u64 = 2 * 1024 * 1024;

/// The Network's answers may be as old, so asking sooner says nothing new.
const FRESH: Duration = Duration::from_secs(60);

/// The list, which the arrow keys scroll.
pub const LIST: &str = "changes";

/// The longest text that is shown whole.
const LONGEST: usize = 500;

/// What an update is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Of {
    Game,
    Launcher,
    Server,
}

impl Of {
    const ALL: [Self; 3] = [Self::Game, Self::Launcher, Self::Server];

    fn text(self) -> &'static str {
        match self {
            Self::Game => t!("changes.game"),
            Self::Launcher => t!("changes.launcher"),
            Self::Server => t!("changes.server"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct Update {
    of: Of,
    version: String,
    #[serde(default)]
    title: String,
    /// Unix milliseconds.
    at: i64,
    /// By their kind, which is the owner's own word.
    changes: BTreeMap<String, Vec<String>>,
}

/// The updates, the newest first.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Log {
    updates: Vec<Update>,
}

#[derive(Default)]
pub struct Changes {
    pub open: bool,
    /// The server that is asked about, or was last.
    server: Option<String>,
    asked: Option<Instant>,
    asking: bool,
    said: Option<Result<Log, String>>,
    /// Those shown; all of them without one.
    of: Option<Of>,
    /// Whether those that the player folded or unfolded are open. Of the others the newest is.
    turned: BTreeMap<(Of, String), bool>,
}

#[derive(Clone)]
pub enum Message {
    Show,
    Again,
    Only(Option<Of>),
    /// Opens the update, or folds it.
    Turn(Of, String, bool),
    /// What the Network said about the server at this address.
    Said(String, Result<Log, String>),
}

fn send(message: Message) -> app::Message {
    app::Message::Changes(message)
}

fn ask(agent: &Agent, site: &str, server: &str) -> Result<Log, String> {
    let mut url = format!("{site}/v1/updates?address=");
    for byte in server.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => url.push(byte.into()),
            other => _ = write!(url, "%{other:02X}"),
        }
    }
    // A Network from before the update logs has none.
    let Some(bytes) = server::found(agent, &url, ANSWER_MAX)? else { return Ok(Log::default()) };
    serde_json::from_slice(&bytes)
        .map_err(|_| t!("server.the_address_answered_but_not_as").to_owned())
}

impl Changes {
    /// Asks about `server` again once the last answer is old, or at once when the player wants it.
    pub fn look(&mut self, agent: &Agent, server: &str, now: bool) -> Task<app::Message> {
        let Some(site) = network::site() else { return Task::none() };
        if self.server.as_deref() != Some(server) {
            *self = Self { open: self.open, server: Some(server.to_owned()), ..Self::default() };
        }
        let fresh = self.asked.is_some_and(|asked| asked.elapsed() < FRESH);
        if self.asking || (fresh && !now) {
            return Task::none();
        }
        (self.asking, self.asked) = (true, Some(Instant::now()));
        let (agent, server) = (agent.clone(), server.to_owned());
        work(move || {
            let said = ask(&agent, site, &server);
            send(Message::Said(server, said))
        })
    }

    /// Takes what the player did in the tab, and the Network's answer.
    pub fn update(&mut self, message: Message) {
        match message {
            Message::Only(of) => self.of = of,
            Message::Turn(of, version, open) => _ = self.turned.insert((of, version), open),
            Message::Said(server, said) if self.server.as_ref() == Some(&server) => {
                self.asking = false;
                // What is known stays when the Network does not answer.
                if said.is_ok() || !matches!(self.said, Some(Ok(_))) {
                    self.said = Some(said);
                }
            }
            Message::Said(..) | Message::Show | Message::Again => {}
        }
    }

    fn updates(&self) -> &[Update] {
        match &self.said {
            Some(Ok(log)) => &log.updates,
            _ => &[],
        }
    }
}

/// The tab, in a launcher that knows a Network.
pub fn heading(app: &Launcher) -> Option<Heading> {
    let there = app.server.is_some() && network::site().is_some();
    there.then(|| (t!("changes.updates"), app.at_changes(), send(Message::Show)))
}

/// The colour for a kind of change, by the words that most logs use; others are the owner's own.
fn colour(kind: &str) -> Role {
    match kind.to_lowercase().as_str() {
        "added" | "new" => look::MARK,
        "fixed" | "fixes" => look::LINK,
        "removed" | "known issues" => look::BAD,
        _ => look::INK_2,
    }
}

fn kind<'a>(name: &'a str, lines: &'a [String]) -> Part<'a> {
    let name = strong(look::short(name, 30), 13.0).style(look::ink(colour(name)));
    let name = container(name).padding([3, 9]).style(look::filled(look::FIELD));
    let lines = lines.iter().map(|line| {
        let dot = container(space()).width(5).height(5).style(look::filled(look::INK_2));
        let dot = container(dot).padding(Padding::ZERO.top(8));
        row![dot, words(look::short(line, LONGEST), 15.0, look::INK)].spacing(10).into()
    });
    let lines = Column::with_children(lines).spacing(5).padding(Padding::ZERO.left(2));
    column![name, lines].spacing(8).into()
}

fn update(one: &Update, open: bool) -> Part<'_> {
    let at = chrono::DateTime::from_timestamp_millis(one.at);
    let at = at.map(|at| at.with_timezone(&chrono::Local));
    let at = at.map(|at| at.format(t!("account_view.date")).to_string()).unwrap_or_default();
    let version = strong(format!("{} {}", one.of.text(), look::short(&one.version, 40)), 15.0);
    let title = (!one.title.is_empty())
        .then(|| words(look::short(&one.title, 120), 14.0, look::INK_2).width(Length::Fill));
    let count: usize = one.changes.values().map(Vec::len).sum();
    let count = many!(count, "changes.changes", count);
    let about = words(format!("{at}  ·  {count}"), 13.0, look::INK_2).wrapping(Wrapping::None);
    let sign = look::label(if open { "−" } else { "+" }).size(18);
    let head = row![container(sign).width(14), version.wrapping(Wrapping::None)];
    let head = match title {
        Some(title) => head.push(title),
        None => head.push(space::horizontal()),
    };
    let head = head.push(about).spacing(10).align_y(Alignment::Center);
    let turn = send(Message::Turn(one.of, one.version.clone(), !open));
    let head = button(head).padding([11, 14]).width(Length::Fill).style(look::fold).on_press(turn);
    let inside = open.then(|| {
        let kinds = one.changes.iter().map(|(name, lines)| kind(name, lines));
        let kinds = Column::with_children(kinds).spacing(14);
        kinds.padding(Padding { top: 4.0, right: 16.0, bottom: 16.0, left: 38.0 })
    });
    let all = column![reach(head, true)].push(inside);
    container(all).padding(1).width(Length::Fill).style(look::card).into()
}

pub fn view(app: &Launcher) -> Part<'_> {
    let changes = &app.changes;
    let all = changes.updates();
    let there: Vec<Of> =
        Of::ALL.into_iter().filter(|of| all.iter().any(|one| one.of == *of)).collect();
    let of = changes.of.filter(|of| there.contains(of));
    let only = |label, only| tab(label, of == only, send(Message::Only(only)));
    let picks = (there.len() > 1).then(|| {
        let some = there.iter().map(|one| only(one.text(), Some(*one)));
        row![only(t!("servers.all"), None)].extend(some).spacing(6)
    });
    let shown = all.iter().filter(|one| of.is_none_or(|of| of == one.of));
    let cards: Vec<Part> = shown
        .enumerate()
        .map(|(number, one)| {
            let turned = changes.turned.get(&(one.of, one.version.clone()));
            update(one, turned.copied().unwrap_or(number == 0))
        })
        .collect();
    let trouble = changes.said.as_ref().and_then(|said| said.as_ref().err());
    let nothing = matches!(changes.said, Some(Ok(_))) && all.is_empty();
    let nothing = nothing.then(|| words(t!("changes.nothing_yet"), 15.0, look::INK_2));
    let again = steady(t!("home.look_again"), (!changes.asking).then(|| send(Message::Again)));
    let top = row![column![].push(picks).push(nothing).width(Length::Fill), again];
    let all = column![top.spacing(16).align_y(Alignment::Center)]
        .push(trouble.map(|why| words(why.as_str(), 14.0, look::BAD)))
        .push(Column::with_children(cards).spacing(10))
        .spacing(12);
    let all = scrollable(all.padding(Padding::from(5).right(16))).id(LIST).style(look::scroll);
    container(all.width(Length::Fill).height(Length::Fill)).padding([16, 23]).into()
}

#[cfg(test)]
pub mod tests {
    use iced_test::simulator::Simulator;

    use super::*;
    use crate::app::tests::{look_at, press, ready};
    use crate::{home, view};

    const LOG: &str = r#"{"updates": [
        {"of": "game", "version": "2026.12.31", "title": "Winter has come", "at": 1798740000000,
         "changes": {
            "Added": ["Snow falls in the hub, and the first dungeon of the Everdark is open to those who found all of its keys.", "A damage meter with F3"],
            "Changed": ["Delves pay out at the end"],
            "Fixed": ["Collection rows that did not come", "A door that stuck"],
            "Removed": ["The old tutorial"]}},
        {"of": "launcher", "version": "2026.12.22b", "at": 1798000000000,
         "changes": {"Fixed": ["The login on Linux"]}},
        {"of": "game", "version": "2026.12.20", "at": 1797700000000,
         "changes": {"Our own word": ["Mounts jump again"]}},
        {"of": "server", "version": "0.1.0", "title": "", "at": 1797600000000,
         "changes": {"Added": ["Bans hold for all characters"]}}]}"#;

    fn sees(launcher: &Launcher, words: &str) -> bool {
        let mut window: Simulator<app::Message> = Simulator::new(view::view(launcher));
        window.find(words).is_ok()
    }

    fn said(launcher: &mut Launcher, log: Result<&str, &str>) {
        let server = launcher.server.clone().unwrap();
        let log = log.map(|log| serde_json::from_str(log).unwrap()).map_err(str::to_owned);
        let _ = launcher.update(send(Message::Said(server, log)));
    }

    #[test]
    fn the_updates_are_shown_by_what_they_are_of() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = ready(own.path());
        press(&mut launcher, "Updates", "changes-before");
        assert!(launcher.at_changes() && launcher.changes.asking);
        said(&mut launcher, Ok(r#"{"updates": []}"#));
        assert!(sees(&launcher, "There are no updates yet."));
        said(&mut launcher, Ok(LOG));
        look_at(&mut launcher, "changes", "");
        assert!(sees(&launcher, "A door that stuck"), "the newest is open");
        assert!(!sees(&launcher, "The login on Linux"));
        press(&mut launcher, "Launcher 2026.12.22b", "changes-fold");
        assert!(sees(&launcher, "The login on Linux") && sees(&launcher, "A door that stuck"));
        press(&mut launcher, "Launcher", "changes-open");
        assert!(!sees(&launcher, "Game 2026.12.31") && sees(&launcher, "The login on Linux"));
        press(&mut launcher, "Server", "changes-launcher");
        assert!(sees(&launcher, "Bans hold for all characters"));
        press(&mut launcher, "All", "changes-server");
        assert!(sees(&launcher, "Game 2026.12.20") && !sees(&launcher, "Mounts jump again"));

        said(&mut launcher, Err("The server cannot be reached."));
        assert!(sees(&launcher, "Game 2026.12.31"), "what is known stays");
        let other = Message::Said("https://other.example.org".into(), Ok(Log::default()));
        let _ = launcher.update(send(other));
        assert!(sees(&launcher, "Game 2026.12.31"), "that was another server's");
        for (tab, shown) in [("Game files", false), ("Updates", true), ("Play", false)] {
            press(&mut launcher, tab, &format!("changes-to-{shown}-{tab}"));
            assert_eq!(launcher.at_changes(), shown, "{tab}");
        }
    }

    #[test]
    fn it_asks_by_itself_once_a_minute_at_most() {
        let (agent, mut changes) = (server::agent(), Changes::default());
        let one = "https://one.example.org";
        let _ = changes.look(&agent, one, false);
        assert!(changes.asking);
        changes.update(Message::Said(one.into(), Err("no".into())));
        let _ = changes.look(&agent, one, false);
        assert!(!changes.asking && matches!(changes.said, Some(Err(_))));
        changes.update(Message::Said(one.into(), Ok(Log::default())));
        let _ = changes.look(&agent, one, true);
        assert!(changes.asking && matches!(changes.said, Some(Ok(_))));
        let _ = changes.look(&agent, "https://two.example.org", false);
        assert!(changes.asking && changes.said.is_none());
    }

    #[test]
    fn it_asks_the_network_about_the_server() {
        let ask_with = |status, body| {
            let (site, asked) = home::tests::serve(vec![(status, body)]);
            let said = ask(&server::agent(), &site, "https://a.example.org");
            let asked = asked.join().unwrap().remove(0);
            let line = "GET /v1/updates?address=https%3A%2F%2Fa.example.org HTTP/1.1";
            assert_eq!(asked.lines().next(), Some(line));
            said
        };
        assert_eq!(ask_with(200, LOG).unwrap().updates.len(), 4);
        assert!(ask_with(404, "").unwrap().updates.is_empty(), "an older Network");
        assert!(ask_with(200, "<html>").is_err() && ask_with(500, "").is_err());
    }
}
