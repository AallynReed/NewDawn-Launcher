//! Signing in and starting the game. The server's answer to a sign-in is a ticket; the game reads
//! it from the file that `[User] Ticket` names and skips its login window.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Child;
#[cfg(windows)]
use std::process::Command;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ureq::Agent;
use zeroize::Zeroizing;

use crate::account::Other;
use crate::pc;
use crate::server::{self, ServerInfo};
use crate::texts::language;

pub const EXE: &str = "Trove_x64.exe";
/// New Dawn's client, which a server may hand out without the game's own program. The second is its old name.
const CLIENTS: [&str; 2] = ["NewDawn.exe", "libretrv-client.exe"];

pub fn has_game(folder: &Path) -> bool {
    let mut programs = std::iter::once(EXE).chain(CLIENTS);
    programs.any(|exe| folder.join(exe).is_file())
}
const CHANNEL: &str = "131";
const TICKET_MAX: u64 = 16 * 1024;
/// The header of a refusal that asks for the account's code: `app` or `email`.
const CODE: &str = "X-LibreTRV-Code";
/// The header of a refusal that ends a kept sign-in.
const ENDED: &str = "X-LibreTRV-Ended";
/// The header of a refusal of a Network player who is banned there.
const BANNED: &str = "X-LibreTRV-Banned";
/// The header of a refusal that names the field at fault.
const FIELD: &str = "X-LibreTRV-Field";
const TICKET_PREFIX: &str = "sign-in-";

/// How long the ticket's file stays for a game that is slow to start.
const TICKET_STAYS: Duration = Duration::from_secs(180);
/// How old a ticket is that no game reads any more. Proton may fetch for long before one does.
const LEFT: Duration = if cfg!(windows) { TICKET_STAYS } else { Duration::from_secs(60 * 60) };

/// A sign-in for the game, good for some hours. Never shown or logged.
#[derive(Clone)]
pub struct Ticket(Zeroizing<String>);

/// What the server answers to a sign-in.
#[derive(Clone)]
pub struct SignedIn {
    pub name: String,
    /// The In-Game Name, once there is one.
    pub shown: Option<String>,
    pub ticket: Ticket,
    /// What signs in next time in place of the password, when the player keeps the sign-in.
    pub token: Option<Zeroizing<String>>,
    /// All that a Network player has there, this one too, when the server tells.
    pub characters: Option<Vec<Character>>,
}

/// One of the accounts of a Network player on a server.
#[derive(Clone, Deserialize)]
pub struct Character {
    pub name: String,
    #[serde(default)]
    pub shown: Option<String>,
}

#[cfg(test)]
impl SignedIn {
    pub fn made_up(name: &str, shown: Option<&str>) -> Self {
        let (name, shown) = (name.to_owned(), shown.map(str::to_owned));
        let ticket = Ticket(Zeroizing::new("t".into()));
        Self { name, shown, ticket, token: None, characters: None }
    }
}

#[derive(Deserialize)]
struct Answer {
    name: String,
    #[serde(default)]
    shown: Option<String>,
    ticket: Zeroizing<String>,
    #[serde(default)]
    token: Option<Zeroizing<String>>,
    #[serde(default)]
    characters: Option<Vec<Character>>,
}

/// What a server says of the ban of a player of the Network.
#[derive(Clone, Default, Deserialize)]
pub struct Ban {
    pub banned: bool,
    /// Why, when an admin wrote it for the player.
    #[serde(default)]
    pub told: Option<String>,
    /// When it ends; none for good.
    #[serde(default)]
    pub ends: Option<String>,
}

/// Asks the server about the ban of the player whose `pass` it is; none from one that says nothing.
pub fn ban(agent: &Agent, info: &ServerInfo, pass: &str) -> Option<Ban> {
    let said = post(agent, info, "network/ban", &[("pass", pass)]).ok()?;
    if said.status == 200 { serde_json::from_str(&said.text).ok() } else { None }
}

/// Asks the server which characters the player whose `pass` it is has there, and what each has
/// reached.
pub fn characters(agent: &Agent, info: &ServerInfo, pass: &str) -> Result<Vec<Other>, String> {
    #[derive(Deserialize)]
    struct All {
        characters: Vec<Other>,
    }
    let said = post(agent, info, "network/characters", &[("pass", pass)]).map_err(Refused::why)?;
    if said.status != 200 {
        return Err(t!("server.the_server_answered_with_error", status = said.status));
    }
    let all = serde_json::from_str::<All>(&said.text);
    let all = all.map_err(|_| t!("play.the_servers_answer_cannot_be_used").to_owned())?;
    Ok(all.characters)
}

/// Why a sign-in failed.
#[derive(Clone)]
pub enum Refused {
    /// The server refused it.
    Told(String),
    /// The kept sign-in works no longer.
    Ended(String),
    /// The player is banned there.
    Banned(String),
    /// The account cannot have the In-Game Name.
    Name(String),
    /// The password is right and the account asks for a code too, which the server mails or an app
    /// shows.
    /// `wrong` when one was sent and refused.
    Code { mailed: bool, wrong: bool, why: String },
    /// The server did not answer as it should; the sign-in may still be good.
    Failed(String),
}

impl Refused {
    fn why(self) -> String {
        match self {
            Self::Told(why)
            | Self::Ended(why)
            | Self::Banned(why)
            | Self::Name(why)
            | Self::Code { why, .. }
            | Self::Failed(why) => why,
        }
    }
}

pub fn sign_in(
    agent: &Agent,
    info: &ServerInfo,
    name: &str,
    password: &str,
    code: &str,
    keep: bool,
) -> Result<SignedIn, Refused> {
    let keep = if keep { "1" } else { "0" };
    let form = [("username", name), ("password", password), ("code", code), ("keep", keep)];
    ask(agent, info, "signin", &form)
}

/// Signs in with the token of a kept sign-in.
pub fn resume(agent: &Agent, info: &ServerInfo, token: &str) -> Result<SignedIn, Refused> {
    ask(agent, info, "resume", &[("token", token)])
}

/// Tells the server to forget a kept sign-in.
pub fn sign_out(agent: &Agent, info: &ServerInfo, token: &str) {
    let _ = agent.post(url(info, "signout")).send_form([("token", token)]);
}

fn url(info: &ServerInfo, what: &str) -> String {
    format!("{}/launcher/{what}", info.login.trim_end_matches('/'))
}

/// What a server answers to a player of the Network.
pub enum Entered {
    In(SignedIn),
    /// They have no account there; `new` is `open` or `invite` when they may have a new one.
    New {
        claim: String,
        new: Option<String>,
        /// Whether the server takes the In-Game Name of a new one.
        names: bool,
    },
}

#[derive(Deserialize)]
struct NewHere {
    claim: String,
    new: Option<String>,
    /// An older server does not say.
    #[serde(default)]
    names: bool,
}

/// What a server says about an In-Game Name.
#[derive(Clone, Deserialize)]
pub struct Named {
    /// Why it cannot be had; none when it is free.
    pub why: Option<String>,
    /// Free names like it.
    pub others: Vec<String>,
}

/// Asks the server whether the player of the `claim` can have the In-Game Name `name`.
pub fn is_free(agent: &Agent, info: &ServerInfo, claim: &str, name: &str) -> Option<Named> {
    let said = post(agent, info, "network/free", &[("claim", claim), ("name", name)]).ok()?;
    if said.status == 200 { serde_json::from_str(&said.text).ok() } else { None }
}

pub fn ask_network(
    agent: &Agent,
    info: &ServerInfo,
    what: &str,
    form: &[(&str, &str)],
) -> Result<Entered, Refused> {
    let Said { status, text, code, banned, name, .. } = post(agent, info, what, form)?;
    if status == 202 {
        let new: Option<NewHere> = serde_json::from_str(&text).ok();
        let unread = || Refused::Failed(t!("play.the_servers_answer_cannot_be_used").into());
        return new
            .map(|NewHere { claim, new, names }| Entered::New { claim, new, names })
            .ok_or_else(unread);
    }
    // 404: the character is not this player's. 409: somebody has that account already, or the player
    // has too many. 410: it took too long.
    let read = read_answer(if matches!(status, 404 | 409 | 410) { 403 } else { status }, &text);
    match (read, code) {
        (Ok(signed), _) => Ok(Entered::In(signed)),
        (Err(Refused::Told(why)), _) if banned => Err(Refused::Banned(why)),
        (Err(Refused::Told(why)), _) if name => Err(Refused::Name(why)),
        (Err(Refused::Told(why)), _) if status == 404 => Err(Refused::Ended(why)),
        (Err(Refused::Told(why)), Some(mailed)) => {
            Err(Refused::Code { mailed, wrong: status == 401, why })
        }
        (Err(refused), _) => Err(refused),
    }
}

struct Said {
    status: u16,
    text: Zeroizing<String>,
    /// Whether the code that it asks for is mailed, when it asks for one.
    code: Option<bool>,
    /// Whether it ended a kept sign-in.
    ended: bool,
    banned: bool,
    /// Whether it is about the In-Game Name.
    name: bool,
}

fn post(
    agent: &Agent,
    info: &ServerInfo,
    what: &str,
    form: &[(&str, &str)],
) -> Result<Said, Refused> {
    let request = agent.post(url(info, what)).header("Accept-Language", language().tag());
    let enters = matches!(what, "network" | "network/new" | "network/connect");
    let pc = (info.one_player_per_pc && enters).then(|| pc::mark(&info.login)).flatten();
    let pc = pc.as_deref().map(|pc| ("pc", pc));
    let sent = request.send_form(form.iter().copied().chain(pc));
    let mut answer = sent.map_err(|error| Refused::Failed(server::unreachable(&error)))?;
    let status = answer.status().as_u16();
    let [ended, banned] = [ENDED, BANNED].map(|name| answer.headers().contains_key(name));
    let code = answer.headers().get(CODE).map(|from| from == "email");
    let name = answer.headers().get(FIELD).is_some_and(|field| field == "name");
    let body = answer.body_mut().with_config().limit(TICKET_MAX);
    let text = Zeroizing::new(body.read_to_string().unwrap_or_default());
    Ok(Said { status, text, code, ended, banned, name })
}

fn ask(
    agent: &Agent,
    info: &ServerInfo,
    what: &str,
    form: &[(&str, &str)],
) -> Result<SignedIn, Refused> {
    let Said { status, text, code, ended, .. } = post(agent, info, what, form)?;
    match (read_answer(status, &text), code) {
        (Err(Refused::Told(why)), Some(mailed)) => {
            Err(Refused::Code { mailed, wrong: status == 401, why })
        }
        (Err(Refused::Told(why)), None) if ended => Err(Refused::Ended(why)),
        (answer, _) => answer,
    }
}

fn read_answer(status: u16, text: &str) -> Result<SignedIn, Refused> {
    let whole = |ticket: &str| ticket.contains("Signature:") && ticket.contains("</authTicket>");
    let told = !text.trim().is_empty() && text.len() < 300 && !text.contains('<');
    match status {
        200 => match serde_json::from_str::<Answer>(text) {
            Ok(Answer { name, shown, ticket, token, characters }) if whole(&ticket) => {
                Ok(SignedIn { name, shown, ticket: Ticket(ticket), token, characters })
            }
            _ => Err(Refused::Failed(t!("play.the_servers_answer_cannot_be_used").into())),
        },
        400 | 401 | 403 if told => Err(Refused::Told(text.trim().to_owned())),
        401 | 403 => Err(Refused::Told(t!("play.the_server_refused_the_sign_in").into())),
        429 if told => Err(Refused::Failed(text.trim().to_owned())),
        _ => Err(Refused::Failed(t!("play.the_server_could_not_sign_you").into())),
    }
}

enum Process {
    Own(Child),
    /// One that an earlier launcher started, or on Linux the game itself rather than its starter.
    Found(Trace),
}

/// A running game as the launcher remembers it past its own end.
#[derive(Clone, Serialize, Deserialize)]
struct Trace {
    #[serde(default)]
    server: String,
    name: String,
    id: u32,
    started: u64,
}

impl Trace {
    fn of(name: &str, id: u32) -> Option<Self> {
        Some(Self { server: String::new(), name: name.to_owned(), id, started: started(id)? })
    }

    fn runs(&self) -> bool {
        started(self.id) == Some(self.started)
    }
}

/// When the program `id` started, none when it does not run.
fn started(id: u32) -> Option<u64> {
    let id = sysinfo::Pid::from_u32(id);
    let mut system = sysinfo::System::new().ok()?;
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[id]), true);
    system.process(id).map(sysinfo::Process::start_time)
}

const GAMES: &str = "games.json";

/// Writes down which games run, for the next launcher.
pub fn remember<'a>(own: &Path, games: impl Iterator<Item = (&'a str, &'a Game)>) {
    let traces: Vec<Trace> = games
        .filter_map(|(server, game)| {
            let trace = match &game.process {
                Process::Own(child) => Trace::of(&game.name, child.id())?,
                Process::Found(trace) => trace.clone(),
            };
            Some(Trace { server: server.to_owned(), ..trace })
        })
        .collect();
    let _ = fs::write(own.join(GAMES), serde_json::to_vec(&traces).unwrap_or_default());
}

/// The games of an earlier launcher that still run, each with its server's address, which is empty
/// when that launcher knew only one.
pub fn running(own: &Path) -> Vec<(String, Game)> {
    let text = fs::read(own.join(GAMES)).unwrap_or_default();
    let traces: Vec<Trace> = serde_json::from_slice(&text).unwrap_or_default();
    let found = traces.into_iter().filter(Trace::runs).map(|trace| {
        // Such a game still looks for Discord where the launcher before had it.
        #[cfg(not(windows))]
        crate::discord::address();
        let game = Game {
            name: trace.name.clone(),
            process: Process::Found(trace.clone()),
            ticket: None,
            #[cfg(not(windows))]
            dumps: None,
            since: Instant::now().checked_sub(TICKET_STAYS).unwrap_or_else(Instant::now),
            crashed: false,
        };
        (trace.server, game)
    });
    found.collect()
}

/// A game and the account that plays it.
pub struct Game {
    pub name: String,
    process: Process,
    ticket: Option<PathBuf>,
    since: Instant,
    /// Where the game leaves a file when it crashes, and since when one is of this game.
    #[cfg(not(windows))]
    dumps: Option<(PathBuf, std::time::SystemTime)>,
    /// Windows ended the game for an error in it.
    pub crashed: bool,
}

impl Game {
    /// Whether the game still runs. The ticket's file goes once the game has had time to read it.
    pub fn runs(&mut self) -> bool {
        let runs = match &mut self.process {
            Process::Own(child) => match child.try_wait() {
                Ok(None) => true,
                Ok(Some(ended)) => {
                    self.crashed = is_crash(ended.code());
                    false
                }
                Err(_) => false,
            },
            Process::Found(trace) => trace.runs(),
        };
        // Proton keeps the game's exit code to itself.
        #[cfg(not(windows))]
        if !runs && let Some((folder, since)) = &self.dumps {
            self.crashed = crate::linux::has_crashed(folder, *since);
        }
        if !runs || (!self.starts() && self.since.elapsed() > TICKET_STAYS) {
            self.forget();
        }
        runs
    }

    /// Whether the game may still have to read its ticket, however long ago it was started: Proton
    /// may have much to fetch before the game is there.
    fn starts(&self) -> bool {
        cfg!(not(windows)) && matches!(self.process, Process::Own(_))
    }

    /// Looks for the game itself behind what starts it. True when it is found just now.
    #[cfg(not(windows))]
    pub fn finds_itself(&mut self) -> bool {
        let (Process::Own(_), Some(ticket)) = (&self.process, &self.ticket) else { return false };
        let trace = crate::linux::game_with(ticket).and_then(|id| Trace::of(&self.name, id));
        let Some(trace) = trace else { return false };
        self.since = Instant::now();
        if let Process::Own(mut starter) =
            std::mem::replace(&mut self.process, Process::Found(trace))
        {
            std::thread::spawn(move || starter.wait());
        }
        true
    }

    pub fn id(&self) -> u32 {
        match &self.process {
            Process::Own(child) => child.id(),
            Process::Found(trace) => trace.id,
        }
    }

    pub fn age(&self) -> Duration {
        self.since.elapsed()
    }

    fn forget(&mut self) {
        if let Some(path) = self.ticket.take()
            && fs::remove_file(&path).is_err()
            && path.exists()
        {
            self.ticket = Some(path);
        }
    }
}

/// Whether an exit code is one that Windows gives for an error, such as 0xC0000005.
fn is_crash(code: Option<i32>) -> bool {
    code.is_some_and(|code| code as u32 >= 0xC000_0000 && code != -1)
}

impl Drop for Game {
    fn drop(&mut self) {
        if !self.starts() {
            self.forget();
        }
    }
}

/// Starts the game in `folder` for `signed`, its files in `own`, the launcher's data folder.
pub fn start(
    folder: &Path,
    own: &Path,
    info: &ServerInfo,
    signed: &SignedIn,
) -> Result<Game, String> {
    let name = info.client.as_deref().unwrap_or(EXE);
    let exe = folder.join(name);
    if !exe.is_file() {
        return Err(t!("play.is_missing_in", exe = name, folder = folder.display()));
    }
    let failed = |error: std::io::Error| t!("play.the_game_could_not_be_started", error);
    fs::create_dir_all(own).map_err(failed)?;
    sweep(own);
    let key = match &info.public_key {
        Some(pem) => {
            // By its contents: a game that is starting may still have to read another server's.
            let hash = crate::files::hex(&Sha256::digest(pem));
            let path = own.join(format!("server-{}.pem", &hash[..16]));
            fs::write(&path, pem).map_err(failed)?;
            Some(path)
        }
        None => None,
    };
    let file = write_ticket(own, &signed.ticket).map_err(failed)?;
    #[cfg(windows)]
    let mut command = Command::new(&exe);
    #[cfg(not(windows))]
    let mut command = match crate::linux::windows(&exe, own).map_err(failed) {
        Ok(Some(command)) => command,
        none => {
            let _ = fs::remove_file(&file);
            return Err(none.err().unwrap_or_else(|| t!("play.umu_or_wine_is_missing").into()));
        }
    };
    let child = command.current_dir(folder).args(arguments(info, key.as_deref(), &file)).spawn();
    match child {
        Ok(child) => Ok(Game {
            name: signed.name.clone(),
            process: Process::Own(child),
            ticket: Some(file),
            #[cfg(not(windows))]
            dumps: Some((folder.to_owned(), std::time::SystemTime::now())),
            since: Instant::now(),
            crashed: false,
        }),
        Err(error) => {
            let _ = fs::remove_file(&file);
            Err(failed(error))
        }
    }
}

fn arguments(info: &ServerInfo, key: Option<&Path>, ticket: &Path) -> Vec<String> {
    let mut settings = vec![
        format!("[Auth] ServerAddress = {}", info.login),
        format!("[Auth] ChannelId = {CHANNEL}"),
        format!("[AuthServer] Address = {}", info.game),
        format!("[User] Ticket = {}", for_game(ticket)),
    ];
    if let Some(key) = key {
        settings.push(format!("[KeyExchange] PublicKeyFile = {}", for_game(key)));
    }
    #[cfg(not(windows))]
    settings.extend(crate::discord::address().map(|at| format!("[Discord] Address = {at}")));
    settings.into_iter().flat_map(|setting| ["-C".to_owned(), setting]).collect()
}

#[cfg(windows)]
fn for_game(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(not(windows))]
fn for_game(path: &Path) -> String {
    crate::linux::for_windows(path)
}

fn write_ticket(own: &Path, ticket: &Ticket) -> std::io::Result<PathBuf> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let unique = now.unwrap_or_default().as_nanos();
    let path = own.join(format!("{TICKET_PREFIX}{}-{unique}.txt", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&path)?;
    file.write_all(ticket.0.as_bytes())?;
    file.sync_data()?;
    Ok(path)
}

/// Removes the tickets that a launcher closed too early left behind.
pub fn sweep(own: &Path) {
    for entry in fs::read_dir(own).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let old = entry
            .metadata()
            .and_then(|about| about.modified())
            .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > LEFT));
        if old && name.to_string_lossy().starts_with(TICKET_PREFIX) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
pub fn signed(name: &str) -> SignedIn {
    let ticket = Ticket(Zeroizing::new(String::new()));
    SignedIn { ticket, ..SignedIn::made_up(name, Some(name)) }
}

#[cfg(test)]
impl Game {
    /// A game that this test itself plays.
    pub fn running(name: &str) -> Self {
        let trace = Trace::of(name, std::process::id()).unwrap();
        let process = Process::Found(trace);
        Self {
            name: name.into(),
            process,
            ticket: None,
            #[cfg(not(windows))]
            dumps: None,
            since: Instant::now(),
            crashed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(public_key: Option<String>) -> ServerInfo {
        ServerInfo {
            name: "Example".into(),
            login: "https://login.example.org".into(),
            game: "play.example.org:37000".into(),
            public_key,
            files: None,
            build: "B".into(),
            version: None,
            notice: None,
            banner: None,
            banner_link: None,
            sign_up: None,
            join: None,
            network: None,
            characters: None,
            one_player_per_pc: false,
            launchers: None,
            api: None,
            account: false,
            bug_reports: false,
            theme: None,
            colours: None,
            client: None,
            discord_app: None,
            next_build: None,
            news: Vec::new(),
            banned_mods: crate::rules::Rules::default(),
        }
    }

    /// What the launcher posts to `what` of a server that wants the PC's mark, or does not, and the
    /// mark.
    fn posted(what: &str, wanted: bool) -> (String, Option<String>) {
        let (mut info, served) = crate::bug::tests::serve(409, "Leave there first.");
        info.one_player_per_pc = wanted;
        let refused = ask_network(&server::agent(), &info, what, &[("pass", "p")]);
        assert!(matches!(refused, Err(Refused::Told(why)) if why == "Leave there first."));
        let asked = served.join().unwrap();
        (asked.split("\r\n\r\n").nth(1).unwrap().to_owned(), pc::mark(&info.login))
    }

    #[test]
    fn a_server_gets_the_mark_of_the_pc_where_it_wants_it() {
        for what in ["network", "network/new", "network/connect"] {
            let (form, mark) = posted(what, true);
            let marked = mark.map_or_else(|| "pass=p".into(), |mark| format!("pass=p&pc={mark}"));
            assert_eq!(form, marked, "{what}");
            assert_eq!(posted(what, false).0, "pass=p", "{what}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_game_gets_one_setting_per_argument() {
        let given =
            arguments(&info(None), Some(Path::new("C:/a b/server.pem")), Path::new("C:/a b/t.txt"));
        let want = [
            "-C",
            "[Auth] ServerAddress = https://login.example.org",
            "-C",
            "[Auth] ChannelId = 131",
            "-C",
            "[AuthServer] Address = play.example.org:37000",
            "-C",
            "[User] Ticket = C:/a b/t.txt",
            "-C",
            "[KeyExchange] PublicKeyFile = C:/a b/server.pem",
        ];
        assert_eq!(given, want);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_ticket_stays_while_its_game_still_starts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ticket");
        let game = |process| {
            fs::write(&path, "x").unwrap();
            let mut game = Game::running("anna");
            (game.process, game.ticket) = (process, Some(path.clone()));
            game
        };
        let starter = std::process::Command::new("true").spawn().unwrap();
        drop(game(Process::Own(starter)));
        assert!(path.exists(), "the launcher closed before the game was there");
        drop(game(Process::Found(Trace::of("anna", std::process::id()).unwrap())));
        assert!(!path.exists());
    }

    #[test]
    fn a_ticket_is_written_whole_and_an_old_one_swept() {
        let dir = tempfile::tempdir().unwrap();
        let ticket = Ticket(Zeroizing::new("Signature: x\n<authTicket></authTicket>".into()));
        let path = write_ticket(dir.path(), &ticket).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), *ticket.0);
        sweep(dir.path());
        assert!(path.exists(), "a new one stays");
        let old = std::time::SystemTime::now() - LEFT * 2;
        fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        sweep(dir.path());
        assert!(!path.exists());
    }

    #[test]
    fn answers_are_read_and_refusals_told() {
        let ticket = "<authTicket>x</authTicket>\nSignature: y";
        let body =
            serde_json::json!({"name": "Someone", "shown": "Hero", "ticket": ticket, "token": "t"});
        let read = read_answer(200, &body.to_string()).ok().unwrap();
        assert_eq!((read.name.as_str(), read.ticket.0.as_str()), ("Someone", ticket));
        assert_eq!((read.token.unwrap().as_str(), read.shown.as_deref()), ("t", Some("Hero")));
        let told = |status, text| match read_answer(status, text) {
            Err(
                Refused::Told(why)
                | Refused::Ended(why)
                | Refused::Banned(why)
                | Refused::Name(why),
            ) => (true, why),
            Err(Refused::Failed(why) | Refused::Code { why, .. }) => (false, why),
            Ok(_) => panic!("taken"),
        };
        assert_eq!(told(401, "Sign in again."), (true, "Sign in again.".into()));
        assert!(told(403, "").0 && !told(429, "Wait.").0 && !told(503, "down").0);
        assert!(!told(200, "<html>").0 && !told(502, "<html>").0);
        assert!(!told(200, r#"{"name": "x", "ticket": "none"}"#).0);
    }

    #[test]
    fn an_error_is_told_from_an_ordinary_end() {
        let codes = [0xC000_0005_u32 as i32, 0xC000_0409_u32 as i32, 0, 1, -1];
        assert_eq!(codes.map(|code| is_crash(Some(code))), [true, true, false, false, false]);
    }

    #[test]
    fn a_missing_game_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let told = start(dir.path(), dir.path(), &info(None), &signed("a")).err().unwrap();
        assert!(told.contains(EXE));
        fs::write(dir.path().join(EXE), "").unwrap();
        let other = ServerInfo { client: Some("client.exe".into()), ..info(None) };
        let told = start(dir.path(), dir.path(), &other, &signed("a")).err().unwrap();
        assert!(told.contains("client.exe"));
        fs::remove_file(dir.path().join(EXE)).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_game_ends_before_what_started_it() {
        let dir = tempfile::tempdir().unwrap();
        let ticket = dir.path().join("sign-in-1.txt");
        fs::write(&ticket, "ticket").unwrap();
        let sleeps = |seconds: &str| std::process::Command::new("sleep").arg(seconds).spawn();
        let mut game = Game {
            name: "a".into(),
            process: Process::Own(sleeps("20").unwrap()),
            ticket: Some(ticket.clone()),
            // The clock for files is a little behind.
            dumps: Some((
                dir.path().to_owned(),
                std::time::SystemTime::now() - Duration::from_secs(1),
            )),
            since: Instant::now().checked_sub(TICKET_STAYS * 2).unwrap(),
            crashed: false,
        };
        assert!(!game.finds_itself() && game.runs());
        assert!(ticket.exists(), "the game has not read it yet");
        // It takes what it is given as the game does, and waits.
        let mut itself = std::process::Command::new("sh");
        let given = format!("[User] Ticket = {}", for_game(&ticket));
        std::os::unix::process::CommandExt::arg0(&mut itself, "game.exe");
        let itself = itself.args(["-C", "-c", "read _", &given]);
        let mut itself = itself.stdin(std::process::Stdio::piped()).spawn().unwrap();
        while !game.finds_itself() {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(game.id(), itself.id());
        assert!(game.runs() && !game.finds_itself());
        assert!(ticket.exists(), "it has just started");
        fs::write(dir.path().join("game.1.dmp"), "").unwrap();
        itself.kill().unwrap();
        itself.wait().unwrap();
        assert!(!game.runs() && game.crashed, "though its starter still runs");
        assert!(!ticket.exists());
    }

    #[test]
    fn a_game_needs_one_of_its_programs() {
        for exe in [EXE, CLIENTS[0], CLIENTS[1]] {
            let dir = tempfile::tempdir().unwrap();
            assert!(!has_game(dir.path()));
            fs::write(dir.path().join(exe), "").unwrap();
            assert!(has_game(dir.path()), "{exe}");
        }
    }

    #[test]
    fn running_games_are_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut gone = Game::running("b");
        if let Process::Found(trace) = &mut gone.process {
            trace.started -= 60;
        }
        let there = Game::running("a");
        remember(dir.path(), [("s", &there), ("s", &gone)].into_iter());
        let mut found = running(dir.path());
        assert_eq!((found.len(), found[0].0.as_str(), found[0].1.name.as_str()), (1, "s", "a"));
        assert!(found[0].1.runs());
        // As a launcher that knew one server wrote it.
        let text = fs::read_to_string(dir.path().join(GAMES)).unwrap();
        fs::write(dir.path().join(GAMES), text.replace(r#""server":"s","#, "")).unwrap();
        assert_eq!(running(dir.path())[0].0, "");
    }
}
