//! The Play tab in the layouts that the player can pick in the settings, for accounts that are
//! signed in. Signing in looks the same in all of them (`crate::view`).

use iced::widget::text::Wrapping;
use iced::widget::{
    Column, Row, Space, button, center, column, container, mouse_area, opaque, responsive, row,
    scrollable, space, stack, toggler,
};
use iced::{Alignment, Length, Size};

use crate::account;
use crate::account_view::{best_class, grouped, played};
use crate::app::{Launcher, Leaver, Message, Place};
use crate::faces::face;
use crate::keys::{self, reach};
use crate::look::{self, strong, words};
use crate::network;
use crate::settings::Layout;
use crate::view::{
    self, Part, eye, fitted, going, link, main_button, refresh, source, trouble, versions,
    versions_line,
};

/// The width of the menu at the side.
pub const SIDE: f32 = 180.0;
/// The height of the part under the cards.
const FOOT: f32 = 170.0;
/// The height of the cards with the room around them.
const CARDS: f32 = 206.0;
/// The height of the bar with the room around it.
const DOCK: f32 = 160.0;
/// The width of the part beside the side menu that is about the account picked.
const PICKED: f32 = 280.0;
/// The least height under the main button there that the stats are shown in.
const STATS: f32 = 170.0;

/// How much of the Play tab the banner fills.
pub enum Board {
    /// All but this much at the bottom.
    But(f32),
    /// This much at the top.
    Only(f32),
}

/// The height of a banner `width` wide over the accounts, in a window `height` high: all of a
/// picture as wide as most are where there is room. The launcher's `own` fits any height, and of a
/// server's the words in it are never cut.
fn high(width: f32, height: f32, own: bool) -> f32 {
    let whole = width * 440.0 / 1880.0;
    let words = (whole * 0.77).min(height * 0.42);
    let least = if own { height * 0.258 } else { (height * 0.3).max(words) };
    whole.min(least)
}

/// The Play tab without the tabs, and the place of the banner behind it, in a window of `size`.
pub fn view(app: &Launcher, size: Size) -> Option<(Part<'_>, Board)> {
    if app.server.is_none() || app.asks_name() {
        return None;
    }
    // A picture has its words in its middle, so little lies over it.
    let picture = app.has_picture();
    match app.settings.layout {
        Layout::Classic => None,
        Layout::Cards => Some((cards(app), Board::But(if picture { FOOT + CARDS } else { FOOT }))),
        Layout::Side => {
            let width = size.width - if app.at_side() { SIDE } else { 0.0 };
            let high = high(width, size.height, app.banners.is_empty());
            Some((side(app, size, high), Board::Only(high)))
        }
        Layout::Bar => Some((bar(app), Board::But(if picture { DOCK } else { 0.0 }))),
    }
}

/// One of the accounts to play with.
struct One<'a> {
    /// What its face is made from.
    name: &'a str,
    label: String,
    now: Option<&'static str>,
    banned: bool,
    lit: bool,
    press: Message,
}

/// The accounts of the Network account `user`, or those that belong to none.
fn those<'a>(app: &'a Launcher, user: Option<&str>) -> Vec<One<'a>> {
    let several = app.plays_several();
    let chosen = app.chosen().filter(|_| app.chosen_network().is_none());
    let mut names = app.accounts();
    names.retain(|name| app.player_of(name).as_deref() == user);
    let banned = user.is_some_and(|user| app.bans(user));
    let one = |name: &'a str| {
        let lit = if several { app.is_together(name) } else { chosen == Some(name) };
        let press = match several {
            true => Message::Together(name.to_owned(), !lit),
            false => Message::Pick(name.to_owned()),
        };
        let now = view::now(app, name).or(banned.then(|| t!("view.banned")));
        One { name, label: app.label(name), now, banned, lit, press }
    };
    names.into_iter().map(one).collect()
}

/// A Network account that has no character here yet, where others could be picked too.
fn newcomer<'a>(app: &'a Launcher, user: &'a str) -> Option<One<'a>> {
    let there = app.new_networks().contains(&user);
    let alone = app.accounts().len() + app.new_networks().len() < 2;
    (there && !alone && !app.plays_several()).then(|| One {
        name: user,
        label: network::hidden(user),
        now: Some(t!("network.no_character")),
        banned: false,
        lit: app.chosen_network() == Some(user),
        press: Message::PickNetwork(user.to_owned()),
    })
}

fn everyone(app: &Launcher) -> Vec<One<'_>> {
    let mut all = Vec::new();
    for user in app.networks_here() {
        all.extend(those(app, Some(user)));
        all.extend(newcomer(app, user));
    }
    all.extend(those(app, None));
    all
}

/// Who plays next, in large letters.
fn picked(app: &Launcher) -> String {
    if app.plays_several() {
        let count = app.accounts().iter().filter(|name| app.is_together(name)).count();
        return t!("layouts.picked", count);
    }
    match (app.chosen_network(), app.chosen()) {
        (Some(user), _) => network::hidden(user),
        (None, Some(name)) => app.label(name),
        (None, None) => String::new(),
    }
}

/// Whose face is shown beside [`picked`].
fn facing(app: &Launcher) -> &str {
    let mut several = app.accounts().into_iter().filter(|name| app.is_together(name));
    let first = several.next().filter(|_| app.plays_several());
    first.or(app.chosen_network()).or(app.chosen()).unwrap_or_default()
}

/// What makes another character or adds an account, by what the server takes.
fn another(app: &Launcher) -> Option<(&'static str, Message)> {
    if let Some(user) = app.may_make() {
        let label = match app.chosen_network() == Some(user) {
            true => t!("network.create_or_link"),
            false => t!("network.new_character"),
        };
        return Some((label, Message::Network(network::Message::Another)));
    }
    (!app.takes_network()).then(|| (t!("view.add_an_account"), Message::AddAccount))
}

/// What else there is to do with the accounts, but for what [`another`] does.
fn links(app: &Launcher) -> Vec<Part<'_>> {
    let add = app.takes_network().then(|| view::add(app)).flatten();
    add.into_iter().chain(view::arrange(app)).collect()
}

fn may_add(app: &Launcher) -> bool {
    !app.signing_in && !app.account.is_ending()
}

/// The switch between playing one account and several.
fn several(app: &Launcher) -> Option<Part<'_>> {
    let offered = app.accounts().len() > 1 && !app.is_banned();
    offered.then(|| {
        let switch = toggler(app.plays_several())
            .label(t!("layouts.several"))
            .on_toggle(Message::Several)
            .size(20)
            .spacing(10)
            .text_size(15)
            .font(look::font())
            .style(look::switch);
        reach(switch, true)
    })
}

fn colour(one: &One) -> look::Role {
    match one {
        One { lit: true, .. } => look::PICKED_INK,
        One { banned: true, .. } => look::BAD,
        _ => look::INK_2,
    }
}

/// `one` as a line, with a face of the height `high`.
fn line<'a>(app: &Launcher, one: One<'a>, high: f32) -> Part<'a> {
    let colour = colour(&one);
    let now = one.now.map(|now| words(now, 13.0, colour).wrapping(Wrapping::None));
    let name = strong(one.label, 16.0).wrapping(Wrapping::None);
    let said = container(column![name].push(now)).width(Length::Fill).clip(true);
    let whole = row![face(app, one.name, high), said].spacing(14).align_y(Alignment::Center);
    let press = button(whole).padding([7, 8]).width(Length::Fill);
    reach(press.style(look::tile(one.lit)).on_press(one.press), true)
}

/// The place for another character, as a line.
fn adder(app: &Launcher) -> Option<Part<'_>> {
    let (label, press) = another(app)?;
    let label = row![strong("+", 20.0), look::label(label).size(15)].spacing(12);
    let label = container(label.align_y(Alignment::Center)).padding([4, 10]);
    let press = may_add(app).then_some(press);
    let on = press.is_some();
    let button = button(label).padding([7, 8]).width(Length::Fill);
    Some(reach(button.style(look::room).on_press_maybe(press), on))
}

/// Why the player is banned, for as long as that is known.
fn ban(app: &Launcher) -> Option<Part<'_>> {
    app.is_banned().then(|| {
        let known = app.ban_here();
        let why = known.and_then(|ban| ban.told.as_deref()).map(str::trim);
        let why = why.filter(|why| !why.is_empty()).map(|why| {
            let why = look::short(why, 140);
            words(format!("{}: {why}", t!("network.ban_reason")), 14.0, look::INK)
        });
        let ends = known.and_then(|ban| crate::home::date(ban.ends.as_ref()));
        let ends = ends.map(|date| words(t!("network.ban_until", date), 14.0, look::INK_2));
        let more = link(t!("network.see_why"), Message::Network(network::Message::WhyBanned));
        let said = column![words(t!("network.banned"), 15.0, look::BAD)].push(why).push(ends);
        let said = row![said.width(Length::Fill), more].spacing(20).align_y(Alignment::Center);
        container(said).padding([8, 16]).max_width(560).style(look::warning).into()
    })
}

/// The accounts themselves: what they are called, and the way to sign them out.
fn owners(app: &Launcher) -> Vec<Part<'_>> {
    let mut all: Vec<Part> =
        app.networks_here().into_iter().map(|user| view::network_head(app, user)).collect();
    let mut names = app.accounts();
    names.retain(|name| app.player_of(name).is_none());
    all.extend(names.into_iter().map(|name| {
        let label = container(strong(app.label(name), 15.0).wrapping(Wrapping::None));
        row![label.width(Length::Fill).clip(true)].push(own(app, name)).into()
    }));
    all
}

/// The eye and the way out of an account that no Network account plays.
fn own<'a>(app: &'a Launcher, name: &'a str) -> Part<'a> {
    let revealed = app.revealed.contains(name);
    let login = revealed.then(|| words(name, 14.0, look::INK_2));
    let eye = eye(!revealed, Message::Reveal(name.to_owned()), true);
    let out = link(t!("view.sign_out"), Message::AskOut(Leaver::Account(name.to_owned())));
    row![].push(login).push(eye).push(out).spacing(10).align_y(Alignment::Center).into()
}

/// `parts` beside each other, `most` in a line.
fn in_lines(parts: Vec<Part<'_>>, most: usize, gap: f32) -> Part<'_> {
    let mut lines = Column::new().spacing(gap);
    let mut parts = parts.into_iter().peekable();
    while parts.peek().is_some() {
        let mut line = Row::new().spacing(gap);
        for _ in 0..most {
            let part = parts.next().unwrap_or_else(|| Space::new().into());
            line = line.push(container(part).width(Length::Fill));
        }
        lines = lines.push(line);
    }
    lines.into()
}

fn notice(app: &Launcher) -> Option<Part<'_>> {
    let notice = app.info.as_ref()?.notice.as_deref()?;
    let strip = container(words(notice, 14.0, look::INK)).padding([10, 28]).width(Length::Fill);
    Some(strip.style(look::filled(look::LIT)).into())
}

/// The server's name, where no picture has it.
fn name(app: &Launcher) -> Option<Part<'_>> {
    let name = app.info.as_ref().map_or("New Dawn", |info| &info.name);
    (!app.has_picture()).then(|| strong(look::short(name, 32), 34.0).into())
}

/// Every account as a card, side by side.
fn cards(app: &Launcher) -> Part<'_> {
    let all = everyone(app);
    let few = all.len() < 6;
    let mut cards: Vec<Part> = all.into_iter().map(|one| card(app, one)).collect();
    let room = another(app).map(|(label, press)| {
        // As many as there is room for, but no more than fill the line.
        let free = match app.may_make().and_then(|user| app.characters(user)) {
            Some((has, most)) => most.saturating_sub(has).clamp(1, 6 - cards.len().min(5)),
            None => 1,
        };
        (label, press, free)
    });
    if let Some((label, press, free)) = room {
        cards.extend((0..free).map(|_| empty(label, may_add(app).then(|| press.clone()))));
    }
    let high = CARDS - 28.0;
    let cards: Part = if few || cards.len() <= 6 {
        let cards = cards
            .into_iter()
            .map(|card| container(card).width(Length::Fill).max_width(210).height(high).into());
        row(cards).spacing(12).into()
    } else {
        let cards = cards.into_iter().map(|card| container(card).width(140).height(high).into());
        let bar = scrollable::Scrollbar::new().width(6).scroller_width(6);
        let line = scrollable(container(row(cards).spacing(12)).padding([0, 3]));
        line.direction(scrollable::Direction::Horizontal(bar)).style(look::scroll).into()
    };
    let cards = container(cards).padding([14, 28]).height(CARDS).width(Length::Fill);

    let users = app.networks_here();
    let others = app.accounts().iter().any(|name| app.player_of(name).is_none());
    let (label, eye) = match users.as_slice() {
        &[user] if !others => {
            let revealed = app.revealed.contains(user);
            let name = if revealed { look::short(user, 28) } else { network::hidden(user) };
            (name, Some(eye(!revealed, Message::Reveal(user.to_owned()), true)))
        }
        _ => (t!("layouts.accounts").to_owned(), None),
    };
    let menu = button(look::label(label).size(15).wrapping(Wrapping::None))
        .padding([9, 14])
        .style(look::tab(false))
        .on_press(Message::Menu(true));
    let corner = ban(app).or_else(|| name(app));
    let corner = container(column![].push(corner)).width(Length::Fill);
    let who = row![].push(eye).push(reach(menu, true)).align_y(Alignment::Center);
    let who = container(who).padding([0, 4]).style(look::card_edge);
    let top = row![corner, who].spacing(20);
    let top = container(top).padding([18, 28]).width(Length::Fill).height(Length::Fill);

    let (label, enabled, under) = view::pressed(app);
    let said = row![container(words(under, 15.0, look::INK_2)).width(Length::Fill), refresh(app)];
    let said = column![strong(picked(app), 22.0).wrapping(Wrapping::None)]
        .push(said.spacing(10).align_y(Alignment::Center))
        .extend(going(app, false))
        .push(trouble(app, Place::SignIn))
        .spacing(4)
        .padding(iced::Padding::ZERO.right(14));
    let said = scrollable(said).style(look::scroll).width(Length::Fill).height(Length::Fill);
    let press = column![main_button(label, enabled)].push(several(app)).spacing(10).width(330);
    let last = row![source(), space::horizontal(), versions_line(app)];
    let last = last.align_y(Alignment::Center);
    let foot = column![row![said, press].spacing(30).height(Length::Fill), last];
    let foot = container(foot).padding(iced::Padding::from([14, 28]).bottom(8)).height(FOOT);
    let foot = foot.width(Length::Fill).style(look::filled(look::GROUND));
    let ground = app.has_picture().then_some(look::GROUND as look::Role);
    let cards = match ground {
        Some(ground) => cards.style(look::filled(ground)),
        None => cards,
    };
    let page = column![].push(notice(app)).push(top).push(cards).push(foot);
    if app.menu { stack![page, menu_over(app)].into() } else { page.into() }
}

fn card<'a>(app: &Launcher, one: One<'a>) -> Part<'a> {
    let colour = colour(&one);
    let said = column![
        fitted(one.label, 16.0),
        words(one.now.unwrap_or(" "), 13.0, colour).width(Length::Fill).center(),
    ];
    let face = container(face(app, one.name, 80.0)).center_x(Length::Fill);
    let whole = column![face, said.spacing(2)].spacing(12);
    let press = button(center(whole)).padding([10, 6]).width(Length::Fill).height(Length::Fill);
    reach(press.style(look::tile(one.lit)).on_press(one.press), true)
}

fn empty(label: &str, press: Option<Message>) -> Part<'_> {
    let on = press.is_some();
    let whole =
        column![strong("+", 34.0), look::label(label).size(14).width(Length::Fill).center()]
            .spacing(6)
            .align_x(Alignment::Center);
    let button = button(center(whole)).padding([10, 6]).width(Length::Fill).height(Length::Fill);
    reach(button.style(look::room).on_press_maybe(press), on)
}

/// The accounts and what else there is to do with them, over the page.
fn menu_over(app: &Launcher) -> Part<'_> {
    let links = Row::with_children(links(app)).spacing(18).wrap();
    let all = Column::with_children(owners(app)).push(links).spacing(12);
    let all = scrollable(all.padding(iced::Padding::from(4).right(14))).style(look::scroll);
    let card = container(all).id(keys::OVER).padding(14).width(360).max_height(360);
    let top = if notice(app).is_some() { 104.0 } else { 62.0 };
    let card = container(opaque(card.style(look::dialog)));
    let card = card.padding(iced::Padding::from([0, 28]).top(top));
    let card = card.width(Length::Fill).height(Length::Fill).align_x(Alignment::End);
    opaque(mouse_area(card).on_press(Message::Menu(false)))
}

/// What the account picked has reached, a line for each figure.
fn stats(app: &Launcher) -> Option<Part<'_>> {
    let name = facing(app);
    if !app.settings.stats || !app.accounts().contains(&name) {
        return None;
    }
    let Some(reached) = app.reached(name) else {
        // An account with a password of its own shows them once its page was open.
        let own =
            app.player_of(name).is_none() && app.info.as_ref().is_some_and(|info| info.account);
        let more = || link(t!("layouts.see_stats"), Message::Account(account::Message::Show));
        return own.then(more);
    };
    let power = reached.power_rank.map_or_else(|| t!("account_view.none").to_owned(), grouped);
    let mut all = vec![
        (t!("account_view.power_rank"), power),
        (t!("account_view.mastery_rank"), grouped(reached.mastery)),
        (t!("account_view.geode_mastery"), grouped(reached.geode_mastery)),
        (t!("account_view.best_class"), best_class(reached)),
        (t!("account_view.classes_played"), grouped(reached.classes)),
        (t!("account_view.time_played"), played(reached.seconds)),
    ];
    all.extend(reached.credits.map(|credits| (t!("account_view.credits"), grouped(credits))));
    all.extend(reached.cubits.map(|cubits| (t!("account_view.cubits"), grouped(cubits))));
    let mut lines = column![strong(t!("layouts.stats"), 15.0)].spacing(6);
    for (label, figure) in all {
        let label = words(label, 13.0, look::INK_2).wrapping(Wrapping::None);
        let figure = words(figure, 14.0, look::INK).align_x(Alignment::End).width(Length::Fill);
        let line = row![label, figure].spacing(10).align_y(Alignment::Center);
        let rule = container(space()).width(Length::Fill).height(1).style(look::filled(look::LINE));
        lines = lines.push(rule).push(line);
    }
    Some(container(lines).padding([12, 14]).width(Length::Fill).style(look::block).into())
}

/// The accounts in the middle and the one picked at the right.
fn side(app: &Launcher, size: Size, high: f32) -> Part<'_> {
    let mut list = Column::new().spacing(8).padding(iced::Padding::from(4).right(16));
    let mut adder = adder(app);
    let makes = app.may_make().map(str::to_owned);
    for user in app.networks_here() {
        list = list.push(view::network_head(app, user));
        let here = makes.as_deref() == Some(user);
        list = list.extend(those(app, Some(user)).into_iter().map(|one| line(app, one, 44.0)));
        list = list.push(newcomer(app, user).map(|one| line(app, one, 44.0)));
        list = list.push(if here { adder.take() } else { None });
    }
    for one in those(app, None) {
        let own = own(app, one.name);
        list = list.push(row![line(app, one, 44.0), own].spacing(12).align_y(Alignment::Center));
    }
    list = list.push(adder);
    let list = scrollable(list).style(look::scroll).height(Length::Fill);
    let links = Row::with_children(links(app)).spacing(18).wrap();
    let middle = column![]
        .push(ban(app))
        .push(list)
        .push(trouble(app, Place::SignIn))
        .push(row![container(links).width(Length::Fill), source()].align_y(Alignment::End))
        .spacing(10);
    let middle = container(middle).padding([14, 24]).width(Length::Fill).height(Length::Fill);
    let middle = middle.style(look::filled(look::GROUND));

    let (label, enabled, _) = view::pressed(app);
    let said = responsive(move |size| {
        let under = words(view::pressed(app).2, 15.0, look::INK_2);
        let said = row![container(under).width(Length::Fill), refresh(app)];
        let said = said.spacing(10).align_y(Alignment::Center);
        let stats = stats(app).filter(|_| size.height > STATS);
        let said = column![said].extend(going(app, false)).push(stats).spacing(8);
        let said = said.padding(iced::Padding::ZERO.right(16));
        scrollable(said).style(look::scroll).height(Length::Fill).into()
    });
    // In a low window what is said under the button needs the room more.
    let large = if size.height < 640.0 { 56.0 } else { 96.0 };
    let right = column![container(face(app, facing(app), large)).center_x(Length::Fill)]
        .push(fitted(picked(app), 22.0))
        .push(main_button(label, enabled))
        .push(several(app))
        .push(said.height(Length::Fill))
        .push(versions(app))
        .spacing(12);
    let right = container(right).padding([18, 20]).width(PICKED).height(Length::Fill);
    let right = right.style(look::filled(look::PANEL));
    column![space().height(high)].push(notice(app)).push(row![middle, right]).into()
}

/// One bar with the account picked and the main button; the others are a press away.
fn bar(app: &Launcher) -> Part<'_> {
    let top = container(column![].push(ban(app))).width(Length::Fill);
    let name = name(app).filter(|_| !app.menu).map(|name| container(name).center_x(Length::Fill));

    let (label, enabled, under) = view::pressed(app);
    let who = column![
        strong(picked(app), 20.0).wrapping(Wrapping::None),
        words(under, 14.0, look::INK_2),
    ];
    let change = look::label(t!("layouts.change")).size(15).style(look::ink(look::LINK));
    let who =
        row![face(app, facing(app), 48.0), container(who).width(Length::Fill).clip(true), change];
    let who = button(who.spacing(16).align_y(Alignment::Center))
        .padding([9, 14])
        .width(Length::Fill)
        .style(look::tile(false))
        .on_press(Message::Menu(!app.menu));
    let play = container(main_button(label, enabled)).width(270);
    let foot = row![source(), refresh(app)]
        .push(space::horizontal())
        .push(versions_line(app))
        .spacing(14)
        .align_y(Alignment::Center);
    let dock = column![row![reach(who, true), play].spacing(12).align_y(Alignment::Center)]
        .extend(going(app, true))
        .push(trouble(app, Place::SignIn))
        .push(foot)
        .spacing(6);
    let dock = container(dock).padding(iced::Padding::from([14, 16]).bottom(10));
    let dock = dock.width(Length::Fill).style(look::filled(look::GROUND));

    let list = app.menu.then(|| {
        let mut all: Vec<Part> =
            everyone(app).into_iter().map(|one| line(app, one, 40.0)).collect();
        all.extend(adder(app));
        let links = Row::with_children(links(app)).spacing(18).wrap();
        let list = column![].push(several(app)).push(in_lines(all, 3, 8.0));
        let list = list.extend(owners(app)).push(links).spacing(12);
        let list = scrollable(list.padding(iced::Padding::from(4).right(16)));
        let list = container(list.style(look::scroll)).id(keys::OVER).padding(14);
        container(opaque(list.width(Length::Fill).max_height(430).style(look::dialog)))
            .height(Length::Fill)
            .align_y(Alignment::End)
    });
    let gap = list.is_none().then(space::vertical);
    let page = column![top].push(name).push(gap).push(list).push(dock).spacing(10);
    let page = container(page.max_width(880)).center_x(Length::Fill).padding([18, 28]);
    column![].push(notice(app)).push(page.height(Length::Fill)).into()
}

#[cfg(test)]
mod tests {
    use iced_test::simulator::Simulator;

    use super::*;
    use crate::app::tests::press;
    use crate::keys::tests::{Window, each_look};
    use crate::network::tests::joining;
    use crate::play;

    const NEW: [(Layout, &str); 3] =
        [(Layout::Cards, "cards"), (Layout::Side, "side"), (Layout::Bar, "bar")];

    /// A launcher whose Network account has the characters `names` here.
    fn with(own: &std::path::Path, names: &[&str]) -> Launcher {
        let mut launcher = joining(own);
        let server = launcher.server.clone().unwrap();
        launcher.settings.networks = vec!["first".into()];
        launcher.info.as_mut().unwrap().characters = Some(6);
        for (at, name) in names.iter().enumerate() {
            let login = format!("nw_{at}");
            launcher.settings.add_account(&server, &login);
            launcher.settings.set_network(&server, &login, true);
            launcher.settings.set_with(&server, &login, Some("first"));
            if !name.is_empty() {
                launcher.settings.set_shown(&server, &login, Some((*name).into()));
            }
        }
        launcher
    }

    fn looks(launcher: &mut Launcher, name: &str) {
        each_look(|shade, size, look| {
            let _ = launcher.update(Message::Shade(shade));
            let theme = launcher.theme.clone();
            let side = if launcher.settings.layout == Layout::Side { SIDE } else { 0.0 };
            let size = Size::new(size.width + side, size.height);
            let mut window = Window::new(crate::view::view(launcher), size);
            window.save(&theme, &format!("{name}-{look}"));
        });
    }

    #[test]
    #[ignore = "a measurement, not a check"]
    fn a_frame_of_the_whole_window_costs_little() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &["Anna", "Berta", "Carl", "Dora"]);
        launcher.season = Some(&crate::seasons::ALL[0]);
        for (layout, picture, name) in
            NEW.iter().flat_map(|(layout, name)| [(*layout, false, *name), (*layout, true, *name)])
        {
            let ours = if picture { "New Dawn" } else { "Example" };
            launcher.info.as_mut().unwrap().name = ours.into();
            let _ = launcher.update(Message::Layout(layout));
            let theme = launcher.theme.clone();
            for size in [Size::new(950.0, 986.0), Size::new(1920.0, 1000.0)] {
                let mut window = Window::new(crate::view::view(&launcher), size);
                println!(
                    "{name}, picture {picture}, {size:?}: {:?}",
                    window.frames(&theme, 1.0, 20)
                );
            }
        }
    }

    #[test]
    fn the_eye_shows_the_network_account() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &["Anna"]);
        for (layout, name) in NEW {
            let _ = launcher.update(Message::Layout(layout));
            launcher.menu = layout == Layout::Bar;
            press(&mut launcher, view::EYE, &format!("eye-{name}-hidden"));
            assert!(launcher.revealed.contains("first"), "{name}");
            press(&mut launcher, "first", &format!("eye-{name}-shown"));
            launcher.menu = layout == Layout::Bar;
            press(&mut launcher, view::EYE_SHUT, &format!("eye-{name}-shut"));
            assert!(!launcher.revealed.contains("first"), "{name}");
        }
    }

    #[test]
    fn a_network_account_signs_out_after_a_yes() {
        for (layout, name) in NEW.into_iter().chain([(Layout::Classic, "classic")]) {
            let own = tempfile::tempdir().unwrap();
            let mut launcher = with(own.path(), &["Anna", "Berta"]);
            let _ = launcher.update(Message::Theme(crate::seasons::Pick::Automatic));
            let _ = launcher.update(Message::Layout(layout));
            for (answer, left) in [("No", 1), ("Yes", 0)] {
                launcher.menu = matches!(layout, Layout::Bar | Layout::Cards);
                press(&mut launcher, "Sign out", &format!("out-{name}-{answer}-0"));
                assert_eq!(launcher.leaver, Some(Leaver::Network("first".into())), "{name}");
                press(&mut launcher, answer, &format!("out-{name}-{answer}-1"));
                assert_eq!(launcher.settings.networks.len(), left, "{name}");
                assert_eq!(launcher.accounts().len(), 2 * left, "{name}");
                assert!(launcher.leaver.is_none());
            }
        }
    }

    #[test]
    fn every_layout_says_how_many_have_the_launcher_open() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &["Anna", "Berta the Long-Named"]);
        for (layout, name) in NEW.into_iter().chain([(Layout::Classic, "classic")]) {
            let _ = launcher.update(Message::Layout(layout));
            for (told, there) in [(None, false), (Some(0), false), (Some(1204), true)] {
                launcher.info.as_mut().unwrap().launchers = told;
                let size = Size::new(crate::app::ROOM.width, crate::app::ROOM.height);
                let page = crate::view::view(&launcher);
                let settings = iced::Settings::default();
                let mut window: Simulator<Message> = Simulator::with_size(settings, size, page);
                let found = window.find("1204 in the launcher").is_ok();
                assert_eq!(found, there, "{name}, {told:?}");
            }
            looks(&mut launcher, &format!("open-{name}"));
        }
    }

    #[test]
    fn the_settings_open_from_every_tab() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &["Anna"]);
        for layout in [Layout::Classic, Layout::Cards, Layout::Side, Layout::Bar] {
            let _ = launcher.update(Message::Layout(layout));
            for tab in ["Play", "Game files", "Screenshots", "Account"] {
                let name = format!("settings-{layout:?}-{tab}");
                press(&mut launcher, tab, &format!("{name}-tab"));
                press(&mut launcher, "Settings", &format!("{name}-word"));
                assert!(launcher.settings_open, "{name}");
                press(&mut launcher, "Close", &name);
                assert!(!launcher.settings_open, "{name}");
            }
        }
    }

    #[test]
    fn every_layout_picks_and_plays() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &["Anna", "Berta", ""]);
        for (layout, name) in NEW {
            let _ = launcher.update(Message::Layout(layout));
            let _ = launcher.update(Message::Pick("nw_0".into()));
            launcher.settings.together.clear();
            let open = |launcher: &mut Launcher| {
                if layout == Layout::Bar && !launcher.menu {
                    let picked = launcher.chosen().unwrap_or_default().to_owned();
                    press(launcher, "Change", &format!("press-{name}-0-{picked}.png"));
                    assert!(launcher.menu);
                }
            };
            open(&mut launcher);
            looks(&mut launcher, &format!("{name}-three"));
            press(&mut launcher, "Berta", &format!("press-{name}-1.png"));
            assert_eq!(launcher.chosen(), Some("nw_1"));
            assert!(!launcher.menu, "it is picked");

            open(&mut launcher);
            press(&mut launcher, "", &format!("press-{name}-2.png"));
            let _ = launcher.update(Message::Several(true));
            assert!(launcher.plays_several());
            assert_eq!(launcher.together(), ["nw_1"], "the one picked is the first");
            press(&mut launcher, "Character 3", &format!("press-{name}-3.png"));
            assert_eq!(launcher.together(), ["nw_1", "nw_2"]);
            looks(&mut launcher, &format!("{name}-several"));
            assert!(crate::view::pressed(&launcher).1);
            assert_eq!(crate::view::pressed(&launcher).0, "Play 2");
            let _ = launcher.update(Message::Several(false));

            open(&mut launcher);
            press(&mut launcher, "Create new character", &format!("press-{name}-4.png"));
            assert!(launcher.signing_in && launcher.making && !launcher.menu);
            (launcher.signing_in, launcher.making) = (false, false);
            launcher.network = Default::default();
        }
    }

    #[test]
    fn the_side_menu_shows_the_stats_of_the_one_picked() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &["Anna", "Berta"]);
        let server = launcher.server.clone().unwrap();
        let _ = launcher.update(Message::Layout(Layout::Side));
        let sees = |launcher: &Launcher, words: &str| {
            let mut window: Simulator<Message> = Simulator::with_size(
                iced::Settings::default(),
                Size::new(1400.0, 860.0),
                crate::view::view(launcher),
            );
            window.find(words).is_ok()
        };
        let _ = launcher.update(Message::Pick("nw_0".into()));
        assert!(!sees(&launcher, "Stats"), "nothing is known yet");
        let all = r#"[{"name": "nw_0", "reached": {"mastery": 1000, "geode_mastery": 100,
            "power_rank": 41840, "classes": 17, "seconds": 1234567,
            "best_class": {"name": "Lunar Lancer", "level": 30}, "credits": 2500,
            "cubits": 1204000}}, {"name": "nw_1", "reached": {"mastery": 7}}]"#;
        let all = serde_json::from_str(all).unwrap();
        let told = network::Message::Reached(server, "first".into(), Ok(all));
        let _ = launcher.update(Message::Network(told));
        for words in ["41,840", "1,000", "Lunar Lancer, level 30", "1,204,000"] {
            assert!(sees(&launcher, words), "{words}");
        }
        launcher.info.as_mut().unwrap().launchers = Some(12);
        looks(&mut launcher, "side-stats");
        for (width, high) in [(1000.0, 580.0), (1400.0, 860.0), (1908.0, 1035.0)] {
            Window::new(crate::view::view(&launcher), Size::new(width, high))
                .save(&launcher.theme.clone(), &format!("side-stats-{width}"));
        }
        let _ = launcher.update(Message::Pick("nw_1".into()));
        assert!(sees(&launcher, "7") && !sees(&launcher, "41,840"));

        launcher.settings_open = true;
        launcher.appearance.shown = true;
        looks(&mut launcher, "settings-side");
        press(&mut launcher, "Show the stats of the account under the Play button", "stats.png");
        launcher.settings_open = false;
        assert!(!launcher.settings.stats && !sees(&launcher, "Stats"));
        assert!(!crate::settings::Settings::load(own.path()).stats);
    }

    #[test]
    fn every_layout_fits_every_window() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &["Anna", "Berta the Long-Named", "", "Dora"]);
        launcher.info.as_mut().unwrap().name = "New Dawn".into();
        for (layout, name) in NEW.into_iter().chain([(Layout::Classic, "classic")]) {
            let _ = launcher.update(Message::Layout(layout));
            for (width, height) in [
                (633.0, 1034.0),
                (950.0, 1034.0),
                (1000.0, 640.0),
                (950.0, 513.0),
                (1908.0, 1034.0),
            ] {
                let _ = launcher.update(Message::Sized(Size::new(width, height)));
                let scale = launcher.scale();
                let size = Size::new(width / scale, height / scale);
                let mut window: Simulator<Message> = Simulator::with_size(
                    iced::Settings::default(),
                    size,
                    crate::view::view(&launcher),
                );
                for words in ["Play", "Settings", "Screenshots"] {
                    let wheel = words == "Settings" && !launcher.at_side();
                    assert!(window.find(words).is_ok() || wheel, "{words} at {width}, {name}");
                }
                drop(window);
                Window::new(crate::view::view(&launcher), size)
                    .save(&launcher.theme.clone(), &format!("fits-{name}-{width}-{height}"));
            }
        }
    }

    #[test]
    fn the_banner_is_never_stretched_or_cut_through_its_words() {
        for (width, height) in [(820.0, 580.0), (1000.0, 512.0), (1400.0, 860.0), (1908.0, 1035.0)]
        {
            let banner = high(width - SIDE, height, false);
            let whole = (width - SIDE) * 440.0 / 1880.0;
            assert!(banner <= whole && banner <= height * 0.42, "{width} x {height}: {banner}");
            assert!(banner >= whole * 0.7, "{width} x {height}: {banner} of {whole}");
        }
    }

    #[test]
    fn every_layout_shows_what_goes_on() {
        let own = tempfile::tempdir().unwrap();
        let six = ["Anna", "Berta the Long-Named", "", "Dora", "Emil", "Frieda"];
        let mut launcher = with(own.path(), &six);
        let server = launcher.server.clone().unwrap();
        for (layout, name) in NEW {
            let _ = launcher.update(Message::Layout(layout));
            looks(&mut launcher, &format!("{name}-six"));
            launcher.info.as_mut().unwrap().name = "New Dawn".into();
            looks(&mut launcher, &format!("{name}-picture"));
            launcher.info.as_mut().unwrap().name = "Example".into();
            launcher.info.as_mut().unwrap().notice = Some("Maintenance at noon.".into());
            launcher.menu = layout != Layout::Side;
            looks(&mut launcher, &format!("{name}-open"));
            launcher.menu = false;
            launcher.info.as_mut().unwrap().notice = None;

            let of = (server.clone(), "first".to_owned());
            launcher.banned.insert(of.clone());
            looks(&mut launcher, &format!("{name}-banned"));
            let told = Some("Sold gems for money, after two warnings in the chat.".into());
            let ends = Some("2027-01-07T12:00:00Z".into());
            launcher.told.insert(of.clone(), play::Ban { banned: true, told, ends });
            looks(&mut launcher, &format!("{name}-banned-why"));
            assert!(!crate::view::pressed(&launcher).1);
            launcher.banned.clear();
        }
    }

    #[test]
    fn every_layout_takes_accounts_of_the_server_alone() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = crate::app::tests::ready(own.path());
        launcher.server = Some("https://test-layouts-own.invalid".into());
        let server = launcher.server.clone().unwrap();
        for (layout, name) in NEW {
            let _ = launcher.update(Message::Layout(layout));
            looks(&mut launcher, &format!("{name}-nobody"));
        }
        for name in ["anna", "bert"] {
            launcher.settings.add_account(&server, name);
        }
        for (layout, name) in NEW {
            let _ = launcher.update(Message::Layout(layout));
            launcher.menu = layout != Layout::Side;
            looks(&mut launcher, &format!("{name}-own"));
            let _ = launcher.update(Message::Reveal("bert".into()));
            let label = if layout == Layout::Cards { "Accounts" } else { "Account 1" };
            launcher.menu = layout == Layout::Bar;
            press(&mut launcher, label, &format!("press-{name}-own.png"));
            assert_eq!(launcher.menu, layout == Layout::Cards);
            launcher.menu = layout == Layout::Bar;
            press(&mut launcher, "Add an account", &format!("press-{name}-add.png"));
            assert!(launcher.asks_name() && !launcher.menu);
            let _ = launcher.update(Message::ShowAccounts);
        }
    }

    #[test]
    fn the_layout_is_picked_in_the_settings_and_kept() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &["Anna", "Berta"]);
        launcher.settings_open = true;
        launcher.appearance.shown = true;
        for (words, layout) in [
            ("Side menu", Layout::Side),
            ("One bar", Layout::Bar),
            ("Classic", Layout::Classic),
            ("Character cards", Layout::Cards),
        ] {
            press(&mut launcher, words, &format!("press-settings-{words}.png"));
            assert_eq!(launcher.settings.layout, layout);
            assert_eq!(crate::settings::Settings::load(own.path()).layout, layout);
        }
        looks(&mut launcher, "settings-layout");
        launcher.settings_open = false;
        for (layout, name) in NEW {
            let _ = launcher.update(Message::Layout(layout));
            let _ = launcher.update(Message::Explorer(crate::explorer::Message::Show));
            looks(&mut launcher, &format!("{name}-files"));
            let _ = launcher.update(Message::ShowPlay);
            launcher.info.as_mut().unwrap().account = true;
            let _ = launcher.update(Message::Account(crate::account::Message::Show));
            looks(&mut launcher, &format!("{name}-account"));
            let _ = launcher.update(Message::ShowPlay);
        }
    }
}
