//! The window: the banner, the server's notice, and under them the sign-in and the main button.

use std::sync::atomic::Ordering;

use iced::widget::text::Wrapping;
use iced::widget::{
    Column, button, center, checkbox, column, container, image, mouse_area, progress_bar,
    responsive, row, scrollable, space, stack, text_input, tooltip,
};
use iced::{Alignment, Element, Length, Size, mouse};

use crate::ahead;
use crate::app::{Files, Launcher, Leaver, Message, Move, Place};
use crate::files;
use crate::keys::{self, reach};
use crate::layouts::Board;
use crate::look::{self, strong, words};
use crate::measure::measure;
use crate::scene::scene;
use crate::seasons::{self, Pick};
use crate::settings::{Layout, Shade, TextSize};
use crate::texts;
use crate::{
    VERSION, account_view, appearance, bug, changes, explorer, home, layouts, network, servers,
    shots, tabs,
};

pub type Part<'a> = Element<'a, Message>;

/// The height of the part under the banner.
const BELOW: f32 = 276.0;

pub fn view(app: &Launcher) -> Part<'_> {
    let over = match app.network.step {
        Some(step) => Some(network::view(app, step)),
        None if app.bug.open => Some(bug::view(&app.bug)),
        None if app.settings_open => Some(settings(app)),
        None => None,
    };
    let asks = app.leaver.as_ref().map(|leaver| asks_out(app, leaver));
    stack![measure(&app.shown, Message::Sized), page(app)].push(over).push(asks).into()
}

/// The name of the Network account `user`, in full once the player asked to see it.
fn shown_user(app: &Launcher, user: &str) -> String {
    if app.revealed.contains(user) { user.to_owned() } else { network::hidden(user) }
}

/// Asks over the window whether `leaver` is to sign out. A press beside it is a no.
fn asks_out<'a>(app: &Launcher, leaver: &Leaver) -> Part<'a> {
    let name = match leaver {
        Leaver::Account(name) => app.label(name),
        Leaver::Network(user) => shown_user(app, user),
    };
    let answer = |label: &'a str, yes: bool| {
        let label = container(look::label(label).size(15)).center_x(Length::Fill);
        let style = if yes { look::main_button } else { look::plain_button };
        let button = button(label).padding([9, 16]).width(120).style(style);
        reach(button.on_press(Message::Out(yes)), true)
    };
    let answers = row![answer(t!("view.yes"), true), answer(t!("view.no"), false)].spacing(12);
    let said = column![
        strong(t!("view.are_you_sure"), 20.0),
        words(t!("view.about_signing_out", name = name), 15.0, look::INK),
        container(answers).center_x(Length::Fill).padding(iced::Padding::ZERO.top(6)),
    ];
    let card = container(said.spacing(12)).id(keys::ASKS).padding(22).width(440);
    let dim = |_: &iced::Theme| look::painted(iced::Color { a: 0.65, ..iced::Color::BLACK });
    let behind = center(iced::widget::opaque(card.style(look::dialog))).padding(24).style(dim);
    iced::widget::opaque(iced::widget::mouse_area(behind).on_press(Message::Out(false)))
}

/// `page` with the tabs, over it or at its side. In the latter case the launcher's version is
/// `over` the page's banner, or has a line of its own.
fn tabbed<'a>(app: &'a Launcher, page: impl Into<Part<'a>>, over: bool) -> Part<'a> {
    let page = container(page).height(Length::Fill).width(Length::Fill);
    match app.at_side() {
        true if over => {
            let version = container(own_version()).padding([4, 10]);
            let version = version.style(look::filled(look::PANEL));
            let version = container(version).padding([10, 28]).align_right(Length::Fill);
            row![tabs::side(app), stack![page, version]].into()
        }
        true => {
            let version = container(own_version()).padding(iced::Padding::from([0, 28]).top(12));
            let version = version.align_right(Length::Fill);
            row![tabs::side(app), column![version, page]].into()
        }
        false => column![tabs::tabs(app), page].into(),
    }
}

fn page(app: &Launcher) -> Part<'_> {
    if app.servers.open {
        return tabbed(app, servers::view(app), false);
    }
    if app.at_home() {
        return tabbed(app, home::view(app), false);
    }
    if app.at_changes() {
        return tabbed(app, changes::view(app), false);
    }
    if app.shots.open {
        return tabbed(app, shots::view(app), false);
    }
    if app.account.open {
        return tabbed(app, account_view::view(app), false);
    }
    if app.explorer.open {
        return tabbed(app, explorer::view(app), false);
    }
    if app.settings.layout == Layout::Side {
        return responsive(|size| board(app, size)).into();
    }
    board(app, Size::ZERO)
}

/// The Play tab over its banner, in a window of `size`.
fn board(app: &Launcher, size: Size) -> Part<'_> {
    let named = matches!(app.settings.layout, Layout::Classic | Layout::Side);
    let named = named || app.asks_name() || app.server.is_none();
    let (front, below) =
        layouts::view(app, size).unwrap_or_else(|| (classic(app), Board::But(BELOW)));
    // The software renderer draws a covering picture past its place, so the rest lies over it.
    let (left, over) = match app.at_side() {
        true => (layouts::SIDE, 0.0),
        false => (0.0, tabs::high(app)),
    };
    let (high, bottom) = match below {
        Board::But(below) => (Length::Fill, below),
        Board::Only(high) => (Length::Fixed(high), 0.0),
    };
    let under = container(banner(app, named)).height(high);
    let under = container(under).padding(iced::Padding { top: over, right: 0.0, bottom, left });
    let under = under.height(Length::Fill);
    stack![under, tabbed(app, front, true)].into()
}

/// The banner's own words, the server's notice, and under them the sign-in and the main button.
fn classic(app: &Launcher) -> Part<'_> {
    let below = if app.server.is_none() {
        address(app)
    } else {
        let sides = row![
            container(sign_in(app)).width(Length::Fill),
            container(game(app)).width(Length::Fixed(330.0)),
        ];
        sides.spacing(30).into()
    };
    let notice = app.info.as_ref().and_then(|info| info.notice.as_deref());
    let strip = notice.map(|notice| {
        let strip = container(words(notice, 14.0, look::INK)).padding([10, 28]);
        strip.width(Length::Fill).style(look::filled(look::LIT))
    });
    let below = container(below).padding([22, 28]).width(Length::Fill).height(BELOW);
    let below = below.style(look::filled(look::GROUND));
    let badge = container(source()).padding([10, 28]).align_right(Length::Fill);
    column![space::vertical(), badge].push(strip).push(below).into()
}

const SOURCE: &str = "https://github.com/TRV-NewDawn/NewDawn-Server";

/// Opens the source code of what the servers run.
pub fn source<'a>() -> Part<'a> {
    let badge = button(strong(t!("view.source_code"), 14.0))
        .padding([5, 12])
        .style(look::badge)
        .on_press(Message::Open(SOURCE.into()));
    reach(badge, true)
}

fn about_source<'a>() -> Part<'a> {
    let said = column![
        strong(t!("view.source_code"), 16.0),
        words(t!("view.the_open_source_server"), 14.0, look::INK_2),
        plain_as("source".into(), "GitHub", Some(Message::Open(SOURCE.into()))),
    ];
    let mark = look::mark().map(|mark| image(mark).width(48).height(48));
    row![].push(mark).push(said.spacing(6)).spacing(14).align_y(Alignment::Center).into()
}

/// The picture that the server has for it, or its name where it is to be `named`.
fn banner(app: &Launcher, named: bool) -> Part<'_> {
    let board: Part = match app.banners.front().cloned().or_else(look::own_banner) {
        Some(picture) => {
            let scene = app.season.map(|season| scene(season, false, app.light, app.moves()));
            // The launcher's own picture says New Dawn, so another server's name is in its corner.
            let other = app.info.as_ref().filter(|_| app.banners.is_empty());
            let other = other.filter(|info| info.name != "New Dawn").map(|info| {
                let name = strong(look::short(&info.name, 32), 16.0);
                let name = container(name).padding([5, 12]).style(look::dialog);
                container(name).padding([10, 28]).align_bottom(Length::Fill)
            });
            stack![picture].push(scene).push(other).into()
        }
        None => {
            let name = app.info.as_ref().map_or("New Dawn", |info| &info.name);
            let scene = app.season.map(|season| scene(season, true, app.light, app.moves()));
            let board = container(space()).width(Length::Fill).height(Length::Fill);
            stack![board.style(look::filled(look::BOARD))]
                .push(scene)
                .push(named.then(|| center(strong(name, 44.0))))
                .into()
        }
    };
    match app.info.as_ref().and_then(|info| info.banner_link.clone()) {
        Some(link) => keys::reach_whole(
            mouse_area(board)
                .on_press(Message::Open(link))
                .interaction(mouse::Interaction::Pointer),
        ),
        None => board,
    }
}

pub fn trouble(app: &Launcher, place: Place) -> Option<Part<'_>> {
    let (at, why) = app.trouble.as_ref()?;
    (*at == place).then(|| words(why.as_str(), 14.0, look::BAD).into())
}

pub fn plain<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    press: Option<Message>,
) -> Part<'a> {
    let on = press.is_some();
    let button = button(look::label(label).size(15))
        .padding([8, 16])
        .style(look::plain_button)
        .on_press_maybe(press);
    reach(button, on)
}

/// [`plain`] that the keyboard stays on while it cannot be pressed for a moment.
pub fn steady<'a>(label: &'a str, press: Option<Message>) -> Part<'a> {
    let button = button(look::label(label).size(15))
        .padding([8, 16])
        .style(look::plain_button)
        .on_press_maybe(press);
    reach(button, true)
}

/// [`plain`] that the keyboard is sent to by its `id`.
pub fn plain_as(id: String, label: &str, press: Option<Message>) -> Part<'_> {
    let on = press.is_some();
    let button = button(look::label(label).size(15))
        .padding([8, 16])
        .style(look::plain_button)
        .on_press_maybe(press);
    keys::reach_as(id.into(), button, on)
}

pub const EYE: &str = "\u{e7b3}";
pub const EYE_SHUT: &str = "\u{ed1a}";
pub const GEAR: &str = "\u{e713}";

/// The eye that shows a login name, or hides it again. Tab passes it by unless `tab`.
pub fn eye<'a>(shut: bool, press: Message, tab: bool) -> Part<'a> {
    let (icon, does) = if shut {
        (EYE, t!("view.show_the_login_name"))
    } else {
        (EYE_SHUT, t!("view.hide_the_login_name"))
    };
    let icon = look::label(icon).size(16).font(look::ICONS);
    let eye = button(icon).padding([8, 6]).style(look::link).on_press(press);
    hint(reach(eye, tab), does)
}

/// `part`, which says what it `does` under the mouse.
pub fn hint<'a>(part: Part<'a>, does: impl iced::widget::text::IntoFragment<'a>) -> Part<'a> {
    let hint = container(words(does, 13.0, look::INK)).padding([4, 8]).style(look::dialog);
    tooltip(part, hint, tooltip::Position::Top).into()
}

/// [`hint`] for what is at the top of the window.
pub fn hint_below<'a>(part: Part<'a>, does: impl iced::widget::text::IntoFragment<'a>) -> Part<'a> {
    let hint = container(words(does, 13.0, look::INK)).padding([4, 8]).style(look::dialog);
    tooltip(part, hint, tooltip::Position::Bottom).into()
}

/// A name in the middle of a narrow place, smaller when it is long.
pub fn fitted<'a>(name: String, size: f32) -> Part<'a> {
    let size = if name.chars().count() > 12 { size - 3.0 } else { size };
    strong(name, size).width(Length::Fill).center().into()
}

pub fn tab<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    shown: bool,
    press: impl Into<Option<Message>>,
) -> Part<'a> {
    let button = button(look::label(label).size(15))
        .padding([7, 16])
        .style(look::tab(shown))
        .on_press_maybe(press.into());
    reach(button, true)
}

pub fn link<'a>(label: impl iced::widget::text::IntoFragment<'a>, press: Message) -> Part<'a> {
    let button =
        button(look::label(label).size(15)).padding([8, 0]).style(look::link).on_press(press);
    reach(button, true)
}

fn address(app: &Launcher) -> Part<'_> {
    let field = text_input("login.example.org", &app.typed_server)
        .id("server")
        .on_input(Message::ServerTyped)
        .on_submit(Message::Connect)
        .padding([9, 12])
        .size(15)
        .style(look::field)
        .font(look::font())
        .width(Length::Fixed(360.0));
    column![
        strong(t!("view.which_server"), 20.0),
        words(t!("view.type_the_address_that_the_servers"), 15.0, look::INK_2),
        row![field, plain(t!("view.connect"), Some(Message::Connect))].spacing(10),
    ]
    .push(trouble(app, Place::Server))
    .push(app.adding_server.then(|| link(t!("view.back"), Message::AddServer(false))))
    .spacing(10)
    .into()
}

/// A Network account: its name, how many characters it has here, and the way to sign it out.
pub fn network_head<'a>(app: &'a Launcher, user: &'a str) -> Part<'a> {
    let banned = app.bans(user);
    let revealed = app.revealed.contains(user);
    let name = shown_user(app, user);
    let count = app.characters(user).filter(|(has, _)| *has > 0);
    let count = count.map(|(has, most)| t!("network.characters", has, most));
    let title = t!("network.title");
    let title = count.map_or_else(|| title.to_owned(), |count| format!("{title} · {count}"));
    let who = row![
        container(strong(name, 16.0).wrapping(Wrapping::None)).clip(true),
        eye(!revealed, Message::Reveal(user.to_owned()), true),
    ]
    .push(banned.then(|| words(t!("view.banned"), 14.0, look::BAD)));
    let who = column![who.spacing(6).align_y(Alignment::Center), words(title, 13.0, look::INK_2)];
    let out = Message::AskOut(Leaver::Network(user.to_owned()));
    let head = row![who.width(Length::Fill)]
        .push(link(t!("view.sign_out"), out))
        .spacing(14)
        .align_y(Alignment::Center);
    head.into()
}

/// A Network account and its characters on this server.
fn network_account<'a>(app: &'a Launcher, user: &'a str, several: bool) -> Part<'a> {
    let names = app.characters_of(user);
    let banned = app.bans(user);
    let head = network_head(app, user);
    let mut card = column![container(head).padding([0, 8])].spacing(3);
    if names.is_empty() {
        let chosen = app.chosen_network() == Some(user);
        let on_its_way = app.signing_in && app.entering.as_deref() == Some(user);
        let now = on_its_way.then(|| t!("view.signing_in"));
        let pick = several.then(|| Message::PickNetwork(user.to_owned()));
        card = card.push(line(t!("network.no_character").to_owned(), now, several && chosen, pick));
    }
    let together = app.accounts().len() > 1 && !banned;
    let chosen = app.chosen().filter(|_| app.chosen_network().is_none());
    for name in names {
        let pick = several.then(|| Message::Pick(name.to_owned()));
        let line = line(app.label(name), now(app, name), several && chosen == Some(name), pick);
        card = card.push(
            row![line]
                .push(together.then(|| with_others(app, name)))
                .spacing(10)
                .align_y(Alignment::Center),
        );
    }
    container(card).padding(iced::Padding::from([4, 8]).bottom(8)).style(look::card).into()
}

/// A character, lit when it plays next, with what it does now.
fn line<'a>(name: String, now: Option<&'a str>, chosen: bool, pick: Option<Message>) -> Part<'a> {
    let name = look::label(name).size(15).wrapping(Wrapping::None);
    let now = now.map(|now| look::label(now).size(14));
    let whole = row![container(name).width(Length::Fill).clip(true)].push(now).spacing(10);
    let whole = whole.align_y(Alignment::Center);
    if pick.is_none() {
        let whole = container(whole).padding([6, 9]).width(Length::Fill);
        return whole.style(look::picked).into();
    }
    let button = button(whole).padding([6, 8]).width(Length::Fill);
    reach(button.style(look::tab(chosen)).on_press_maybe(pick), true)
}

/// What the account `name` does now.
pub fn now(app: &Launcher, name: &str) -> Option<&'static str> {
    match () {
        () if app.plays(name) => Some(t!("view.playing")),
        () if app.resuming.as_deref() != Some(name) => None,
        () if app.checking_mods => Some(t!("view.checking")),
        () => Some(t!("view.signing_in")),
    }
}

/// Whether the account `name` starts with the others.
fn with_others<'a>(app: &Launcher, name: &str) -> Part<'a> {
    let name = name.to_owned();
    let tick = checkbox(app.is_together(&name))
        .label(t!("view.together"))
        .size(16)
        .spacing(6)
        .text_size(13)
        .on_toggle(move |on| Message::Together(name.clone(), on))
        .style(look::check)
        .font(look::font());
    hint(reach(tick, true), t!("view.start_this_one_with_the_others"))
}

/// Everyone who is signed in. The main button plays the one that is picked.
fn accounts(app: &Launcher) -> Part<'_> {
    let free = !app.signing_in && !app.account.is_ending();
    let ready = matches!(app.files, Files::Ready) && app.info.is_some() && free;
    let mut names = app.accounts();
    let users = app.networks_here();
    let together_too = names.len() > 1;
    let several = names.len() + app.new_networks().len() > 1;
    names.retain(|name| app.player_of(name).is_none());
    let chosen = app.chosen().filter(|_| app.chosen_network().is_none());
    let rows = names.into_iter().map(|name| {
        let now = now(app, name).map(|now| words(now, 14.0, look::INK_2));
        let revealed = app.revealed.contains(name);
        let login = revealed.then(|| words(name, 14.0, look::INK_2));
        let label: Part = match several {
            true => tab(app.label(name), chosen == Some(name), Message::Pick(name.to_owned())),
            false => strong(app.label(name), 16.0).wrapping(Wrapping::None).into(),
        };
        let names = row![label].push(login).spacing(10).align_y(Alignment::Center);
        let whole = row![]
            .push(together_too.then(|| with_others(app, name)))
            .push(container(names).width(Length::Fill).clip(true))
            .push(now)
            .push(eye(!revealed, Message::Reveal(name.to_owned()), true))
            .push(link(t!("view.sign_out"), Message::AskOut(Leaver::Account(name.to_owned()))));
        container(whole.spacing(10).align_y(Alignment::Center))
            .padding([4, 14])
            .style(look::card)
            .into()
    });
    let users = users.into_iter().map(|user| network_account(app, user, several));
    let rows =
        Column::with_children(users.chain(rows)).spacing(6).padding(iced::Padding::ZERO.right(14));
    let list = scrollable(rows).style(look::scroll).height(Length::Fill);
    let together = app.together().len();
    let together = (together_too && together > 1 && !app.is_banned()).then(|| {
        let press = ready.then_some(Message::PlayTogether);
        plain(t!("view.play_together", together), press)
    });
    let another = app.may_make().map(|user| {
        let press = Message::Network(network::Message::Another);
        let label = match app.chosen_network() == Some(user) {
            true => t!("network.create_or_link"),
            false => t!("network.new_character"),
        };
        plain(label, free.then_some(press))
    });
    let foot = row![].push(another).push(add(app)).push(arrange(app)).push(together);
    column![list]
        .push(trouble(app, Place::SignIn))
        .push(foot.spacing(18).align_y(Alignment::Center).wrap())
        .spacing(6)
        .into()
}

/// What signs in to another account, as a link.
pub fn add(app: &Launcher) -> Option<Part<'_>> {
    match (app.takes_network(), app.knows_network()) {
        (false, _) => Some(link(t!("view.add_an_account"), Message::AddAccount)),
        (true, true) => {
            let open = network::Message::Open(network::Step::SignIn);
            Some(link(t!("network.another_account"), Message::Network(open)))
        }
        (true, false) => None,
    }
}

pub fn arrange(app: &Launcher) -> Option<Part<'_>> {
    let arrange = app.games.len() > 1 && crate::pc::arranges();
    arrange.then(|| link(t!("view.arrange_the_windows"), Message::Arrange))
}

fn sign_in(app: &Launcher) -> Part<'_> {
    if !app.asks_name() {
        return accounts(app);
    }
    if app.offers_network() {
        return column![network::offer(app)].push(trouble(app, Place::SignIn)).spacing(10).into();
    }
    // Until the server answers, nobody knows which sign-in it takes.
    if app.info.is_none() {
        return column![].push(trouble(app, Place::SignIn)).into();
    }
    let ready = !app.signing_in;
    let field = |id: &'static str, value: &str, typed: fn(String) -> Message| {
        text_input("", value)
            .id(id)
            .on_input_maybe(ready.then_some(typed))
            .on_submit(Message::SignIn)
            .secure(id == "password" || (id == "name" && app.name_hidden))
            .padding([8, 12])
            .size(15)
            .style(look::field)
            .font(look::font())
            .width(Length::Fixed(320.0))
    };
    let label = if app.signing_in { t!("view.signing_in") } else { t!("view.sign_in") };
    let press = (ready && app.typed_both()).then_some(Message::SignIn);
    let keep = checkbox(app.settings.keep)
        .label(t!("view.keep_me_signed_in"))
        .on_toggle(Message::Keep)
        .size(18)
        .text_size(14)
        .style(look::check)
        .font(look::font());
    let mut buttons = row![plain(label, press)].spacing(18).align_y(Alignment::Center);
    if !app.accounts().is_empty() || app.asks_code.is_some() {
        buttons = buttons.push(link(t!("view.back"), Message::ShowAccounts));
    }
    if app.asks_code == Some(true) {
        buttons = buttons.push(link(t!("view.send_another_code"), Message::MailAgain));
    }
    let sign_up = app.info.as_ref().and_then(|info| info.sign_up.clone());
    if let Some(page) = sign_up.filter(|_| app.asks_code.is_none()) {
        let here = app.info.as_ref().is_some_and(|info| info.join.is_some());
        let press = match here {
            true => Message::Network(network::Message::Open(network::Step::Server)),
            false => Message::SignUp(page),
        };
        buttons = buttons.push(link(t!("view.create_an_account"), press));
    }
    if app.asks_code.is_some() {
        let code = field("code", &app.code, Message::CodeTyped);
        return column![
            strong(t!("view.one_more_step"), 16.0),
            words(app.code_ask.as_str(), 14.0, look::INK_2),
            column![words(t!("view.code_or_a_recovery_code"), 13.0, look::INK_2), code].spacing(3),
        ]
        .push(trouble(app, Place::SignIn))
        .push(buttons)
        .spacing(10)
        .into();
    }
    let name = field("name", &app.name, Message::NameTyped);
    let shown = (!app.name.is_empty()).then(|| eye(app.name_hidden, Message::RevealTyped, false));
    let name = row![name].push(shown).spacing(6).align_y(Alignment::Center);
    let password = field("password", &app.password, Message::PasswordTyped);
    let form: Column<Message> = column![
        column![words(t!("view.login_name_not_your_in_game"), 13.0, look::INK_2), name].spacing(3),
        column![words(t!("view.password"), 13.0, look::INK_2), password].spacing(3),
    ];
    match trouble(app, Place::SignIn) {
        Some(why) => form.push(why).push(buttons),
        None => form.push(reach(keep, true)).push(buttons),
    }
    .spacing(10)
    .into()
}

/// The main button's words, whether it can be pressed, and the line under it.
fn state(app: &Launcher) -> (&'static str, bool, String) {
    if app.asking {
        return (t!("view.play"), false, t!("view.asking_the_server").into());
    }
    if app.updating {
        return (t!("view.play"), false, t!("view.getting_the_launcher_up_to_date").into());
    }
    if app.info.is_none() {
        return (t!("view.try_again"), true, String::new());
    }
    if app.refreshing && matches!(app.files, Files::Ready | Files::Lacking(..)) {
        let (label, enabled, _) = files_state(app);
        return (label, enabled, t!("view.asking_the_server").into());
    }
    files_state(app)
}

fn files_state(app: &Launcher) -> (&'static str, bool, String) {
    match &app.files {
        Files::Unknown => (t!("view.check_again"), true, String::new()),
        Files::Checking => (t!("view.stop"), true, t!("view.checking_the_games_files").into()),
        Files::Lacking(_, lacks) => {
            let size = look::size(lacks.bytes);
            if lacks.bytes == 0 && app.games.is_empty() {
                return (t!("view.update"), true, t!("view.the_new_version_is_here").into());
            }
            if lacks.all {
                return (t!("view.install"), true, t!("view.to_download", size));
            }
            if !app.games.is_empty() {
                let words = t!("view.a_new_version_of_the_game");
                return (t!("view.update"), true, words.into());
            }
            (
                t!("view.update"),
                true,
                many!(lacks.files, "view.files_to_download", count = lacks.files, size),
            )
        }
        Files::Moving => {
            let total = app.progress.total.load(Ordering::Relaxed);
            let done = look::size(app.progress.done.load(Ordering::Relaxed));
            let so_far = match total {
                0 => t!("view.moving_the_game").to_owned(),
                _ => t!("view.moving_so_far", done, total = look::size(total)),
            };
            (t!("view.stop"), true, so_far)
        }
        Files::Fetching => {
            let done = look::size(app.progress.done.load(Ordering::Relaxed));
            let total = look::size(app.progress.total.load(Ordering::Relaxed));
            let so_far = match app.speed() {
                None => t!("view.so_far", done, total),
                Some((speed, left)) => t!(
                    "view.so_far_and_left",
                    done,
                    total,
                    speed = look::size(speed),
                    left = time(left)
                ),
            };
            (t!("view.stop"), true, so_far)
        }
        Files::Ready if app.checking_mods => {
            (t!("view.play"), false, t!("view.checking_your_mods").into())
        }
        Files::Ready if app.signing_in => {
            (t!("view.play"), false, t!("view.signing_in_now").into())
        }
        Files::Ready if app.is_banned() => (t!("view.banned"), false, t!("network.banned").into()),
        Files::Ready if app.offers_network() => {
            (t!("view.play"), app.knows_network(), t!("view.sign_in_to_play").into())
        }
        Files::Ready if app.chosen_network().is_some() => {
            let name = app.chosen_network().map(network::hidden).unwrap_or_default();
            (t!("view.play"), true, t!("view.ready_as", name))
        }
        Files::Ready if app.asks_name() => {
            (t!("view.play"), app.typed_both(), t!("view.sign_in_to_play").into())
        }
        Files::Ready => match app.chosen() {
            Some(name) if app.plays(name) => {
                (t!("view.playing"), false, t!("view.in_the_game", name = app.label(name)))
            }
            Some(name) => (t!("view.play"), true, t!("view.ready_as", name = app.label(name))),
            None => (t!("view.play"), false, String::new()),
        },
    }
}

/// `seconds` as a player reads them.
fn time(seconds: u64) -> String {
    match seconds {
        0..60 => t!("view.seconds", seconds),
        60..3600 => t!("view.minutes", minutes = seconds.div_ceil(60)),
        _ => t!("view.hours", hours = seconds / 3600, minutes = seconds % 3600 / 60),
    }
}

/// The same where several accounts can be picked: the button plays all of them.
pub fn pressed(app: &Launcher) -> (String, bool, String) {
    let (label, enabled, under) = state(app);
    let ready = matches!(app.files, Files::Ready) && app.info.is_some() && !app.asking;
    let ready = ready && !app.updating && !app.checking_mods && !app.signing_in;
    if !ready || !app.plays_several() {
        // Who plays stands beside it.
        let waits = ready && !app.refreshing && app.chosen_network().is_none() && enabled;
        let under = if waits { t!("layouts.ready").to_owned() } else { under };
        return (label.to_owned(), enabled, under);
    }
    let count = app.together().len();
    let playing = app.accounts().iter().any(|name| app.is_together(name) && app.plays(name));
    match (count, playing) {
        (0, true) => (t!("view.playing").into(), false, String::new()),
        (0, false) => (t!("view.play").into(), false, t!("layouts.pick_some").into()),
        _ => (t!("layouts.play_number", count), true, t!("layouts.in_turn").into()),
    }
}

/// What to try after a crash.
fn help<'a>(app: &Launcher) -> Option<Part<'a>> {
    let name = app.crashed.clone()?;
    let free = app.games.is_empty() && matches!(app.files, Files::Ready);
    let check = free.then(|| link(t!("view.check_the_files"), Message::CheckAll));
    let bare =
        (!app.plays(&name)).then(|| link(t!("view.start_without_mods"), Message::PlayBare(name)));
    Some(row![].push(check).push(bare).spacing(18).into())
}

pub const REFRESH: &str = "\u{e72c}";

pub fn refresh(app: &Launcher) -> Part<'_> {
    let icon = look::label(REFRESH).size(16).font(look::ICONS);
    let press = app.may_refresh().then_some(Message::Refresh);
    let button = button(icon).padding([8, 6]).style(look::link).on_press_maybe(press);
    hint(reach(button, true), t!("view.refresh"))
}

/// How many have the launcher open with this server, when it tells.
fn launchers(app: &Launcher) -> Option<Part<'_>> {
    let count = app.info.as_ref()?.launchers.filter(|count| *count > 0)?;
    let dot = container(space()).width(10).height(10).style(look::dot);
    let said = strong(t!("layouts.launchers_open", count), 13.0).wrapping(Wrapping::None);
    let said = row![dot, said].spacing(8).align_y(Alignment::Center);
    Some(container(said).padding([5, 11]).style(look::open).into())
}

/// The window's main button.
pub fn main_button<'a>(label: String, enabled: bool) -> Part<'a> {
    let playing = !enabled && label == t!("view.playing");
    let style = if playing { look::playing } else { look::main_button };
    let main = button(center(strong(label, 21.0)))
        .width(Length::Fill)
        .height(Length::Fixed(if enabled { 58.0 } else { 62.0 }))
        .padding(0)
        .style(style)
        .on_press_maybe(enabled.then_some(Message::Main));
    let raised = container(space()).width(Length::Fill).height(4.0);
    let raised = enabled.then(|| raised.style(look::filled(look::RAISED)));
    column![reach(main, enabled)].push(raised).into()
}

fn bar(app: &Launcher) -> Option<Part<'_>> {
    app.busy().then(|| {
        let done = app.progress.done.load(Ordering::Relaxed) as f32;
        let total = app.progress.total.load(Ordering::Relaxed).max(1) as f32;
        progress_bar(0.0..=total, done).girth(8).style(look::bar).into()
    })
}

/// What goes on beside the line under the main button, the ban too where it has no place of its own.
pub fn going(app: &Launcher, bare: bool) -> Vec<Part<'_>> {
    let mut all: Vec<Part> = Vec::new();
    all.extend(bar(app));
    if matches!(app.files, Files::Fetching) && !bare {
        let file = files::lock(&app.progress.file).clone();
        let name = file.rsplit('/').next().unwrap_or_default();
        all.push(words(look::short(name, 44), 13.0, look::INK_2).into());
    }
    let next = match app.ahead.state {
        ahead::State::Getting => {
            let total = app.ahead.progress.total.load(Ordering::Relaxed);
            let done = look::size(app.ahead.progress.done.load(Ordering::Relaxed));
            Some(match total {
                0 => t!("view.looking_at_the_next_version").to_owned(),
                _ => t!("view.the_next_version_so_far", done, total = look::size(total)),
            })
        }
        ahead::State::Done => Some(t!("view.the_next_version_is_here").to_owned()),
        ahead::State::Idle | ahead::State::Failed => None,
    };
    all.extend(next.map(|next| words(next, 13.0, look::INK_2).into()));
    if app.mended > 0 {
        let count = app.mended;
        let said = many!(count, "view.damaged_files_were_replaced", count);
        all.push(words(said, 14.0, look::INK).into());
    }
    all.extend(trouble(app, Place::Files));
    all.extend(help(app));
    all.extend(trouble(app, Place::Server));
    all
}

/// What the server, the game and its client are, as far as they are known.
fn told_versions(app: &Launcher) -> Vec<String> {
    let Some(info) = &app.info else { return Vec::new() };
    let server = info.version.as_ref().map(|version| t!("view.server_version", version));
    let client = app.client_version.as_ref();
    let client = client.map(|version| t!("view.client_version", version));
    let build = t!("view.game_build", build = info.build);
    server.into_iter().chain(client).chain([build]).collect()
}

/// The versions under each other.
pub fn versions(app: &Launcher) -> Part<'_> {
    let all = told_versions(app).into_iter().map(|text| words(text, 12.0, look::INK_2).into());
    column![].push(launchers(app)).push(iced::widget::column(all)).spacing(12).into()
}

/// The versions in one line.
pub fn versions_line(app: &Launcher) -> Part<'_> {
    let all = words(told_versions(app).join("  \u{b7}  "), 12.0, look::INK_2);
    row![].push(launchers(app)).push(all).spacing(18).align_y(Alignment::Center).into()
}

/// The launcher's own version, for the top right corner.
pub fn own_version<'a>() -> Part<'a> {
    words(t!("view.version", version = VERSION), 13.0, look::INK_2).into()
}

fn game(app: &Launcher) -> Part<'_> {
    let (label, enabled, under) = state(app);

    let under = container(words(under, 15.0, look::INK_2)).padding([5, 0]).width(Length::Fill);
    let under = row![under].push(app.server.is_some().then(|| refresh(app))).spacing(10);
    let why = app
        .is_banned()
        .then(|| link(t!("network.see_why"), Message::Network(network::Message::WhyBanned)));
    let told = (app.signing_up && app.asks_name())
        .then(|| words(t!("view.make_the_account_on_the_website"), 14.0, look::MARK));
    column![main_button(label.to_owned(), enabled), under]
        .push(why)
        .push(told)
        .extend(going(app, false))
        .push(space::vertical())
        .push(versions(app))
        .spacing(10)
        .height(Length::Fill)
        .into()
}

/// Whether the game goes along to the folder just chosen.
fn move_question(asked: &Move) -> Part<'_> {
    let to = words(t!("view.chosen", folder = asked.to.display()), 15.0, look::INK);
    let (said, buttons) = match &asked.why {
        None => (
            t!("view.move_the_installed_game_there_or"),
            row![
                plain(t!("view.move_the_game"), Some(Message::MoveTo(true))),
                plain(t!("view.install_again"), Some(Message::MoveTo(false))),
            ],
        ),
        Some(why) => (
            why.as_str(),
            row![plain(t!("view.use_it_without_moving"), Some(Message::MoveTo(false)))],
        ),
    };
    let buttons = buttons.push(link(t!("view.cancel"), Message::MoveEnd)).spacing(12);
    column![to, words(said, 14.0, look::INK_2), buttons.align_y(Alignment::Center)]
        .spacing(8)
        .into()
}

/// One of a few, picked with tabs.
fn choice<'a, T: Copy + PartialEq>(
    said: &'a str,
    now: T,
    all: &[(&'a str, T)],
    pick: fn(T) -> Message,
) -> Part<'a> {
    let all = all.iter().map(|&(label, one)| tab(label, now == one, pick(one)));
    block(said, row(all).spacing(6).wrap())
}

/// A part of the settings in a frame of its own, under its name.
pub fn block<'a>(name: &'a str, part: impl Into<Part<'a>>) -> Part<'a> {
    let whole = column![strong(name, 15.0), part.into()].spacing(10);
    container(whole).padding([14, 16]).width(Length::Fill).style(look::block).into()
}

pub fn rule<'a>() -> Part<'a> {
    container(space()).width(Length::Fill).height(1).style(look::filled(look::LINE)).into()
}

fn tick<'a>(label: String, on: bool, press: Option<fn(bool) -> Message>) -> Part<'a> {
    let tick = checkbox(on)
        .label(label)
        .on_toggle_maybe(press)
        .size(18)
        .text_size(15)
        .style(look::check)
        .font(look::font());
    reach(tick, true)
}

#[cfg(windows)]
fn as_system() -> &'static str {
    t!("view.as_windows")
}

#[cfg(not(windows))]
fn as_system() -> &'static str {
    t!("view.as_the_system")
}

/// The languages by their own names, so that anyone finds theirs.
fn languages(app: &Launcher) -> Part<'_> {
    let now = app.settings.language;
    let windows = tab(as_system(), now.is_none(), Message::Language(None));
    let all = texts::ALL.into_iter().map(|one| {
        let name = look::label(one.name()).size(15).font(iced::Font::with_name(one.font()));
        let button = button(name).padding([7, 16]).style(look::tab(now == Some(one)));
        reach(button.on_press(Message::Language(Some(one))), true)
    });
    let all = row![windows].extend(all).spacing(6).wrap();
    block(t!("view.language"), all)
}

/// How the window looks: the ways that the launcher has, then the player's own.
fn looks(app: &Launcher) -> Part<'_> {
    let layouts = [
        (t!("layouts.cards"), Layout::Cards),
        (t!("layouts.side"), Layout::Side),
        (t!("layouts.bar"), Layout::Bar),
        (t!("layouts.classic"), Layout::Classic),
    ];
    let shades = [
        (as_system(), Shade::Windows),
        (t!("view.dark"), Shade::Dark),
        (t!("view.light"), Shade::Light),
    ];
    let sizes = [
        (t!("view.normal"), TextSize::Normal),
        (t!("view.large"), TextSize::Large),
        (t!("view.larger"), TextSize::Larger),
    ];
    let mut themes = vec![
        (t!("view.automatic"), Pick::Automatic),
        (t!("view.yellow"), Pick::Yellow),
        (t!("view.none"), Pick::Never),
    ];
    themes.extend(seasons::ALL.iter().map(|season| (season.label(), Pick::One(season))));
    let layout = row(layouts
        .iter()
        .map(|&(label, one)| tab(label, app.settings.layout == one, Message::Layout(one))));
    let stats = (app.settings.layout == Layout::Side).then(|| {
        tick(t!("layouts.show_stats").to_owned(), app.settings.stats, Some(Message::Stats))
    });
    column![
        block(t!("layouts.layout"), column![layout.spacing(6).wrap()].push(stats).spacing(12)),
        choice(t!("view.colours"), app.settings.shade, &shades, Message::Shade),
        choice(t!("view.text_size"), app.settings.text, &sizes, Message::Text),
        choice(t!("view.theme"), app.settings.theme, &themes, Message::Theme),
    ]
    .spacing(14)
    .into()
}

fn settings(app: &Launcher) -> Part<'_> {
    let free = !app.busy() && app.games.is_empty();
    let choose = plain(t!("view.choose_another_folder"), free.then_some(Message::ChooseFolder));
    let check = free && app.info.is_some();
    let check = plain(t!("view.check_every_file"), check.then_some(Message::CheckAll));
    let caption = |text| words(text, 13.0, look::INK_2);
    let folder: Part = match &app.moving {
        Some(asked) => move_question(asked),
        None => row![choose, check].spacing(10).into(),
    };
    let place = words(app.folder().display().to_string(), 15.0, look::INK);
    let folder = column![place, folder].push(trouble(app, Place::Files)).spacing(10);
    let mut parts = column![block(t!("view.game_folder"), folder), languages(app)];

    let files = app.info.as_ref().is_some_and(|info| info.files.is_some());
    let discord = app.info.as_ref().filter(|info| info.discord_app.is_some()).map(|info| {
        let label = t!("view.show_playing_on_on_discord", name = look::short(&info.name, 40));
        tick(label, app.settings.discord, Some(Message::Discord))
    });
    let ahead = files.then(|| {
        let label = t!("view.download_the_next_version_ahead").to_owned();
        tick(label, app.settings.ahead, Some(Message::Ahead))
    });
    let upscalers = app.upscalers.filter(|_| files).map(|size| {
        let label = t!("view.get_the_upscaling_files_with_size", size = look::size(size));
        let press = app.may_upscale().then_some(Message::Upscalers as fn(bool) -> Message);
        tick(label, !app.settings.no_upscalers, press)
    });
    let pings = app.servers.is_there().then(|| {
        let label = t!("servers.show_the_ping").to_owned();
        tick(label, !app.settings.no_ping, Some(Message::Pings))
    });
    let options: Vec<Part> = [discord, ahead, upscalers, pings].into_iter().flatten().collect();
    if !options.is_empty() {
        let options = Column::with_children(options).spacing(12);
        parts = parts.push(block(t!("view.options"), options));
    }
    if let Some(server) = &app.server {
        let switch = app.may_switch();
        let added = !app.settings.added.is_empty();
        let add = plain(t!("view.add_a_server"), switch.then_some(Message::AddServer(true)));
        let leave = app.may_leave().then(|| {
            let label =
                if added { t!("view.remove_this_server") } else { t!("view.use_another_server") };
            let press = (free && switch).then_some(Message::LeaveServer);
            plain_as("leave".into(), label, press)
        });
        let told = t!("view.removing_a_server_signs_out_its");
        let part = column![words(server.as_str(), 15.0, look::INK)]
            .push(row![add].push(leave).spacing(10))
            .push((added && app.may_leave()).then(|| caption(told)))
            .spacing(10);
        parts = parts.push(block(t!("view.server"), part));
    }
    let made = container(about_source()).padding([14, 16]).width(Length::Fill).style(look::block);
    parts = parts.push(made);
    let said = if app.copied {
        t!("view.the_details_are_copied_paste_them")
    } else {
        t!("view.version_folder_and_last_errors_without")
    };
    let takes = app.info.as_ref().is_some_and(|info| info.bug_reports);
    let report = Some(Message::Bug(bug::Message::Open));
    let looks_shown = app.appearance.shown;
    let about = || {
        row![plain(t!("view.copy_details"), Some(Message::CopyDetails))]
            .push(takes.then(|| plain(t!("view.report_a_problem"), report)))
            .spacing(10)
    };
    let foot = row![]
        .push((!looks_shown).then(about))
        .push(space::horizontal())
        .push(plain(t!("view.close"), Some(Message::CloseSettings)));
    let foot = column![].push((!looks_shown).then(|| caption(said))).push(foot).spacing(8);
    let show = |shown| Message::Appearance(appearance::Message::Show(shown));
    let tabs = row![
        tab(t!("appearance.general"), !looks_shown, show(false)),
        tab(t!("appearance.appearance"), looks_shown, show(true)),
    ];
    let page: Part = if looks_shown {
        appearance::view(app, || looks(app))
    } else {
        appearance::rolls(parts.spacing(12))
    };
    let card = column![
        row![
            strong(t!("view.settings"), 20.0),
            space::horizontal(),
            words(t!("view.version", version = VERSION), 13.0, look::INK_2),
        ]
        .align_y(Alignment::Center),
        tabs.spacing(6),
        rule(),
    ]
    .push(appearance::sections(app))
    .push(page)
    .push(rule())
    .push(appearance::way_back(app))
    .push(foot);
    let card = container(card.spacing(12))
        .id(keys::OVER)
        .padding(24)
        .width(Length::Fixed(772.0))
        .height(Length::Fill)
        .max_height(800)
        .style(look::dialog);
    appearance::over(app, card)
}
