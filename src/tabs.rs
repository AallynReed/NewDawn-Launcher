//! The tabs over the window, and what is under them: the servers to go to and a new launcher.

use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, image, responsive, row, scrollable, space};
use iced::{Alignment, Length};

use crate::app::{Launcher, Message};
use crate::keys::reach;
use crate::layouts::SIDE;
use crate::look::{self, strong, words};
use crate::view::{GEAR, Part, hint_below, link, tab};
use crate::{account_view, changes, explorer, home, servers as listed};

/// `tabs` in one line, which scrolls when the window is too narrow for them.
fn sideways<'a>(tabs: impl Into<Part<'a>>) -> Part<'a> {
    let bar = scrollable::Scrollbar::new().width(4).scroller_width(4);
    let line = scrollable(container(tabs).padding([7, 3]));
    let line = line.direction(scrollable::Direction::Horizontal(bar)).style(look::scroll);
    container(line).width(Length::Fill).into()
}

/// A tab: its words, whether it is the one shown, and what it does.
pub type Heading = (&'static str, bool, Message);

fn headings(app: &Launcher) -> Vec<Heading> {
    let play = !app.explorer.open && !app.shots.open && !app.account.open && !app.at_home();
    let play = play && !app.servers.open && !app.at_changes();
    let files = Message::Explorer(explorer::Message::Show);
    let mut all = vec![(t!("tabs.play"), play, Message::ShowPlay)];
    all.extend(listed::heading(app));
    all.extend(home::heading(app));
    all.extend(changes::heading(app));
    all.push((t!("explorer.game_files"), app.explorer.open, files));
    all.push((t!("tabs.screenshots"), app.shots.open, Message::ShowShots));
    all.extend(account_view::heading(app));
    all
}

/// The menu at the side, in place of the tabs over the window.
pub fn side(app: &Launcher) -> Part<'_> {
    let wide = |label, shown, press: Option<Message>| {
        let label = look::label(label).size(15);
        let button = button(label).padding([10, 16]).width(Length::Fill).style(look::tab(shown));
        reach(button.on_press_maybe(press), true)
    };
    let mark = look::mark().map(|mark| image(mark).width(36).height(36));
    let name = strong("New Dawn", 17.0).wrapping(Wrapping::None);
    let head = row![].push(mark).push(name).spacing(8).align_y(Alignment::Center);
    let head = container(head).padding([4, 10]);
    let mut all = column![head, space().height(6)].spacing(4);
    for (label, shown, press) in headings(app) {
        all = all.push(wide(label.to_owned(), shown, Some(press)));
    }
    let servers = app.settings.servers();
    if servers.len() > 1 {
        let label = words(t!("tabs.server"), 13.0, look::INK_2);
        all = all.push(container(label).padding(iced::Padding::from([0, 16]).top(12)));
        let switch = app.may_switch();
        for address in servers {
            let name = look::short(app.settings.server_name(&address), 24);
            let now = app.server.as_ref() == Some(&address);
            all =
                all.push(wide(name, now, (now || switch).then_some(Message::OpenServer(address))));
        }
    }
    let newer = app.newer.as_ref().map(|version| {
        let said = words(t!("tabs.launcher_is_out", version), 13.0, look::INK);
        let said = column![said, link(t!("tabs.update_it_now"), Message::UpdateLauncher)];
        container(said).padding([8, 16]).width(Length::Fill).style(look::filled(look::LIT))
    });
    let settings = wide(t!("view.settings").to_owned(), false, Some(Message::OpenSettings));
    let all = scrollable(all).style(look::scroll).height(Length::Fill);
    let all = column![all].push(newer).push(settings);
    let all = container(all.spacing(6)).padding([14, 8]).width(SIDE).height(Length::Fill);
    all.style(look::filled(look::PANEL)).into()
}

/// About how wide `label` is at 15 pixels.
fn wide(label: &str) -> f32 {
    let own = |letter: char| match letter {
        '\u{2e80}'.. => 15.0,
        '\u{400}'..'\u{530}' => 8.6,
        _ => 7.6,
    };
    label.chars().map(own).sum()
}

/// About how wide the tabs are, with the icon and the room around the version.
fn wide_tabs(app: &Launcher) -> f32 {
    headings(app).iter().map(|(label, ..)| wide(label) + 38.0).sum::<f32>() + 70.0
}

/// The way to the settings, on every tab: its word where all of the line fits, else a wheel.
fn settings(app: &Launcher, room: f32) -> Part<'_> {
    let label = t!("view.settings");
    let version = t!("view.version", version = crate::VERSION);
    if wide_tabs(app) + wide(label) + 38.0 + 0.87 * wide(&version) <= room {
        return tab(label, app.settings_open, Message::OpenSettings);
    }
    let gear = look::label(GEAR).size(18).font(look::ICONS);
    let gear = button(gear).padding([7, 8]).style(look::tab(app.settings_open));
    hint_below(reach(gear.on_press(Message::OpenSettings), true), label)
}

/// The tabs over the window: the game, its files, its screenshots and the account.
pub fn tabs(app: &Launcher) -> Part<'_> {
    let newer = app.newer.as_ref().map(|version| {
        let said = words(t!("tabs.launcher_is_out", version), 14.0, look::INK);
        row![said, link(t!("tabs.update_it_now"), Message::UpdateLauncher)]
            .spacing(12)
            .align_y(Alignment::Center)
    });
    column![line(responsive(|room| first(app, room.width)).into(), TABS)]
        .push(servers(app).map(|servers| line(servers.into(), SERVERS)))
        .push(newer.map(|newer| line(newer.into(), NEWER)))
        .into()
}

fn line(line: Part<'_>, high: f32) -> Part<'_> {
    let line = container(line).padding([0, 28]).width(Length::Fill).align_y(Alignment::Center);
    line.height(Length::Fixed(high)).style(look::filled(look::PANEL)).into()
}

/// The first line, in a place as wide as `room`.
fn first(app: &Launcher, room: f32) -> Part<'_> {
    let mark = look::mark().map(|mark| image(mark).width(32).height(32));
    let mark = mark.map(|mark| container(mark).padding(iced::Padding::ZERO.right(10)));
    let all = headings(app).into_iter().map(|(label, shown, press)| tab(label, shown, press));
    // The wheel to the settings takes 40.
    let left = room - wide_tabs(app) - 40.0;
    let own = t!("view.version", version = crate::VERSION);
    let own = if 0.87 * wide(&own) <= left { own } else { crate::VERSION.to_owned() };
    let fits = 0.87 * wide(&own) <= left;
    let own = words(own, 13.0, look::INK_2).wrapping(Wrapping::None);
    let own = container(own).padding(iced::Padding::ZERO.left(8));
    let tabs = row![].push(mark);
    let tabs = match fits {
        true => tabs.extend(all).push(space::horizontal()),
        false => tabs.push(sideways(row(all).spacing(6))),
    };
    let tabs = tabs.push(settings(app, room)).push(own).spacing(6);
    tabs.align_y(Alignment::Center).height(Length::Fill).into()
}

/// The servers to go to, when there are several.
fn servers(app: &Launcher) -> Option<iced::widget::Row<'_, Message>> {
    let servers = app.settings.servers();
    if servers.len() < 2 {
        return None;
    }
    let switch = app.may_switch();
    let tabs = servers.into_iter().map(|address| {
        let name = look::short(app.settings.server_name(&address), 24);
        let now = app.server.as_ref() == Some(&address);
        tab(name, now, (now || switch).then_some(Message::OpenServer(address)))
    });
    let label = words(t!("tabs.server"), 13.0, look::INK_2);
    Some(row![label, sideways(row(tabs).spacing(6))].spacing(10).align_y(Alignment::Center))
}

/// The height of [`tabs`].
pub fn high(app: &Launcher) -> f32 {
    let servers = if app.settings.servers().len() < 2 { 0.0 } else { SERVERS };
    let newer = if app.newer.is_none() { 0.0 } else { NEWER };
    TABS + servers + newer
}

const TABS: f32 = 48.0;
const SERVERS: f32 = 50.0;
const NEWER: f32 = 40.0;
