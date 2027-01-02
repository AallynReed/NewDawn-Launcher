//! The Appearance part of the settings: the player's own colours, and pictures for the accounts.

use std::collections::BTreeMap;
use std::path::PathBuf;

use iced::widget::{
    Column, center, column, container, mouse_area, opaque, row, scrollable, slider, space,
    text_input, themer,
};
use iced::{Alignment, Color, Length, Task};

use crate::app::{self, Launcher};
use crate::faces::{self, face};
use crate::files;
use crate::keys::reach;
use crate::look::{self, Colours, Role, contrast, hex, mix, strong, words};
use crate::view::{Part, block, link, plain, plain_as, tab};
use crate::wheel::{Wheel, colour_of, parts_of};

/// How well words have to be seen before the window says that they are hard to read.
const READABLE: f32 = 3.0;

/// A colour that the player can change.
pub struct Spot {
    key: &'static str,
    name: fn() -> &'static str,
    get: Role,
    set: fn(&mut Colours, Color),
}

macro_rules! spots {
    ($($field:ident $name:expr),+ $(,)?) => {
        &[$(Spot {
            key: stringify!($field),
            name: || $name,
            get: |colours| colours.$field,
            set: |colours, to| colours.$field = to,
        }),+]
    };
}

/// The name of each part of the window, and its colours.
type Group = (fn() -> &'static str, &'static [Spot]);

const GROUPS: [Group; 4] = [
    (
        || t!("appearance.backgrounds"),
        spots![
            ground t!("appearance.window"),
            panel t!("appearance.panels"),
            field t!("appearance.fields"),
            lit t!("appearance.notices"),
        ],
    ),
    (
        || t!("appearance.words"),
        spots![
            ink t!("appearance.main_words"),
            ink_2 t!("appearance.small_words"),
            link t!("appearance.links"),
            bad t!("appearance.warnings"),
        ],
    ),
    (
        || t!("appearance.buttons"),
        spots![
            lamp t!("appearance.play_button"),
            lamp_ink t!("appearance.words_on_it"),
            board t!("appearance.other_buttons"),
        ],
    ),
    (
        || t!("appearance.lines"),
        spots![
            mark t!("appearance.around_what_is_picked"),
            edge t!("appearance.around_fields"),
            line t!("appearance.thin_lines"),
        ],
    ),
];

fn spots() -> impl Iterator<Item = &'static Spot> {
    GROUPS.iter().flat_map(|(_, spots)| spots.iter())
}

fn spot(key: &str) -> Option<&'static Spot> {
    spots().find(|spot| spot.key == key)
}

/// `#rrggbb`, with or without its mark.
fn read(text: &str) -> Option<Color> {
    let digits = text.trim().trim_start_matches('#');
    let whole = digits.len() == 6 && digits.bytes().all(|one| one.is_ascii_hexdigit());
    whole.then(|| u32::from_str_radix(digits, 16).ok()).flatten().map(hex)
}

fn written(colour: Color) -> String {
    let [r, g, b, _] = colour.into_rgba8();
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Puts the player's `own` colours in the place of those in `colours`.
pub fn apply(colours: &mut Colours, own: &BTreeMap<String, String>) {
    let same = colours.picked == colours.board;
    for spot in spots() {
        if let Some(colour) = own.get(spot.key).and_then(|text| read(text)) {
            (spot.set)(colours, colour);
        }
    }
    // What is picked looks like the other buttons, unless the theme has a colour of its own for it.
    if same || own.contains_key("board") {
        (colours.picked, colours.picked_ink) = (colours.board, colours.ink);
    }
    // What the mouse is over follows its button.
    if own.contains_key("board") {
        colours.board_hover = mix(colours.board, colours.ink, 0.15);
    }
    if own.contains_key("lamp") {
        colours.lamp_hover = mix(colours.lamp, Color::WHITE, 0.3);
    }
}

fn is_hard_to_read(colours: &Colours) -> bool {
    let words = [colours.ink, colours.ink_2, colours.link, colours.bad];
    let on = [colours.ground, colours.panel];
    let hard = |ink: Color, on: Color| contrast(ink, on) < READABLE;
    words.iter().any(|ink| on.iter().any(|on| hard(*ink, *on)))
        || hard(colours.lamp_ink, colours.lamp)
        || hard(colours.ink, colours.board)
}

/// What the page shows of it at a time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Theme,
    Colours,
    Pictures,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Shows this part of the settings, or the other one.
    Show(bool),
    Section(Section),
    /// Puts the picker on the colour with this key.
    Open(&'static str),
    /// Where on the wheel the mouse is: the hue and how much of it, from 0 to 1.
    Wheel(f32, f32),
    Bright(f32),
    Typed(String),
    /// The mouse let go, so the colour is written down.
    Done,
    Reset(&'static str),
    ResetAll,
    Choose(String),
    /// The server and the account that the picture is for.
    Chosen(String, String, Option<PathBuf>),
    Kept(String, Result<faces::Picture, String>),
    Remove(String),
}

/// What the settings show of it.
#[derive(Default)]
pub struct Page {
    pub shown: bool,
    pub section: Section,
    open: Option<&'static str>,
    /// The hue, how much of it and how bright. A dark or grey colour alone does not tell them.
    parts: (f32, f32, f32),
    typed: String,
    trouble: Option<String>,
}

fn send(message: Message) -> app::Message {
    app::Message::Appearance(message)
}

impl Launcher {
    pub fn appearance(&mut self, message: Message) -> Task<app::Message> {
        match message {
            Message::Show(shown) => {
                self.appearance = Page { shown, ..Page::default() };
            }
            Message::Section(section) => {
                let open = (section == Section::Colours).then_some("ground");
                self.appearance = Page { shown: true, section, open, ..Page::default() };
                self.follow_colour();
            }
            Message::Open(key) => {
                self.appearance.open = Some(key);
                self.follow_colour();
            }
            Message::Wheel(hue, much) => {
                let bright = self.appearance.parts.2;
                // On black every place of the wheel looks the same.
                self.pick((hue, much, if bright < 0.05 { 1.0 } else { bright }));
            }
            Message::Bright(bright) => {
                let (hue, much, _) = self.appearance.parts;
                self.pick((hue, much, bright));
            }
            Message::Typed(typed) => {
                if let (Some(colour), Some(key)) = (read(&typed), self.appearance.open) {
                    self.appearance.parts = parts_of(colour);
                    self.set_colour(key, colour);
                    self.save();
                }
                self.appearance.typed = typed.chars().take(9).collect();
            }
            Message::Done => self.save(),
            Message::Reset(key) => {
                self.settings.own_colours.of(self.light).remove(key);
                self.paint();
                self.follow_colour();
                self.save();
            }
            Message::ResetAll => {
                self.settings.own_colours.of(self.light).clear();
                self.paint();
                self.follow_colour();
                self.save();
            }
            Message::Choose(name) => {
                self.appearance.trouble = None;
                let Some(server) = self.server.clone() else { return Task::none() };
                return app::work(move || {
                    let all: Vec<String> = (faces::KINDS.iter())
                        .flat_map(|kind| [(*kind).to_owned(), kind.to_uppercase()])
                        .collect();
                    let picker = rfd::FileDialog::new().add_filter(t!("appearance.pictures"), &all);
                    send(Message::Chosen(server, name, picker.pick_file()))
                });
            }
            Message::Chosen(_, _, None) => {}
            Message::Chosen(server, name, Some(file)) => {
                let own = self.own.clone();
                return app::work(move || {
                    let key = faces::key(&server, &name);
                    let kept = faces::keep(&own, &key, &file);
                    send(Message::Kept(key, kept))
                });
            }
            Message::Kept(key, Ok(picture)) => {
                self.pictures.insert(key, picture);
            }
            Message::Kept(_, Err(why)) => self.appearance.trouble = Some(why),
            Message::Remove(name) => {
                let key = faces::key(self.server.as_deref().unwrap_or_default(), &name);
                self.appearance.trouble = faces::forget(&self.own, &key).err();
                if self.appearance.trouble.is_none() {
                    self.pictures.remove(&key);
                }
            }
        }
        Task::none()
    }

    fn set_colour(&mut self, key: &'static str, colour: Color) {
        self.settings.own_colours.of(self.light).insert(key.to_owned(), written(colour));
        self.paint();
    }

    fn pick(&mut self, parts: (f32, f32, f32)) {
        let Some(key) = self.appearance.open else { return };
        let colour = colour_of(parts);
        self.appearance.parts = parts;
        self.appearance.typed = written(colour);
        self.set_colour(key, colour);
    }

    /// Puts the picker on the colour that is in use.
    pub fn follow_colour(&mut self) {
        if let Some(spot) = self.appearance.open.and_then(spot) {
            let colour = (spot.get)(&self.colours);
            self.appearance.parts = parts_of(colour);
            self.appearance.typed = written(colour);
        }
    }
}

fn swatch<'a>(colour: Color, size: f32) -> Part<'a> {
    let inside = container(space()).width(size).height(size);
    container(inside.style(move |_| look::painted(colour))).padding(1).style(look::frame).into()
}

/// The wheel with the colour of `spot`, how bright it is, and its number.
fn picker<'a>(app: &'a Launcher, spot: &'static Spot) -> Part<'a> {
    let page = &app.appearance;
    let (hue, much, bright) = page.parts;
    let wheel = Wheel::new((hue, much), |hue, much| send(Message::Wheel(hue, much)))
        .on_done(send(Message::Done));
    let bright = slider(0.0..=1.0, bright, |to| send(Message::Bright(to)))
        .step(0.01_f32)
        .on_release(send(Message::Done))
        .style(look::slide);
    let typed = text_input("#rrggbb", &page.typed)
        .id("colour")
        .on_input(|typed| send(Message::Typed(typed)))
        .padding([8, 12])
        .size(15)
        .style(look::field)
        .font(look::font())
        .width(120);
    let own = app.settings.own_colours.get(app.light).contains_key(spot.key);
    let reset = own.then(|| link(t!("appearance.as_it_was"), send(Message::Reset(spot.key))));
    let wrong = (!page.typed.is_empty() && read(&page.typed).is_none())
        .then(|| words(t!("appearance.six_digits"), 13.0, look::BAD));
    let side = column![
        column![words(t!("appearance.brightness"), 13.0, look::INK_2), bright].spacing(6),
        typed,
    ];
    let side = side.push(wrong).push(reset).spacing(16).width(Length::Fill);
    let head = row![swatch((spot.get)(&app.colours), 26.0), strong((spot.name)(), 16.0)];
    let head = head.spacing(12).align_y(Alignment::Center);
    let whole = column![head, row![wheel, side].spacing(26).align_y(Alignment::Center)];
    container(whole.spacing(16)).padding(18).width(Length::Fill).style(look::block).into()
}

/// A bit of the window in the colours as they are now, as the settings lie over most of it.
fn sample(app: &Launcher) -> Part<'_> {
    let tile = look::label(t!("appearance.other_buttons")).size(14);
    let tile = iced::widget::button(tile).padding([6, 12]).style(look::plain_button);
    let tile = tile.on_press(send(Message::Open("board")));
    let play = iced::widget::button(look::strong(t!("view.play"), 18.0)).padding([8, 30]);
    let play = play.style(look::main_button).on_press(send(Message::Open("lamp")));
    let said = row![
        words(t!("appearance.main_words"), 14.0, look::INK),
        words(t!("appearance.small_words"), 13.0, look::INK_2),
        words(t!("appearance.links"), 14.0, look::LINK),
        words(t!("appearance.warnings"), 14.0, look::BAD),
    ];
    let said = said.spacing(14).align_y(Alignment::Center).wrap();
    let buttons = row![reach(tile, true), space::horizontal(), reach(play, true)];
    let whole = column![said, buttons.align_y(Alignment::Center)].spacing(8);
    let whole = container(whole).padding([10, 14]).width(Length::Fill);
    let ground = look::painted(app.colours.ground);
    whole.style(move |_| ground).into()
}

/// The parts of the settings one under the other, with room for the ring around what the keyboard
/// is on.
pub fn rolls<'a>(parts: impl Into<Part<'a>>) -> Part<'a> {
    let parts = container(parts).padding(iced::Padding::from(3).right(16));
    scrollable(parts).style(look::scroll).width(Length::Fill).height(Length::Fill).into()
}

/// The colours at the left, and what changes the one picked at the right.
fn colours(app: &Launcher) -> Part<'_> {
    let open = app.appearance.open;
    let groups = GROUPS.iter().map(|(name, spots)| {
        let each = spots.iter().map(|spot| {
            let name = look::label((spot.name)()).size(15);
            let whole = row![swatch((spot.get)(&app.colours), 20.0), name];
            let whole = whole.spacing(12).align_y(Alignment::Center);
            let button = iced::widget::button(whole).padding([7, 10]).width(Length::Fill);
            let button = button.style(look::tile(open == Some(spot.key)));
            reach(button.on_press(send(Message::Open(spot.key))), true)
        });
        block(name(), Column::with_children(each).spacing(6))
    });
    let groups = Column::with_children(groups).spacing(12);
    let picked = open.and_then(spot).map(|spot| picker(app, spot));
    let picked = column![].push(picked).push(block(t!("appearance.preview"), sample(app)));
    row![container(rolls(groups)).width(290), rolls(picked.spacing(12))].spacing(8).into()
}

/// The way back from colours that nothing can be read in, itself in the launcher's own.
pub fn way_back(app: &Launcher) -> Option<Part<'_>> {
    let hard = is_hard_to_read(&app.colours);
    let own = !app.settings.own_colours.get(app.light).is_empty();
    let picks = app.appearance.shown && app.appearance.section == Section::Colours;
    if !own || !(hard || picks) {
        return None;
    }
    let reset = plain(t!("appearance.all_as_they_were"), Some(send(Message::ResetAll)));
    if !hard {
        return Some(container(reset).align_right(Length::Fill).into());
    }
    let hard = words(t!("appearance.hard_to_read"), 14.0, look::BAD).width(Length::Fill);
    let whole = row![hard, reset].spacing(14).align_y(Alignment::Center);
    let whole = container(whole).padding([8, 12]).style(look::dialog);
    let standard = if app.light { look::LIGHT } else { look::DARK };
    Some(themer(Some(look::theme(&standard)), whole).into())
}

fn pictures(app: &Launcher) -> Part<'_> {
    let caption = |text| words(text, 13.0, look::INK_2);
    let names = app.accounts();
    let none = names.is_empty().then(|| caption(t!("appearance.nobody_is_signed_in")));
    let rows = names.into_iter().map(|name| {
        let label = container(words(app.label(name), 15.0, look::INK)).width(Length::Fill);
        let choose = send(Message::Choose(name.to_owned()));
        let id = format!("picture-{}", files::hex(name.as_bytes()));
        let choose = plain_as(id, t!("appearance.choose_a_picture"), Some(choose));
        let remove = app
            .own_picture(name)
            .map(|_| link(t!("appearance.remove"), send(Message::Remove(name.to_owned()))));
        let whole = row![face(app, name, 40.0), label.clip(true)].push(remove).push(choose);
        whole.spacing(14).align_y(Alignment::Center).into()
    });
    let trouble = app.appearance.trouble.as_deref().map(|why| words(why, 14.0, look::BAD));
    let all = column![]
        .push(none)
        .extend(rows)
        .push(trouble)
        .push(caption(t!("appearance.only_you_see_them")))
        .spacing(12);
    rolls(block(t!("appearance.pictures_for_your_characters"), all))
}

/// The section that is shown; `theme` is the one with what the launcher itself offers.
pub fn view<'a>(app: &'a Launcher, theme: impl FnOnce() -> Part<'a>) -> Part<'a> {
    match app.appearance.section {
        Section::Theme => rolls(theme()),
        Section::Colours => colours(app),
        Section::Pictures => pictures(app),
    }
}

/// The names of the sections, to pick one.
pub fn sections(app: &Launcher) -> Option<Part<'_>> {
    let all = [
        (t!("appearance.layout_and_theme"), Section::Theme),
        (t!("appearance.your_colours"), Section::Colours),
        (t!("appearance.pictures"), Section::Pictures),
    ];
    let now = app.appearance.section;
    let all = all.map(|(label, one)| tab(label, now == one, send(Message::Section(one))));
    app.appearance.shown.then(|| iced::widget::row(all).spacing(6).wrap().into())
}

/// `card` over the window, which is less dim while a colour is picked, so that it can be seen.
pub fn over<'a>(app: &Launcher, card: impl Into<Part<'a>>) -> Part<'a> {
    let dim = if app.appearance.open.is_some() { 0.25 } else { 0.65 };
    let dim = move |_: &iced::Theme| look::painted(Color { a: dim, ..Color::BLACK });
    let behind = center(opaque(card)).padding(24).style(dim);
    opaque(mouse_area(behind).on_press(app::Message::CloseSettings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Message as Do;
    use crate::app::tests::{press, ready};
    use crate::keys::tests::{Window, each_look};
    use crate::settings::{Settings, Shade};

    fn looks(launcher: &mut Launcher, name: &str) {
        each_look(|shade, size, look| {
            let _ = launcher.update(Do::Shade(shade));
            let theme = launcher.theme.clone();
            Window::new(crate::view::view(launcher), size).save(&theme, &format!("{name}-{look}"));
        });
    }

    #[test]
    fn own_colours_are_used_kept_and_taken_back() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = ready(own.path());
        let _ = launcher.update(Do::Shade(Shade::Dark));
        launcher.settings_open = true;
        press(&mut launcher, "Appearance", "appearance-0.png");
        assert!(launcher.appearance.shown);
        press(&mut launcher, "Your own colours", "appearance-theme.png");
        press(&mut launcher, "Window", "appearance-1.png");
        assert_eq!(launcher.appearance.open, Some("ground"));
        looks(&mut launcher, "appearance-first");
        let _ = launcher.update(send(Message::Open("lamp")));
        looks(&mut launcher, "appearance");
        let _ = launcher.update(Do::Shade(Shade::Dark));

        let _ = launcher.update(send(Message::Typed("#12".into())));
        assert_eq!(launcher.colours.lamp, look::DARK.lamp, "it is not whole yet");
        let _ = launcher.update(send(Message::Typed("33AA77".into())));
        assert_eq!(launcher.colours.lamp, hex(0x33aa77));
        let kept = Settings::load(own.path());
        assert_eq!(kept.own_colours.get(false)["lamp"], "#33aa77");
        assert!(kept.own_colours.get(true).is_empty(), "the light look has its own");

        let _ = launcher.update(send(Message::Wheel(0.0, 1.0)));
        let _ = launcher.update(send(Message::Bright(1.0)));
        assert_eq!(launcher.colours.lamp, hex(0xff0000));
        let _ = launcher.update(send(Message::Reset("lamp")));
        assert_eq!(launcher.colours, look::DARK);

        let _ = launcher.update(send(Message::Open("ink")));
        let _ = launcher.update(send(Message::Typed("#1b1b4b".into())));
        assert!(is_hard_to_read(&launcher.colours));
        press(&mut launcher, "", "appearance-unreadable.png");
        let _ = launcher.update(send(Message::ResetAll));
        assert_eq!(launcher.colours, look::DARK);
        assert!(!is_hard_to_read(&look::DARK) && !is_hard_to_read(&look::LIGHT));
    }

    #[test]
    fn what_is_picked_follows_the_players_colours() {
        let own = |key: &str| BTreeMap::from([(key.to_owned(), "#112233".to_owned())]);
        let mut colours = look::YELLOW;
        apply(&mut colours, &own("ground"));
        assert_eq!(colours.picked, look::YELLOW.picked);
        apply(&mut colours, &own("board"));
        assert_eq!((colours.picked, colours.picked_ink), (hex(0x112233), colours.ink));
        let mut colours = look::DARK;
        apply(&mut colours, &own("ink"));
        assert_eq!((colours.picked, colours.picked_ink), (colours.board, hex(0x112233)));
    }

    #[test]
    fn a_damaged_colour_is_left_out() {
        let mut colours = look::DARK;
        let own = [("ink", "red"), ("lamp", "#12345"), ("what", "#123456"), ("bad", "#112233")];
        let own = own.map(|(key, text)| (key.to_owned(), text.to_owned()));
        apply(&mut colours, &own.into());
        assert_eq!(colours.bad, hex(0x112233));
        assert_eq!(colours.ink, look::DARK.ink);
        assert_eq!(colours.lamp, look::DARK.lamp);
    }

    #[test]
    fn an_account_has_the_picture_that_was_chosen() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = ready(own.path());
        let server = launcher.server.clone().unwrap();
        for name in ["anna", "bert"] {
            launcher.settings.add_account(&server, name);
        }
        let file = own.path().join("cat.jpg");
        let picture = image::RgbImage::from_fn(300, 200, |x, _| {
            image::Rgb(if x < 150 { [220, 60, 40] } else { [40, 90, 220] })
        });
        picture.save(&file).unwrap();
        let key = faces::key(&server, "anna");
        let kept = faces::keep(own.path(), &key, &file);
        let _ = launcher.update(send(Message::Kept(key.clone(), kept)));
        assert!(launcher.own_picture("anna").is_some() && launcher.own_picture("bert").is_none());
        assert!(faces::load(own.path()).contains_key(&key), "it is there at the next start");
        launcher.settings_open = true;
        let _ = launcher.update(send(Message::Show(true)));
        let _ = launcher.update(send(Message::Section(Section::Pictures)));
        press(&mut launcher, "", "appearance-pictures.png");
        launcher.settings_open = false;
        launcher.settings.layout = crate::settings::Layout::Cards;
        looks(&mut launcher, "own-picture");

        let _ = launcher.update(send(Message::Remove("anna".into())));
        assert!(launcher.own_picture("anna").is_none() && faces::load(own.path()).is_empty());
        std::fs::write(&file, "no picture").unwrap();
        let kept = faces::keep(own.path(), &key, &file);
        let _ = launcher.update(send(Message::Kept(key, kept)));
        assert!(launcher.appearance.trouble.is_some());
    }
}
