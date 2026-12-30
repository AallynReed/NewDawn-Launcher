//! The status that Discord shows while a game runs, over the pipe that Discord has on this PC,
//! which on Linux is a socket.

#[cfg(windows)]
use std::fs::{File as Stream, OpenOptions};
use std::io::{self, Read, Write};
#[cfg(not(windows))]
use std::net::{Ipv4Addr, Shutdown, TcpListener};
#[cfg(not(windows))]
use std::os::unix::net::UnixStream as Stream;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use serde_json::{Value, json};

/// Discord's pipes, with a number from 0 to 9 after it.
#[cfg(all(windows, not(test)))]
fn pipes() -> Vec<String> {
    vec![r"\\.\pipe\discord-ipc-".into()]
}

/// The same for the sockets, of which a Discord from Flatpak or Snap has its own.
#[cfg(not(any(windows, test)))]
fn pipes() -> Vec<String> {
    let at = ["XDG_RUNTIME_DIR", "TMPDIR"].iter().find_map(std::env::var_os);
    let at = at.map_or_else(|| "/tmp".into(), std::path::PathBuf::from);
    let inside = ["", "app/com.discordapp.Discord", "snap.discord"];
    inside.map(|inside| at.join(inside).join("discord-ipc-").display().to_string()).into()
}

/// Never the real ones.
#[cfg(test)]
fn pipes() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
fn connect(pipe: &str) -> io::Result<Stream> {
    OpenOptions::new().read(true).write(true).open(pipe)
}

#[cfg(not(windows))]
fn connect(pipe: &str) -> io::Result<Stream> {
    Stream::connect(pipe)
}

/// Where the games reach Discord, since programs under Proton can't open its socket: what they say
/// at this address goes on to it. The next launcher takes the same one, for a game that still runs.
#[cfg(not(windows))]
pub fn address() -> Option<&'static str> {
    static ADDRESS: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let open = || {
        let at = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port));
        let here = at(if cfg!(test) { 0 } else { PORT }).or_else(|_| at(0)).ok()?;
        let address = here.local_addr().ok()?.to_string();
        std::thread::spawn(move || pass_on(&here, &pipes()));
        Some(address)
    };
    ADDRESS.get_or_init(open).as_deref()
}

#[cfg(not(windows))]
const PORT: u16 = 47631;

/// Lets each game that comes to `here` speak with Discord. Without one the game is sent away, and
/// comes again later.
#[cfg(not(windows))]
fn pass_on(here: &TcpListener, pipes: &[String]) {
    for game in here.incoming() {
        let Ok(game) = game else {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        let mut all = pipes.iter().flat_map(|pipe| (0..10).map(move |n| format!("{pipe}{n}")));
        let Some(discord) = all.find_map(|pipe| connect(&pipe).ok()) else { continue };
        let (Ok(mut from), Ok(mut to)) = (game.try_clone(), discord.try_clone()) else { continue };
        std::thread::spawn(move || {
            let _ = io::copy(&mut from, &mut to);
            let _ = to.shutdown(Shutdown::Both);
        });
        let (mut from, mut to) = (discord, game);
        std::thread::spawn(move || {
            let _ = io::copy(&mut from, &mut to);
            let _ = to.shutdown(Shutdown::Both);
        });
    }
}

/// How often it is told again, or looked for when it is not there.
const AGAIN: Duration = Duration::from_secs(15);
const ANSWER_MAX: u32 = 64 * 1024;

const HELLO: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// The application id that the status is shown for.
    pub app: String,
    pub server: String,
}

/// Whether `app` is an application id of Discord's.
pub fn is_app(app: &str) -> bool {
    (15..=20).contains(&app.len()) && app.bytes().all(|byte| byte.is_ascii_digit())
}

/// Tells Discord from a thread of its own, which starts with the first status.
#[derive(Default)]
pub struct Discord {
    now: Option<Status>,
    say: Option<Sender<Option<Status>>>,
}

impl Discord {
    pub fn show(&mut self, status: Option<Status>) {
        if status == self.now {
            return;
        }
        self.now.clone_from(&status);
        let say = self.say.get_or_insert_with(|| {
            let (say, hear) = mpsc::channel();
            std::thread::spawn(move || run(&hear, &pipes(), AGAIN));
            say
        });
        let _ = say.send(status);
    }

    #[cfg(test)]
    pub fn now(&self) -> Option<&Status> {
        self.now.as_ref()
    }
}

/// Keeps Discord showing the last status heard, until the launcher ends.
fn run(hear: &Receiver<Option<Status>>, pipes: &[String], again: Duration) {
    let mut wanted: Option<Status> = None;
    let mut open: Option<(String, Pipe)> = None;
    loop {
        match &wanted {
            Some(status) => {
                if open.as_ref().is_some_and(|(app, _)| *app != status.app) {
                    open = None;
                }
                if open.is_none() {
                    open = Pipe::find(pipes, &status.app).map(|pipe| (status.app.clone(), pipe));
                }
                if let Some((_, pipe)) = &mut open
                    && pipe.show(Some(&status.server)).is_err()
                {
                    open = None;
                }
            }
            None => {
                if let Some((_, mut pipe)) = open.take() {
                    let _ = pipe.show(None);
                }
            }
        }
        let next = match wanted {
            Some(_) => hear.recv_timeout(again),
            None => hear.recv().map_err(RecvTimeoutError::from),
        };
        match next {
            Ok(status) => wanted = status,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// An open pipe. Each thing said is answered before the next is.
struct Pipe {
    file: Stream,
    said: u64,
}

impl Pipe {
    /// The first of the pipes that answers.
    fn find(pipes: &[String], app: &str) -> Option<Self> {
        let all = pipes.iter().flat_map(|pipe| (0..10).map(move |n| format!("{pipe}{n}")));
        all.into_iter().find_map(|pipe| {
            let mut pipe = Self { file: connect(&pipe).ok()?, said: 0 };
            pipe.write(HELLO, &json!({ "v": 1, "client_id": app })).ok()?;
            pipe.answer().ok()?;
            Some(pipe)
        })
    }

    fn show(&mut self, server: Option<&str>) -> io::Result<()> {
        self.said += 1;
        let activity = server.map(|server| {
            let words: String = t!("discord.playing_on", server).chars().take(128).collect();
            json!({ "details": words })
        });
        let args = json!({ "pid": std::process::id(), "activity": activity });
        let nonce = self.said.to_string();
        self.write(FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce }))?;
        while self.answer()?["nonce"] != nonce.as_str() {}
        Ok(())
    }

    fn write(&mut self, kind: u32, body: &Value) -> io::Result<()> {
        let body = body.to_string();
        let mut frame = kind.to_le_bytes().to_vec();
        frame.extend((body.len() as u32).to_le_bytes());
        frame.extend(body.as_bytes());
        self.file.write_all(&frame)
    }

    fn answer(&mut self) -> io::Result<Value> {
        loop {
            let mut head = [0; 8];
            self.file.read_exact(&mut head)?;
            let [a, b, c, d, long @ ..] = head;
            let (kind, long) = (u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes(long));
            if long > ANSWER_MAX {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut body = vec![0; long as usize];
            self.file.read_exact(&mut body)?;
            let body: Value = serde_json::from_slice(&body)?;
            match kind {
                FRAME => return Ok(body),
                PING => self.write(PONG, &body)?,
                CLOSE => return Err(io::ErrorKind::ConnectionAborted.into()),
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use std::io::{BufRead, BufReader};
    #[cfg(windows)]
    use std::process::{Child, Command, Stdio};

    use super::*;

    /// A pipe that answers as Discord does, asks for a pong before it takes a status, and writes
    /// down what it hears.
    #[cfg(windows)]
    const STAND_IN: &str = r#"
$ErrorActionPreference = 'Stop'
$pipe = New-Object IO.Pipes.NamedPipeServerStream($env:TRV_PIPE, 'InOut', 1)
[Console]::Out.WriteLine('ready')
$pipe.WaitForConnection()
$from = New-Object IO.BinaryReader($pipe)
$to = New-Object IO.BinaryWriter($pipe)
function Hear {
  $kind = $from.ReadUInt32()
  $body = [Text.Encoding]::UTF8.GetString($from.ReadBytes($from.ReadUInt32()))
  [Console]::Out.WriteLine("$kind $body")
  $body
}
function Say($kind, $body) {
  $bytes = [Text.Encoding]::UTF8.GetBytes($body)
  $to.Write([uint32]$kind); $to.Write([uint32]$bytes.Length); $to.Write($bytes); $to.Flush()
}
try {
  Hear | Out-Null
  Say 1 '{"cmd":"DISPATCH","evt":"READY","nonce":null}'
  while ($true) {
    $asked = Hear | ConvertFrom-Json
    Say 3 '{"ping":1}'
    Hear | Out-Null
    Say 1 ('{"cmd":"SET_ACTIVITY","nonce":"' + $asked.nonce + '"}')
  }
} catch [IO.EndOfStreamException] { [Console]::Out.WriteLine('closed') }
"#;

    #[cfg(windows)]
    struct StandIn {
        child: Child,
        said: std::io::Lines<BufReader<std::process::ChildStdout>>,
    }

    #[cfg(windows)]
    impl StandIn {
        fn new(pipe: &str) -> Self {
            let mut child = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", STAND_IN])
                .env("TRV_PIPE", pipe.trim_start_matches(r"\\.\pipe\"))
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let said = BufReader::new(child.stdout.take().unwrap()).lines();
            let mut new = Self { child, said };
            assert_eq!(new.next(), "ready");
            new
        }

        fn next(&mut self) -> String {
            self.said.next().unwrap().unwrap()
        }
    }

    impl StandIn {
        fn heard(&mut self) -> (u32, Value) {
            let line = self.next();
            let (kind, body) = line.split_once(' ').unwrap();
            (kind.parse().unwrap(), serde_json::from_str(body).unwrap())
        }
    }

    #[cfg(windows)]
    impl Drop for StandIn {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[cfg(windows)]
    fn place(name: &str) -> String {
        format!(r"\\.\pipe\libretrv-test-{name}{}-", std::process::id())
    }

    #[cfg(not(windows))]
    fn place(name: &str) -> String {
        let name = format!("libretrv-test-{name}{}-", std::process::id());
        std::env::temp_dir().join(name).display().to_string()
    }

    /// The same as a socket.
    #[cfg(not(windows))]
    struct StandIn {
        path: String,
        said: mpsc::Receiver<String>,
        open: std::sync::Arc<std::sync::Mutex<Option<Stream>>>,
    }

    #[cfg(not(windows))]
    impl StandIn {
        fn new(path: &str) -> Self {
            let _ = std::fs::remove_file(path);
            let listens = std::os::unix::net::UnixListener::bind(path).unwrap();
            let (say, said) = mpsc::channel();
            let open = std::sync::Arc::new(std::sync::Mutex::new(None));
            let keep = open.clone();
            std::thread::spawn(move || {
                let (stream, _) = listens.accept().unwrap();
                *keep.lock().unwrap() = stream.try_clone().ok();
                if Self::answer(stream, &say).is_err() {
                    let _ = say.send("closed".into());
                }
            });
            Self { path: path.to_owned(), said, open }
        }

        fn answer(mut stream: Stream, said: &mpsc::Sender<String>) -> io::Result<()> {
            fn hear(stream: &mut Stream, said: &mpsc::Sender<String>) -> io::Result<Value> {
                let mut head = [[0; 4]; 2];
                stream.read_exact(head.as_flattened_mut())?;
                let [kind, long] = head.map(u32::from_le_bytes);
                let mut body = vec![0; long as usize];
                stream.read_exact(&mut body)?;
                let _ = said.send(format!("{kind} {}", String::from_utf8_lossy(&body)));
                Ok(serde_json::from_slice(&body)?)
            }
            fn say(stream: &mut Stream, kind: u32, body: &Value) -> io::Result<()> {
                let body = body.to_string();
                stream.write_all(&kind.to_le_bytes())?;
                stream.write_all(&(body.len() as u32).to_le_bytes())?;
                stream.write_all(body.as_bytes())
            }
            hear(&mut stream, said)?;
            say(&mut stream, FRAME, &json!({ "evt": "READY", "nonce": null }))?;
            loop {
                let asked = hear(&mut stream, said)?;
                say(&mut stream, PING, &json!({ "ping": 1 }))?;
                hear(&mut stream, said)?;
                say(&mut stream, FRAME, &json!({ "nonce": asked["nonce"] }))?;
            }
        }

        fn next(&mut self) -> String {
            self.said.recv_timeout(Duration::from_secs(10)).unwrap()
        }
    }

    #[cfg(not(windows))]
    impl Drop for StandIn {
        fn drop(&mut self) {
            if let Some(open) = self.open.lock().unwrap().take() {
                let _ = open.shutdown(std::net::Shutdown::Both);
            }
            let _ = std::fs::remove_file(&self.path);
        }
    }

    #[test]
    fn the_status_is_shown_and_taken_away() {
        let pipe = place("");
        let mut there = StandIn::new(&format!("{pipe}3"));
        let (say, hear) = mpsc::channel();
        let run = std::thread::spawn({
            let pipe = pipe.clone();
            move || run(&hear, &[pipe], Duration::from_millis(200))
        });
        let app = "123456789012345678".to_owned();
        say.send(Some(Status { app: app.clone(), server: "Example".into() })).unwrap();
        assert_eq!(there.heard(), (HELLO, json!({ "v": 1, "client_id": app })));
        let (kind, asked) = there.heard();
        assert_eq!((kind, &asked["cmd"]), (FRAME, &json!("SET_ACTIVITY")));
        let activity = json!({ "details": "Playing on Example" });
        let args = json!({ "pid": std::process::id(), "activity": activity });
        assert_eq!(asked["args"], args, "nothing else is told");
        assert_eq!(there.heard(), (PONG, json!({ "ping": 1 })));
        let (_, again) = there.heard();
        assert_eq!(again["args"], args, "it is told again");
        say.send(None).unwrap();
        loop {
            let (kind, asked) = there.heard();
            if kind == FRAME && asked["args"]["activity"].is_null() {
                break;
            }
        }
        assert_eq!(there.heard().0, PONG);
        assert_eq!(there.next(), "closed");
        drop(say);
        run.join().unwrap();
    }

    #[test]
    fn it_waits_for_a_discord_that_starts_later() {
        let pipe = place("later-");
        let (say, hear) = mpsc::channel();
        say.send(Some(Status { app: "1".repeat(18), server: "A".into() })).unwrap();
        let run = std::thread::spawn({
            let pipe = pipe.clone();
            move || run(&hear, &[pipe], Duration::from_millis(50))
        });
        std::thread::sleep(Duration::from_millis(200));
        let mut there = StandIn::new(&format!("{pipe}0"));
        assert_eq!(there.heard().0, HELLO);
        drop(there);
        drop(say);
        run.join().unwrap();
    }

    #[cfg(not(windows))]
    #[test]
    fn a_game_speaks_with_discord_through_the_launcher() {
        let pipe = place("passed-");
        let here = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = here.local_addr().unwrap();
        std::thread::spawn({
            let pipe = pipe.clone();
            move || pass_on(&here, &[pipe])
        });
        let reach = || {
            let game = std::net::TcpStream::connect(address).unwrap();
            game.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            game
        };
        assert_eq!(reach().read(&mut [0]).unwrap(), 0, "no Discord is there yet");

        let mut there = StandIn::new(&format!("{pipe}0"));
        let mut game = reach();
        let body = r#"{"v":1}"#;
        game.write_all(&[0, 0, 0, 0, body.len() as u8, 0, 0, 0]).unwrap();
        game.write_all(body.as_bytes()).unwrap();
        assert_eq!(there.heard(), (HELLO, json!({ "v": 1 })));
        let mut head = [0; 8];
        game.read_exact(&mut head).unwrap();
        assert_eq!(head[0], FRAME as u8);
        let mut said = vec![0; head[4].into()];
        game.read_exact(&mut said).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&said).unwrap()["evt"], "READY");
        drop(game);
        assert_eq!(there.next(), "closed", "Discord hears that the game has ended");
    }

    #[test]
    fn an_application_id_is_a_number() {
        assert!(is_app("123456789012345678"));
        for bad in ["", "123", "12345678901234567x", "1234567890123456789012"] {
            assert!(!is_app(bad), "{bad}");
        }
    }
}
