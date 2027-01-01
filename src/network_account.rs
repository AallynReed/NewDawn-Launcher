//! The page of the player's Network account in the Account tab: what its password, 2FA and sign-ins
//! are, and the changing of them. All of it goes to the Network alone.

use iced::widget::{column, image, operation, row, scrollable, text_input};
use iced::widget::{image::FilterMethod, text::Wrapping};
use iced::{Alignment, Length, Task};
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::Agent;
use zeroize::{Zeroize, Zeroizing};

use crate::account::{SettingUp, picture};
use crate::account_view::{caption, codes, fact, note, section};
use crate::app::{self, Launcher, work};
use crate::look::{self, strong, words};
use crate::network::{self, Trouble, hidden};
use crate::view::{Part, eye, link, plain, plain_as};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Password,
    New,
    Again,
    Code,
}

impl Field {
    fn id(self) -> &'static str {
        match self {
            Self::Password => "own-password",
            Self::New => "own-new",
            Self::Again => "own-again",
            Self::Code => "own-code",
        }
    }
}

/// What the page asks the Network to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Show,
    Password,
    SetUp,
    TurnOn,
    TurnOff,
    Everywhere,
}

impl Act {
    /// The id of the button that unfolds it.
    fn id(self) -> String {
        format!("own {self:?}")
    }

    fn needs(self) -> &'static [Field] {
        match self {
            Self::Show | Self::Everywhere => &[],
            Self::Password => &[Field::Password, Field::New, Field::Again],
            Self::SetUp => &[Field::Password],
            Self::TurnOn => &[Field::Code],
            Self::TurnOff => &[Field::Password, Field::Code],
        }
    }
}

/// What the Network tells of the account.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct About {
    email: String,
    two_factor: bool,
    recovery_left: u32,
    launchers: u32,
    browsers: u32,
}

/// A second step that waits for its first code.
#[derive(Clone, Default, Deserialize)]
pub struct Begun {
    wait: Zeroizing<String>,
    key: Zeroizing<String>,
    address: Zeroizing<String>,
}

#[derive(Clone)]
pub enum Answer {
    Shown(About),
    Begun(Begun),
    Codes(Vec<String>),
    Done,
}

#[derive(Clone)]
pub enum Message {
    /// Opens the page of this Network account.
    Show(String),
    Typed(Field, String),
    Unfold(Act),
    Fold,
    Do(Act),
    /// The answer to the question with this number.
    Answered(u64, Act, Result<Answer, Trouble>),
    CopyKey,
    CopyCodes,
    CodesKept,
}

fn send(message: Message) -> app::Message {
    app::Message::Own(message)
}

#[derive(Default)]
pub struct Page {
    /// The username of the account shown; none while a character's page is.
    user: Option<String>,
    about: Option<About>,
    unfolded: Option<Act>,
    typed: [String; 4],
    working: Option<Act>,
    asked: u64,
    setting_up: Option<SettingUp>,
    wait: Zeroizing<String>,
    /// Recovery codes, until the player has kept them.
    pub codes: Vec<String>,
    copied: bool,
    wrong: Option<(Act, Option<Field>, String)>,
    said: Option<&'static str>,
}

impl Page {
    pub fn user(&self) -> Option<&str> {
        self.user.as_deref()
    }

    fn text(&self, field: Field) -> &str {
        &self.typed[field as usize]
    }

    fn wipe(&mut self) {
        self.typed.iter_mut().for_each(Zeroize::zeroize);
    }

    /// Whether what runs brings recovery codes that nobody else can show.
    pub fn is_bound(&self) -> bool {
        self.working == Some(Act::TurnOn)
    }

    pub fn fold(&mut self) {
        (self.unfolded, self.wrong) = (None, None);
        self.wipe();
    }

    /// Goes back to the page of a character.
    pub fn close(&mut self) {
        if !self.is_bound() {
            self.leave();
        }
    }

    /// Forgets the account `user`, whose sign-in has ended.
    pub fn forget(&mut self, user: &str) {
        if self.user() == Some(user) {
            self.leave();
        }
    }

    /// Forgets everything but recovery codes that the player has not kept yet.
    fn leave(&mut self) {
        self.wipe();
        let (asked, codes) = (self.asked + 1, std::mem::take(&mut self.codes));
        *self = Self { asked, codes, ..Self::default() };
    }

    fn may(&self, act: Act) -> bool {
        self.working.is_none() && act.needs().iter().all(|field| !self.text(*field).is_empty())
    }

    fn start(&mut self, act: Act, agent: &Agent) -> Task<app::Message> {
        let Some(user) = self.user.clone().filter(|_| self.may(act)) else {
            return Task::none();
        };
        self.wrong = None;
        if act != Act::Show {
            self.said = None;
        }
        if act == Act::Password && self.text(Field::New) != self.text(Field::Again) {
            let why = t!("account_view.these_two_differ").to_owned();
            self.wrong = Some((act, Some(Field::Again), why));
            return operation::focus(Field::Again.id());
        }
        self.asked += 1;
        self.working = Some(act);
        let typed = |field| Zeroizing::new(self.text(field).to_owned());
        let [password, new, code] = [Field::Password, Field::New, Field::Code].map(typed);
        let (agent, number, wait) = (agent.clone(), self.asked, self.wait.clone());
        work(move || {
            let body = json!({ "password": *password, "new": *new, "code": code.trim(),
                "wait": *wait });
            send(Message::Answered(number, act, ask(&agent, &user, act, &body)))
        })
    }

    fn refused(&mut self, act: Act, trouble: Trouble) -> Task<app::Message> {
        let field = match trouble.word.as_str() {
            "wrong-password" => Some(Field::Password),
            "password-length" | "password-common" => Some(Field::New),
            "wrong-code" => Some(Field::Code),
            _ => None,
        };
        match field {
            Some(Field::New) => [Field::New, Field::Again].map(|field| self.forget_typed(field)),
            Some(field) => [self.forget_typed(field), ()],
            None => [self.wipe(), ()],
        };
        if act == Act::TurnOn && trouble.over {
            self.setting_up = None;
        }
        self.wrong = Some((act, field, trouble.why));
        field.map_or_else(Task::none, |field| operation::focus(field.id()))
    }

    fn forget_typed(&mut self, field: Field) {
        self.typed[field as usize].zeroize();
    }
}

fn ask(agent: &Agent, user: &str, act: Act, body: &Value) -> Result<Answer, Trouble> {
    let token = network::token(user).ok_or_else(Trouble::signed_out)?;
    let post = |path| network::post(agent, path, Some(&token), body);
    let unread = |_| Trouble::silent();
    match act {
        Act::Show => {
            let said = network::get(agent, "/v1/account", &token)?;
            serde_json::from_value(said).map(Answer::Shown).map_err(unread)
        }
        Act::SetUp => {
            let said = post("/v1/account/two-factor")?;
            serde_json::from_value(said).map(Answer::Begun).map_err(unread)
        }
        Act::TurnOn => {
            let mut said = post("/v1/account/two-factor/on")?;
            serde_json::from_value(said["codes"].take()).map(Answer::Codes).map_err(unread)
        }
        Act::Password => post("/v1/account/password").map(|_| Answer::Done),
        Act::TurnOff => post("/v1/account/two-factor/off").map(|_| Answer::Done),
        Act::Everywhere => post("/v1/account/signout-everywhere").map(|_| Answer::Done),
    }
}

impl Launcher {
    /// The Network account whose page the Account tab shows.
    pub fn own_shown(&self) -> Option<&str> {
        let user = self.account.own.user()?;
        self.networks_here().contains(&user).then_some(user)
    }

    pub fn own_page(&mut self, message: Message) -> Task<app::Message> {
        let agent = self.agent.clone();
        let page = &mut self.account.own;
        match message {
            Message::Show(_) if page.is_bound() => {}
            Message::Show(user) => {
                if page.user() != Some(&user) {
                    page.leave();
                    page.user = Some(user);
                }
                return page.start(Act::Show, &agent);
            }
            Message::Typed(field, typed) => {
                page.forget_typed(field);
                page.typed[field as usize] = typed;
                if page.wrong.as_ref().is_some_and(|(_, at, _)| *at == Some(field)) {
                    page.wrong = None;
                }
            }
            Message::Unfold(act) => {
                page.fold();
                (page.unfolded, page.said) = (Some(act), None);
                let first = act.needs().first();
                return first.map_or_else(Task::none, |field| operation::focus(field.id()));
            }
            Message::Fold if page.working.is_some() => {}
            Message::Fold => page.fold(),
            // A sign-in on its way would use the one that is about to end.
            Message::Do(Act::Everywhere) if self.signing_in => {}
            Message::Do(act) => return page.start(act, &agent),
            Message::Answered(number, act, answer) if number == page.asked => {
                page.working = None;
                let word = match &answer {
                    Ok(_) => "done",
                    Err(trouble) if trouble.word.is_empty() => "no answer",
                    Err(trouble) => &trouble.word,
                };
                let line = format!("Network account: {act:?}, {word:.20}.");
                let ended = match &answer {
                    Ok(_) if act == Act::Everywhere => Some(Ok(t!("network.out_everywhere"))),
                    Err(trouble) if trouble.word == "signed-out" => Some(Err(trouble.why.clone())),
                    _ => None,
                };
                let user = page.user.clone().unwrap_or_default();
                self.say(&line);
                if let Some(said) = ended {
                    return self.network_ended(&user, said);
                }
                return match answer {
                    Ok(answer) => self.own_goes_on(act, answer),
                    Err(trouble) => self.account.own.refused(act, trouble),
                };
            }
            Message::Answered(..) => {}
            Message::CopyKey => {
                let key = page.setting_up.as_ref().and_then(|begun| begun.key.as_ref());
                if let Some(key) = key {
                    page.copied = true;
                    return iced::clipboard::write(key.to_string());
                }
            }
            Message::CopyCodes => {
                page.copied = true;
                return iced::clipboard::write(page.codes.join("\r\n"));
            }
            Message::CodesKept => {
                page.codes.iter_mut().for_each(Zeroize::zeroize);
                page.codes.clear();
                page.copied = false;
            }
        }
        Task::none()
    }

    fn own_goes_on(&mut self, act: Act, answer: Answer) -> Task<app::Message> {
        let page = &mut self.account.own;
        match answer {
            Answer::Shown(about) => {
                page.about = Some(about);
                return Task::none();
            }
            Answer::Begun(begun) => {
                page.fold();
                page.copied = false;
                let picture = picture(&begun.address);
                page.wait = begun.wait;
                page.setting_up = Some(SettingUp { key: Some(begun.key), picture, to: None });
                return operation::focus(Field::Code.id());
            }
            Answer::Codes(codes) => {
                (page.codes, page.copied, page.setting_up) = (codes, false, None);
                page.said = Some(t!("network.two_factor_is_on"));
            }
            Answer::Done if act == Act::Password => {
                page.said = Some(t!("network.password_changed_here"));
            }
            Answer::Done => page.said = Some(t!("network.two_factor_is_off")),
        }
        page.fold();
        page.start(Act::Show, &self.agent)
    }
}

/// A field for `act`, which Enter does.
fn field<'a>(page: &'a Page, field: Field, label: &'a str, hint: &'a str, act: Act) -> Part<'a> {
    let typed = move |typed| send(Message::Typed(field, typed));
    let input = text_input("", page.text(field))
        .id(field.id())
        .on_input_maybe(
            (page.working.is_none() || page.working == Some(Act::Show)).then_some(typed),
        )
        .on_submit_maybe(page.may(act).then_some(send(Message::Do(act))))
        .secure(field != Field::Code)
        .padding([8, 12])
        .size(15)
        .style(look::field)
        .font(look::font())
        .width(Length::Fixed(340.0));
    let below = match &page.wrong {
        Some((_, Some(at), why)) if *at == field => Some(words(why.as_str(), 13.0, look::BAD)),
        _ => (!hint.is_empty()).then(|| words(hint, 13.0, look::INK_2)),
    };
    column![words(label, 13.0, look::INK_2), input].push(below).spacing(3).into()
}

fn does<'a>(page: &Page, act: Act, label: &'a str) -> Part<'a> {
    let label = if page.working == Some(act) { t!("account_view.working") } else { label };
    plain(label, page.may(act).then_some(send(Message::Do(act))))
}

/// The button that unfolds what `act` needs, or folds it again.
fn unfolds<'a>(page: &Page, act: Act, label: &'a str) -> Part<'a> {
    let free = page.working.is_none_or(|now| now == Act::Show);
    let (label, press) = match page.unfolded == Some(act) {
        true => (t!("account_view.cancel"), Message::Fold),
        false => (label, Message::Unfold(act)),
    };
    plain_as(act.id(), label, free.then_some(send(press)))
}

/// What went wrong with `act`, when no one field is at fault.
fn under(page: &Page, act: Act) -> Option<Part<'_>> {
    let (of, field, why) = page.wrong.as_ref()?;
    (*of == act && field.is_none()).then(|| words(why.as_str(), 14.0, look::BAD).into())
}

/// The recovery codes, which are shown this once.
pub fn kept_codes(page: &Page) -> Option<Part<'_>> {
    let kept = || send(Message::CodesKept);
    (!page.codes.is_empty())
        .then(|| codes(&page.codes, page.said, page.copied, kept(), send(Message::CopyCodes)))
}

pub fn view<'a>(app: &'a Launcher, user: &'a str) -> Part<'a> {
    let page = &app.account.own;
    let said = page.said.map(|said| note(words(said, 14.0, look::INK).into()));
    let all = column![].push(said).push(overview(app, page, user));
    let all = match &page.about {
        Some(about) => {
            all.push(two_factor(page, about)).push(password(page)).push(everywhere(page))
        }
        None => {
            all.push(under(page, Act::Show)).push(under(page, Act::Show).is_some().then(|| {
                let again = send(Message::Do(Act::Show));
                plain(t!("view.try_again"), Some(again))
            }))
        }
    };
    let all = all.spacing(10).padding(iced::Padding::from([4, 4]).right(18));
    scrollable(all).style(look::scroll).width(Length::Fill).height(Length::Fill).into()
}

fn overview<'a>(app: &'a Launcher, page: &'a Page, user: &'a str) -> Part<'a> {
    let ink = |said: String| -> Part<'a> { words(said, 15.0, look::INK).into() };
    let shown = app.revealed.contains(user);
    let show = |said: &str| if shown { said.to_owned() } else { hidden(said) };
    let name = words(show(user), 15.0, look::INK).wrapping(Wrapping::None);
    let name = row![name, eye(!shown, app::Message::Reveal(user.to_owned()), true)];
    let name = name.spacing(4).align_y(Alignment::Center);
    let about = page.about.as_ref();
    let email = about.map_or_else(|| "…".to_owned(), |about| show(&about.email));
    let places = about.map_or_else(
        || "…".to_owned(),
        |about| {
            let launchers = many!(about.launchers, "network.launchers", count = about.launchers);
            let browsers = many!(about.browsers, "network.browsers", count = about.browsers);
            format!("{launchers}, {browsers}")
        },
    );
    let most = app.info.as_ref().and_then(|info| info.characters).unwrap_or(1);
    let has = app.characters_of(user).len();
    let facts = column![
        row![fact(t!("network.username"), name), fact(t!("account_view.email"), ink(email))],
        row![
            fact(t!("network.your_characters"), ink(t!("network.characters", has, most))),
            fact(t!("network.signed_in_now"), ink(places)),
        ],
    ];
    let out = app::Message::Network(network::Message::SignOut(user.to_owned()));
    let site = app::Message::Network(network::Message::Site);
    let buttons = row![plain(t!("account_view.open_the_website"), Some(site))]
        .push(link(t!("view.sign_out"), out))
        .spacing(18)
        .align_y(Alignment::Center);
    let banned = app.bans(user).then(|| words(t!("network.banned"), 14.0, look::BAD).into());
    let mut parts = vec![caption(t!("network.about_the_account"))];
    parts.extend(banned);
    parts.push(facts.spacing(10).into());
    parts.push(buttons.into());
    section(t!("network.title"), None, parts)
}

fn password(page: &Page) -> Part<'_> {
    let act = Act::Password;
    let mut parts = Vec::new();
    if page.unfolded == Some(act) {
        let rule = t!("account_view.password_rule");
        parts.push(field(page, Field::Password, t!("account_view.password_now"), "", act));
        parts.push(field(page, Field::New, t!("account_view.new_password"), rule, act));
        parts.push(field(page, Field::Again, t!("account_view.new_password_again"), "", act));
        parts.push(does(page, act, t!("account_view.change_the_password")));
    } else {
        parts.push(caption(t!("network.about_the_password")));
    }
    parts.extend(under(page, act));
    let button = unfolds(page, act, t!("account_view.change_password"));
    section(t!("account_view.password"), Some(button), parts)
}

fn two_factor<'a>(page: &'a Page, about: &About) -> Part<'a> {
    let (act, label) = match (about.two_factor, &page.setting_up) {
        (true, _) => (Act::TurnOff, t!("account_view.turn_off_2fa")),
        (false, Some(_)) => (Act::SetUp, t!("account_view.start_again")),
        (false, None) => (Act::SetUp, t!("account_view.set_up_2fa")),
    };
    let mut parts = Vec::new();
    if about.two_factor {
        let left = match about.recovery_left {
            0 => t!("account_view.no_recovery_codes_left").to_owned(),
            count => many!(count, "account_view.recovery_codes_left", count),
        };
        let from = t!("account_view.from_your_app");
        let said = t!("account_view.about_2fa_on", from, left);
        parts.push(words(said, 14.0, look::INK).into());
        if about.recovery_left < 3 {
            parts.push(caption(t!("network.for_new_codes")));
        }
    } else if page.setting_up.is_none() {
        parts.push(caption(t!("account_view.about_2fa")));
    }
    if let Some(begun) = page.setting_up.as_ref().filter(|_| page.unfolded.is_none()) {
        parts.push(proof(page, begun));
    }
    if page.unfolded == Some(act) {
        parts.push(field(page, Field::Password, t!("account_view.password"), "", act));
        if act == Act::TurnOff {
            let label = t!("account_view.code_or_a_recovery_code");
            parts.push(field(page, Field::Code, label, "", act));
            parts.push(does(page, act, t!("account_view.turn_it_off")));
        } else {
            parts.push(caption(t!("account_view.your_codes_will_come_from_an")));
            parts.push(does(page, act, t!("account_view.go_on")));
        }
    }
    parts.extend(under(page, act));
    let title = t!("account_view.two_factor_sign_in_2fa");
    section(title, Some(unfolds(page, act, label)), parts)
}

/// The step that proves the app: the code to scan, and the first one that it shows.
fn proof<'a>(page: &'a Page, begun: &'a SettingUp) -> Part<'a> {
    let act = Act::TurnOn;
    let said = match begun.picture {
        Some(_) => t!("account_view.scan_this_with_your_authenticator_app"),
        None => t!("account_view.type_this_key_into_your_authenticator"),
    };
    let copy = match page.copied {
        true => t!("account_view.copied"),
        false => t!("account_view.copy_the_key"),
    };
    let side = column![words(said, 14.0, look::INK)]
        .push(begun.key.as_ref().map(|key| strong(key.as_str(), 15.0)))
        .push(link(copy, send(Message::CopyKey)))
        .push(field(page, Field::Code, t!("account_view.code"), "", act))
        .push(does(page, act, t!("account_view.turn_on_2fa")))
        .push(under(page, act))
        .spacing(10)
        .width(Length::Fill);
    let picture = begun.picture.as_ref().map(|(picture, dots)| {
        let wide = Length::Fixed(*dots as f32 * 4.0);
        image(picture.clone()).filter_method(FilterMethod::Nearest).width(wide).height(wide)
    });
    row![].push(picture).push(side).spacing(20).into()
}

fn everywhere(page: &Page) -> Part<'_> {
    let act = Act::Everywhere;
    let mut parts = vec![caption(t!("network.about_everywhere"))];
    if page.unfolded == Some(act) {
        parts.push(does(page, act, t!("account_view.sign_out_everywhere_now")));
    }
    parts.extend(under(page, act));
    let button = unfolds(page, act, t!("account_view.sign_out_everywhere"));
    section(t!("network.everywhere"), Some(button), parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account;
    use crate::app::tests::press;
    use crate::keys;
    use crate::network::tests::joining;
    use crate::settings::Layout;

    const KEY: &str = "JBSWY3DPEHPK3PXP";

    /// A launcher with one Network account, `someone`, and `names` played with it.
    fn with(own: &std::path::Path, names: &[(&str, &str)]) -> Launcher {
        let mut launcher = joining(own);
        let server = launcher.server.clone().unwrap();
        let info = launcher.info.as_mut().unwrap();
        (info.account, info.characters) = (true, Some(6));
        launcher.settings.networks = vec!["someone".into()];
        for (name, shown) in names {
            launcher.settings.add_account(&server, name);
            launcher.settings.set_network(&server, name, true);
            launcher.settings.set_with(&server, name, Some("someone"));
            launcher.settings.set_shown(&server, name, Some((*shown).into()));
        }
        launcher
    }

    /// Lets the Network answer `act`.
    fn tell(launcher: &mut Launcher, act: Act, answer: Result<Answer, Trouble>) {
        launcher.account.own.working = Some(act);
        let number = launcher.account.own.asked;
        let _ = launcher.update(send(Message::Answered(number, act, answer)));
    }

    fn about(two_factor: bool) -> Answer {
        Answer::Shown(About {
            email: "someone@example.org".into(),
            two_factor,
            recovery_left: if two_factor { 2 } else { 0 },
            launchers: 2,
            browsers: 1,
        })
    }

    fn typed(launcher: &mut Launcher, field: Field, text: &str) {
        let _ = launcher.update(send(Message::Typed(field, text.into())));
    }

    fn sees(launcher: &Launcher, words: &str) -> bool {
        iced_test::simulator(crate::view::view(launcher)).find(words).is_ok()
    }

    fn looks(launcher: &mut Launcher, name: &str) {
        keys::tests::each_look(|shade, size, look| {
            let _ = launcher.update(app::Message::Shade(shade));
            let theme = launcher.theme.clone();
            let mut window = keys::tests::Window::new(crate::view::view(launcher), size);
            window.save(&theme, &format!("{name}-{look}"));
        });
    }

    fn refusal(word: &str) -> Trouble {
        let mut trouble = Trouble::plain("No.");
        trouble.word = word.into();
        trouble
    }

    #[test]
    fn the_network_account_stands_above_its_characters() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &[("nw_1", "Anna"), ("nw_2", "Berta")]);
        let _ = launcher.update(app::Message::Account(account::Message::Show));
        assert!(launcher.own_shown().is_none(), "a character comes first");
        press(&mut launcher, "Network account", "own-list.png");
        assert_eq!(launcher.own_shown(), Some("someone"));
        assert_eq!(launcher.account.own.working, Some(Act::Show));
        looks(&mut launcher, "own-loading");
        tell(&mut launcher, Act::Show, Err(Trouble::silent()));
        press(&mut launcher, "Try again", "own-silent.png");
        tell(&mut launcher, Act::Show, Ok(about(false)));
        assert!(!sees(&launcher, "someone") && !sees(&launcher, "someone@example.org"));
        let _ = launcher.update(app::Message::Reveal("someone".into()));
        assert!(sees(&launcher, "someone") && sees(&launcher, "someone@example.org"));
        for layout in [Layout::Classic, Layout::Cards, Layout::Side, Layout::Bar] {
            let _ = launcher.update(app::Message::Layout(layout));
            looks(&mut launcher, &format!("own-{layout:?}"));
        }
        let _ = launcher.update(app::Message::Layout(Layout::Classic));
        press(&mut launcher, "Berta", "own-to-character.png");
        assert!(launcher.own_shown().is_none());
        assert_eq!(launcher.account.of.as_deref(), Some("nw_2"));
    }

    #[test]
    fn without_a_character_there_is_the_network_account() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &[]);
        let _ = launcher.update(app::Message::Account(account::Message::Show));
        assert_eq!(launcher.own_shown(), Some("someone"));
        press(&mut launcher, "", "own-nobody.png");
        launcher.info.as_mut().unwrap().network = None;
        assert!(launcher.own_shown().is_none(), "this server has accounts of its own");
        assert!(!sees(&launcher, "Network account"));
    }

    #[test]
    fn two_factor_is_set_up_and_its_codes_are_kept() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &[("nw_1", "Anna")]);
        let _ = launcher.update(send(Message::Show("someone".into())));
        launcher.account.open = true;
        tell(&mut launcher, Act::Show, Ok(about(false)));
        press(&mut launcher, "Set up 2FA", "own-2fa.png");
        assert!(!launcher.account.own.may(Act::SetUp));
        typed(&mut launcher, Field::Password, "wrong");
        tell(&mut launcher, Act::SetUp, Err(refusal("wrong-password")));
        assert!(launcher.account.own.text(Field::Password).is_empty() && sees(&launcher, "No."));
        let address = format!("otpauth://totp/New%20Dawn%20Network:someone?secret={KEY}");
        let begun = Begun {
            wait: Zeroizing::new("w".into()),
            key: Zeroizing::new(KEY.into()),
            address: Zeroizing::new(address),
        };
        tell(&mut launcher, Act::SetUp, Ok(Answer::Begun(begun)));
        looks(&mut launcher, "own-2fa-begun");
        typed(&mut launcher, Field::Code, "000000");
        tell(&mut launcher, Act::TurnOn, Err(refusal("wrong-code")));
        assert!(launcher.account.own.setting_up.is_some(), "another try");
        typed(&mut launcher, Field::Code, "123456");
        launcher.account.own.working = Some(Act::TurnOn);
        let _ = launcher.update(app::Message::Account(account::Message::Of("nw_1".into())));
        let _ = launcher.update(app::Message::Network(network::Message::SignOut("someone".into())));
        assert_eq!(launcher.own_shown(), Some("someone"), "the codes are on their way");
        let codes: Vec<String> = (0..8).map(|at| format!("abcd-efg{at}")).collect();
        tell(&mut launcher, Act::TurnOn, Ok(Answer::Codes(codes)));
        press(&mut launcher, "", "own-codes.png");
        let _ = launcher.update(app::Message::ShowPlay);
        let _ = launcher.update(app::Message::Account(account::Message::Show));
        press(&mut launcher, "I have kept them", "own-codes-again.png");
        assert!(launcher.account.own.codes.is_empty());
        tell(&mut launcher, Act::Show, Ok(about(true)));
        looks(&mut launcher, "own-2fa-on");
        press(&mut launcher, "Turn off 2FA", "own-2fa-off.png");
        typed(&mut launcher, Field::Password, "right");
        assert!(!launcher.account.own.may(Act::TurnOff), "it takes a code");
        tell(&mut launcher, Act::TurnOff, Err(refusal("wrong-code")));
        assert_eq!(launcher.account.own.text(Field::Password), "right");
    }

    #[test]
    fn the_password_changes_and_every_sign_in_ends() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = with(own.path(), &[("nw_1", "Anna")]);
        let _ = launcher.update(send(Message::Show("someone".into())));
        launcher.account.open = true;
        tell(&mut launcher, Act::Show, Ok(about(false)));
        press(&mut launcher, "Change password", "own-password.png");
        for (field, text) in
            [(Field::Password, "old horse"), (Field::New, "new horse"), (Field::Again, "newhorse")]
        {
            typed(&mut launcher, field, text);
        }
        press(&mut launcher, "", "own-password-typed.png");
        let _ = launcher.update(send(Message::Do(Act::Password)));
        assert!(launcher.account.own.working.is_none(), "the two differ");
        looks(&mut launcher, "own-password-differs");
        typed(&mut launcher, Field::Again, "new horse");
        let _ = launcher.update(send(Message::Do(Act::Password)));
        assert_eq!(launcher.account.own.working, Some(Act::Password));
        tell(&mut launcher, Act::Password, Ok(Answer::Done));
        assert!(launcher.account.own.text(Field::New).is_empty());
        tell(&mut launcher, Act::Show, Ok(about(false)));

        press(&mut launcher, "Sign out everywhere", "own-everywhere.png");
        let _ = launcher.update(send(Message::Do(Act::Everywhere)));
        tell(&mut launcher, Act::Everywhere, Ok(Answer::Done));
        assert!(launcher.settings.networks.is_empty() && launcher.accounts().is_empty());
        assert_eq!(launcher.network.step, Some(network::Step::SignIn));
        press(&mut launcher, "", "own-everywhere-done.png");
    }
}
