//! The tabs over the window, and what is under them: the servers to go to and a new launcher.

use iced::widget::{column, container, image, row, scrollable, space};
use iced::{Alignment, Length};

use crate::app::{Launcher, Message};
use crate::look::{self, words};
use crate::view::{Part, link, tab};
use crate::{account_view, explorer, home, servers as listed};

/// `tabs` in one line, which scrolls when the window is too narrow for them.
fn sideways<'a>(tabs: impl Into<Part<'a>>) -> Part<'a> {
    let bar = scrollable::Scrollbar::new().width(4).scroller_width(4);
    let line = scrollable(container(tabs).padding([7, 3]));
    let line = line.direction(scrollable::Direction::Horizontal(bar)).style(look::scroll);
    container(line).width(Length::Fill).into()
}

/// The tabs over the window: the game, its files, its screenshots and the account.
pub fn tabs(app: &Launcher) -> Part<'_> {
    let show = Message::Explorer(explorer::Message::Show);
    let files = tab(t!("explorer.game_files"), app.explorer.open, show);
    let play = !app.explorer.open && !app.shots.open && !app.account.open && !app.at_home();
    let play = play && !app.servers.open;
    let shots = tab(t!("tabs.screenshots"), app.shots.open, Message::ShowShots);
    let mark = look::mark().map(|mark| container(image(mark).width(32).height(32)).padding([0, 6]));
    let play = tab(t!("tabs.play"), play, Message::ShowPlay);
    let tabs = row![]
        .push(mark)
        .push(play)
        .push(listed::heading(app))
        .push(home::heading(app))
        .push(files)
        .push(shots);
    let tabs = tabs.push(account_view::heading(app));
    let newer = app.newer.as_ref().map(|version| {
        let said = words(t!("tabs.launcher_is_out", version), 14.0, look::INK);
        row![said, link(t!("tabs.update_it_now"), Message::UpdateLauncher)]
            .spacing(12)
            .align_y(Alignment::Center)
    });
    let own = words(t!("view.version", version = crate::VERSION), 13.0, look::INK_2);
    let tabs =
        tabs.push(space::horizontal()).push(own.wrapping(iced::widget::text::Wrapping::None));
    let tabs = tabs.spacing(6).align_y(Alignment::Center);
    let line = |line, high| {
        let line = container(line).padding([0, 28]).width(Length::Fill).align_y(Alignment::Center);
        line.height(Length::Fixed(high)).style(look::filled(look::PANEL))
    };
    column![line(tabs, TABS)]
        .push(servers(app).map(|servers| line(servers, SERVERS)))
        .push(newer.map(|newer| line(newer, NEWER)))
        .into()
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
