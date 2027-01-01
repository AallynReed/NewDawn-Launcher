//! The launcher among Windows' installed apps, and its way out on every system: it asks once and removes only what
//! the launcher made.

use std::fs;
use std::io;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::time::Duration;

use rfd::MessageLevel;
#[cfg(windows)]
use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
#[cfg(windows)]
use winreg::RegKey;
#[cfg(windows)]
use winreg::enums::HKEY_CURRENT_USER;

use crate::files::{self, Made, own_in};
#[cfg(target_os = "linux")]
use crate::linux;
use crate::settings::{self, Settings};
#[cfg(windows)]
use crate::{VERSION, pc};
use crate::{apart, faces, install, kept, moving, one, play};

pub const ASKED: &str = "--uninstall";
pub const TITLE: &str = "New Dawn Launcher";

/// Where Windows lists the apps of this user alone, which needs no admin rights.
#[cfg(windows)]
const APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\New Dawn Launcher";
/// Where launchers before 2027.01.02 put it.
#[cfg(windows)]
const APPS_BEFORE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LibreTRV Launcher";

pub fn asked() -> bool {
    std::env::args().skip(1).any(|arg| arg == ASKED)
}

/// Puts the installed launcher, `home`, in Windows' list of apps.
#[cfg(windows)]
pub fn list(home: &Path) -> io::Result<()> {
    list_at(apps(), home)
}

/// The launcher keeps its old entry as long as it is in its old folder.
#[cfg(windows)]
fn apps() -> &'static str {
    if install::is_before(&settings::own_folder()) { APPS_BEFORE } else { APPS }
}

/// Turns what Windows has of the launcher in its old folder to `home`, once: the old entry goes last.
#[cfg(windows)]
pub fn take_over(home: &Path) -> Result<(), String> {
    let old = install::home_in(&settings::own_folders()[1]);
    take_over_at(APPS_BEFORE, &old, home, install::PINNED)
}

#[cfg(windows)]
fn take_over_at(key: &str, old: &Path, home: &Path, places: &str) -> Result<(), String> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if old.exists() || user.open_subkey(key).is_err() {
        return Ok(());
    }
    install::turn_shortcuts(old, home, places)?;
    user.delete_subkey_all(key).map_err(|error| error.to_string())
}

#[cfg(windows)]
fn list_at(key: &str, home: &Path) -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(key)?;
    let exe = home.display().to_string();
    key.set_value("DisplayName", &TITLE)?;
    key.set_value("DisplayVersion", &VERSION)?;
    key.set_value("DisplayIcon", &exe)?;
    key.set_value("Publisher", &"New Dawn")?;
    key.set_value("InstallLocation", &home.parent().unwrap_or(home).display().to_string())?;
    key.set_value("UninstallString", &format!("\"{exe}\" {ASKED}"))?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)
}

/// Tells the player something in a window of its own.
pub fn say(level: MessageLevel, words: &str) {
    #[cfg(windows)]
    MessageDialog::new().set_title(TITLE).set_description(words).set_level(level).show();
    #[cfg(not(windows))]
    linux::say(level, words);
}

/// Asks a question that is answered with yes or no, or, when it `may_stop`, with neither.
fn yes(words: &str, may_stop: bool) -> Option<bool> {
    #[cfg(windows)]
    {
        let buttons = if may_stop { MessageButtons::YesNoCancel } else { MessageButtons::YesNo };
        let dialog = MessageDialog::new().set_title(TITLE).set_level(MessageLevel::Warning);
        match dialog.set_description(words).set_buttons(buttons).show() {
            MessageDialogResult::Yes => Some(true),
            MessageDialogResult::No => Some(false),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    linux::yes(words, may_stop)
}

/// Asks, and removes the launcher.
pub fn run() {
    let own = settings::own_folder();
    // Only the installed one: another copy would remove an install that it is not.
    #[cfg(windows)]
    if !install::is_home() {
        return say(MessageLevel::Info, t!("uninstall.remove_the_launcher_in_windows_settings"));
    }
    let lock = match one::claim(&own, Duration::ZERO) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            return say(MessageLevel::Info, t!("uninstall.the_launcher_is_open_close_it"));
        }
        Err(why) => return say(MessageLevel::Error, &why),
    };
    if !play::running(&own).is_empty() {
        return say(MessageLevel::Info, t!("uninstall.the_game_is_running_close_it"));
    }
    let settings = Settings::load(&own);
    let Some(with_game) = ask(&settings, &own) else { return };
    drop(lock);
    #[cfg(windows)]
    let out = Out { own: &own, key: apps(), links: LINKS, places: install::PLACES };
    #[cfg(not(windows))]
    let out = Out { own: &own };
    match out.remove(&settings, with_game) {
        Ok(None) => {}
        Ok(Some(left)) => say(MessageLevel::Info, &left),
        Err(why) => return say(MessageLevel::Error, &why),
    }
    #[cfg(not(windows))]
    if let Ok(program) = linux::program()
        && program.exists()
    {
        // It may be part of a package, so the player removes it.
        say(
            MessageLevel::Info,
            &t!("uninstall.you_can_delete_the_program", path = program.display()),
        );
    }
    #[cfg(windows)]
    if let Err(error) = out.end(std::process::id()) {
        let exe = install::home_in(&own);
        let why = t!("uninstall.is_still_there_you_can_delete", path = exe.display(), error);
        say(MessageLevel::Error, &why);
    }
}

/// Whether the game goes too; none when nothing goes.
fn ask(settings: &Settings, own: &Path) -> Option<bool> {
    let launcher = t!("uninstall.remove_the_launcher_and_its_saved");
    let games = settings.game_folders(own);
    let what: Vec<String> =
        games.iter().filter_map(|game| what_goes(settings, own, game)).collect();
    if what.is_empty() {
        return (yes(launcher, false) == Some(true)).then_some(false);
    }
    let too = t!("uninstall.should_this_go_too_it_cannot");
    let buttons = t!("uninstall.yes_removes_both_no_keeps_the");
    let words = [launcher, too, &what.join("\n"), buttons].join("\n\n");
    yes(&words, true)
}

/// How the launcher made the game's folder. The one it makes by itself needs no mark.
fn made(settings: &Settings, own: &Path, game: &Path) -> Option<Made> {
    files::made(game).or_else(|| settings.is_default(own, game).then_some(Made::Folder))
}

/// What of the game the launcher may remove, in words; none when that is nothing.
fn what_goes(settings: &Settings, own: &Path, game: &Path) -> Option<String> {
    if !own_in(game).is_dir() || settings::may_hold_game(game).is_err() {
        return None;
    }
    let folder = game.display();
    Some(match made(settings, own, game) {
        Some(_) => t!("uninstall.the_game_and_its_mods_with", folder),
        None => t!("uninstall.the_games_files_in", folder),
    })
}

/// Where Windows keeps which program opens `libretrv:` links, for this user alone.
#[cfg(windows)]
pub const LINKS: &str = r"Software\Classes\libretrv";
#[cfg(windows)]
const OPENS: &str = r"shell\open\command";

#[cfg(windows)]
fn opener(home: &Path) -> String {
    format!("\"{}\" --link \"%1\"", home.display())
}

/// Ends that the launcher `home` opens the links of `class`, unless another program has them.
#[cfg(windows)]
pub fn end_links(class: &str, home: &Path) -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let opens = user.open_subkey(format!(r"{class}\{OPENS}"));
    let opens = opens.and_then(|key| key.get_value::<String, _>(""));
    if opens.is_ok_and(|opens| opens == opener(home)) {
        return user.delete_subkey_all(class);
    }
    Ok(())
}

/// Without a keyring nothing was kept, which is no reason to stay.
fn forget(server: &str, name: &str) -> Result<(), String> {
    let done = kept::forget(server, name);
    if cfg!(windows) { done } else { Ok(()) }
}

/// What is removed besides the game.
struct Out<'a> {
    own: &'a Path,
    #[cfg(windows)]
    key: &'a str,
    #[cfg(windows)]
    links: &'a str,
    #[cfg(windows)]
    places: &'a str,
}

impl Out<'_> {
    /// Removes everything but the running program. Tells what stayed, if something did. The game
    /// goes first: when it cannot, the launcher is still there to try again.
    fn remove(&self, settings: &Settings, with_game: bool) -> Result<Option<String>, String> {
        let own = self.own;
        let mut left = Vec::new();
        for game in settings.game_folders(own).into_iter().filter(|_| with_game) {
            if what_goes(settings, own, &game).is_none() {
                continue;
            }
            let made = made(settings, own, &game);
            let all = remove_game(&game, made).map_err(|error| {
                t!("uninstall.the_game_in_could_not_be", folder = game.display(), error)
            })?;
            if !all {
                let folder = game.display();
                left.push(t!("uninstall.what_the_launcher_did_not_put", folder));
            }
        }
        let left = (!left.is_empty()).then(|| left.join("\n"));
        for account in &settings.accounts {
            forget(&account.server, &account.name)?;
            forget(&account.server, "")?;
        }
        crate::network::forget_all(settings);
        for server in settings.server.iter().chain(settings.added.iter().map(|one| &one.address)) {
            forget(server, "")?;
        }
        #[cfg(windows)]
        install::remove_shortcuts(&install::home_in(own), self.places)?;
        #[cfg(windows)]
        end_links(self.links, &install::home_in(own))
            .map_err(|error| t!("uninstall.links_could_not_be_removed", error))?;
        // Its entry is known by the program, which goes next.
        #[cfg(not(windows))]
        linux::unlist(own).map_err(|error| t!("install.the_menu_still_has_the_launcher", error))?;
        for file in own_files(own) {
            fs::remove_file(&file).map_err(|error| {
                t!("uninstall.could_not_be_removed", path = file.display(), error)
            })?;
        }
        faces::remove_folder(own);
        #[cfg(not(windows))]
        {
            if with_game {
                let prefix = own.join(linux::PREFIX);
                apart::unlink(&prefix).map_err(|error| {
                    t!("uninstall.could_not_be_removed", path = prefix.display(), error)
                })?;
            }
            let _ = fs::remove_dir(own);
            Ok(left)
        }
        #[cfg(windows)]
        match RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(self.key) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(t!("uninstall.windows_list_of_apps_could_not", error))
            }
            _ => Ok(left),
        }
    }

    #[cfg(windows)]
    /// Removes the program once the process `id` has ended, and its folder if that is then empty.
    fn end(&self, id: u32) -> io::Result<()> {
        let script = "Wait-Process -Id $env:TRV_ID -Timeout 60 -ErrorAction SilentlyContinue
foreach ($try in 1..40) {
  Remove-Item -LiteralPath $env:TRV_EXE -Force -ErrorAction SilentlyContinue
  if (-not (Test-Path -LiteralPath $env:TRV_EXE)) { break }
  Start-Sleep -Milliseconds 250
}
try { [IO.Directory]::Delete($env:TRV_OWN) } catch { }";
        Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("TRV_ID", id.to_string())
            .env("TRV_EXE", install::home_in(self.own))
            .env("TRV_OWN", self.own)
            // A folder that a process is in cannot be removed.
            .current_dir(std::env::temp_dir())
            .creation_flags(pc::CREATE_NO_WINDOW)
            .spawn()
            .map(drop)
    }
}

/// The launcher's files in its own folder, by the names it gives them, without the program.
fn own_files(own: &Path) -> Vec<PathBuf> {
    let known = [
        "launcher.json",
        "launcher.before.json",
        "launcher.new.json",
        "launcher.damaged.json",
        "launcher.lock",
        "launcher.log",
        "launcher.before.log",
        "show",
        "link",
        "link.new",
        "games.json",
        "server.pem",
        settings::SERVER_FILE,
        install::VERSION_FILE,
    ];
    // Here a program can go while it runs.
    #[cfg(not(windows))]
    let known = [&known[..], &linux::FILES, &[install::NAME]].concat();
    let programs = [install::NAME, install::BEFORE].map(|name| {
        let stem = name.strip_suffix(".exe").unwrap_or(name);
        format!("{stem}.")
    });
    // The program that runs cannot go yet.
    let program = install::home_in(own);
    let ours = |name: &str| {
        let ticket = name.starts_with("sign-in-") && name.ends_with(".txt");
        let key = name.starts_with("server-") && name.ends_with(".pem");
        let end = programs.iter().find_map(|program| name.strip_prefix(program.as_str()));
        let old = end.is_some_and(|end| {
            let number = end.strip_prefix("old").or_else(|| end.strip_prefix("new"));
            number.is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
        });
        let left = name == install::BEFORE && !program.ends_with(name);
        known.contains(&name) || ticket || key || old || left
    };
    let inside = fs::read_dir(own).into_iter().flatten().flatten();
    let files = inside.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
    let files = files.filter(|entry| entry.file_name().to_str().is_some_and(ours));
    files.map(|entry| entry.path()).chain(faces::files(own)).collect()
}

/// Removes the game in `folder`. False when something is left there that is not the launcher's.
fn remove_game(folder: &Path, made: Option<Made>) -> io::Result<bool> {
    match made {
        Some(made) => {
            moving::clear(folder)?;
            if made == Made::Folder {
                fs::remove_dir(folder)?;
            }
            Ok(true)
        }
        None => {
            apart::remove_all(folder)?;
            for (path, sha256) in files::fetched(folder) {
                files::remove_fetched(folder, &path, &sha256)?;
            }
            apart::unlink(&own_in(folder))?;
            Ok(fs::read_dir(folder)?.next().is_none())
        }
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use crate::network::tests::ALONE;

    #[test]
    fn it_removes_what_is_the_launchers() {
        let _alone = ALONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let all = tempfile::tempdir().unwrap();
        let own = all.path().join("own");
        let put = |path: &str| {
            let path = own.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        };
        let settings = Settings::default();
        settings.save(&own).unwrap();
        for path in
            ["launcher.log", "game.log", "sign-in-12.txt", "notes.txt", "Game/a", "prefix/b"]
        {
            put(path);
        }
        for path in [
            install::NAME,
            install::BEFORE,
            "LibreTRV-Launcher.old0",
            "version.txt",
            "faces/0a.png",
        ] {
            put(path);
        }
        put("Game/.newdawn/list.json");
        let out = Out { own: &own };
        let names = || {
            let inside = fs::read_dir(&own).unwrap().flatten();
            let mut names: Vec<_> =
                inside.map(|entry| entry.file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        assert_eq!(out.remove(&settings, false), Ok(None));
        assert_eq!(names(), ["Game", "notes.txt", "prefix"]);
        assert_eq!(out.remove(&settings, true), Ok(None));
        assert_eq!(names(), ["notes.txt"], "the player's own file stays");
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::network::tests::ALONE;

    /// A key of the tests' own, which goes at the end.
    struct Key(String);

    impl Key {
        fn new(name: &str) -> Self {
            Self(format!(r"Software\LibreTRV Launcher tests\{name} {}", std::process::id()))
        }

        fn open(&self) -> io::Result<RegKey> {
            RegKey::predef(HKEY_CURRENT_USER).open_subkey(&self.0)
        }
    }

    impl Drop for Key {
        fn drop(&mut self) {
            let user = RegKey::predef(HKEY_CURRENT_USER);
            let _ = user.delete_subkey_all(&self.0);
            // The one above goes with the last test: it is not removed while it has others.
            let _ = user.delete_subkey(r"Software\LibreTRV Launcher tests");
        }
    }

    fn put(folder: &Path, path: &str, text: &str) {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn names(folder: &Path) -> Vec<String> {
        let inside = fs::read_dir(folder).unwrap().flatten();
        let mut names: Vec<_> =
            inside.map(|entry| entry.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn windows_lists_the_launcher() {
        let key = Key::new("list");
        list_at(&key.0, Path::new(r"C:\A b\NewDawn-Launcher.exe")).unwrap();
        let read = |name| key.open().unwrap().get_value::<String, _>(name).unwrap();
        assert_eq!(read("UninstallString"), r#""C:\A b\NewDawn-Launcher.exe" --uninstall"#);
        assert_eq!(
            (read("DisplayVersion").as_str(), read("InstallLocation").as_str()),
            (VERSION, r"C:\A b")
        );
    }

    /// An install in `all/own`, its game in `game`, with one account signed in.
    fn installed(all: &Path, game: Option<PathBuf>, key: &Key) -> (PathBuf, Settings) {
        let own = all.join("own");
        let server = format!("https://test-out-{}-{}.invalid", std::process::id(), key.0.len());
        let mut settings = Settings { folder: game, ..Settings::default() };
        settings.add_account(&server, "anna");
        settings.save(&own).unwrap();
        kept::save(&server, "anna", "token").unwrap();
        for name in ["launcher.log", "launcher.lock", "sign-in-12.txt", "version.txt"] {
            put(&own, name, "x");
        }
        for end in ["exe", "old0", "new77"] {
            put(&own, &format!("NewDawn-Launcher.{end}"), "x");
            put(&own, &format!("LibreTRV-Launcher.{end}"), "x");
        }
        list_at(&key.0, &own.join(install::NAME)).unwrap();
        (own, settings)
    }

    #[test]
    fn it_removes_what_is_the_launchers() {
        let _alone = ALONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let all = tempfile::tempdir().unwrap();
        let key = Key::new("remove");
        let places = all.path().join("Desktop");
        fs::create_dir(&places).unwrap();
        let (own, mut settings) = installed(all.path(), None, &key);
        settings.open_server("https://second.example.org");
        put(&own, "notes.txt", "the player's");
        put(&own, "faces/0a.png", "a picture");
        put(&own, "server-0123456789abcdef.pem", "key");
        put(&own, "Game second.example.org/.newdawn/list.json", "{}");
        put(&own, "Game/.newdawn/list.json", "{}");
        put(&own, "Game/Trove_x64.exe", "game");
        let exe = own.join(install::NAME);
        let places = places.display().to_string();
        install::shortcuts(&exe, &places);
        assert_eq!(names(Path::new(&places)), ["New Dawn Launcher.lnk"]);

        let links = Key::new("links");
        let opened_by = |exe: &Path| {
            let class = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&links.0).unwrap().0;
            class.create_subkey(OPENS).unwrap().0.set_value("", &opener(exe)).unwrap();
        };
        put(&own, "link", "libretrv:pack/amy/hat");
        opened_by(&exe);

        let out = Out { own: &own, key: &key.0, links: &links.0, places: &places };
        assert_eq!(out.remove(&settings, false), Ok(None));
        let games = ["Game", "Game second.example.org"];
        assert_eq!(names(&own), [&games[..], &["NewDawn-Launcher.exe", "notes.txt"]].concat());
        assert!(names(Path::new(&places)).is_empty());
        assert!(key.open().is_err() && links.open().is_err());
        assert!(own.join("Game/Trove_x64.exe").exists());
        let account = &settings.accounts[0];
        assert!(kept::load(&account.server, &account.name).is_none());

        opened_by(Path::new(r"C:\other.exe"));
        assert_eq!(out.remove(&settings, true), Ok(None));
        assert_eq!(names(&own), ["NewDawn-Launcher.exe", "notes.txt"]);
        assert!(links.open().is_ok(), "another program has the links now");
    }

    #[test]
    fn the_shortcut_loses_its_old_name() {
        let all = tempfile::tempdir().unwrap();
        let places = all.path().display().to_string();
        let old = all.path().join("LibreTRV Launcher.lnk");
        let exe = all.path().join(install::NAME);
        for (to, left) in [(&exe, 1), (&all.path().join("other.exe"), 2)] {
            install::shortcuts(to, &places);
            fs::rename(all.path().join("New Dawn Launcher.lnk"), &old).unwrap();
            install::shortcuts(&exe, &places);
            assert_eq!(names(all.path()).len(), left);
        }
        assert!(old.exists(), "it opens another program");
        install::remove_shortcuts(&exe, &places).unwrap();
        install::rename_shortcuts(&exe, &places);
        assert_eq!(names(all.path()), ["LibreTRV Launcher.lnk"], "still another program's");
        install::rename_shortcuts(&all.path().join("other.exe"), &places);
        assert_eq!(names(all.path()), ["New Dawn Launcher.lnk"]);
        fs::remove_file(all.path().join("New Dawn Launcher.lnk")).unwrap();
        install::rename_shortcuts(&exe, &places);
        assert!(names(all.path()).is_empty(), "the player removed it");
    }

    #[test]
    fn what_windows_has_of_the_old_launcher_leads_to_the_new_one() {
        let all = tempfile::tempdir().unwrap();
        let places = all.path().join("Desktop");
        fs::create_dir(&places).unwrap();
        let key = Key::new("before");
        let old = all.path().join("LibreTRV").join(install::BEFORE);
        let home = all.path().join("NewDawn").join(install::NAME);
        let shown = places.display().to_string();
        put(&all.path().join("NewDawn"), install::NAME, "x");
        list_at(&key.0, &old).unwrap();
        install::shortcuts(&old, &shown);
        let (own, other) = (places.join("New Dawn Launcher.lnk"), places.join("Play.lnk"));
        fs::rename(&own, &other).unwrap();
        install::shortcuts(&all.path().join("other.exe"), &shown);
        take_over_at(&key.0, &old, &home, &shown).unwrap();
        assert!(key.open().is_err());
        // What leads to the new one goes with it, and only that.
        fs::rename(&own, places.join("x")).unwrap();
        fs::rename(&other, &own).unwrap();
        install::remove_shortcuts(&home, &shown).unwrap();
        assert_eq!(names(&places), ["x"]);
    }

    #[test]
    fn a_shortcut_to_something_else_stays() {
        let all = tempfile::tempdir().unwrap();
        let places = all.path().display().to_string();
        install::shortcuts(&all.path().join("other.exe"), &places);
        install::remove_shortcuts(&all.path().join(install::NAME), &places).unwrap();
        assert_eq!(names(all.path()), ["New Dawn Launcher.lnk"]);
    }

    #[test]
    fn folders_that_the_launcher_did_not_make_stay() {
        let _alone = ALONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let all = tempfile::tempdir().unwrap();
        let key = Key::new("stay");
        let folder = all.path().join("Mine");
        let (own, settings) = installed(all.path(), Some(folder.clone()), &key);
        let links = Key::new("stay links");
        let out = Out { own: &own, key: &key.0, links: &links.0, places: "" };

        // A game that was there first.
        put(&folder, "Trove_x64.exe", "theirs");
        assert_eq!(what_goes(&settings, &own, &folder), None);
        put(&folder, ".newdawn/found", "");
        assert_eq!(what_goes(&settings, &own, &folder), None);
        assert_eq!(out.remove(&settings, true), Ok(None));
        assert!(folder.join("Trove_x64.exe").exists());

        // A folder with things of the player's, and the launcher's game among them.
        fs::remove_file(folder.join(".newdawn/found")).unwrap();
        put(&folder, "photos/a.png", "theirs");
        put(&folder, "ui/a.swf", "changed");
        put(&folder, "mods/x.tmod", "mod");
        let game = files::hash_of(&folder.join("Trove_x64.exe")).unwrap();
        let other = "0".repeat(64);
        let fetched = format!(r#"{{"Trove_x64.exe": "{game}", "ui/a.swf": "{other}"}}"#);
        put(&folder, ".newdawn/fetched.json", &fetched);
        apart::prepare(&folder, "anna").unwrap();
        assert!(what_goes(&settings, &own, &folder).unwrap().contains("The game's files"));
        assert!(out.remove(&settings, true).unwrap().unwrap().contains("is still there"));
        assert_eq!(names(&folder), ["mods", "photos", "ui"]);
        assert!(folder.join("photos/a.png").exists() && folder.join("ui/a.swf").exists());

        // An empty folder of the player's, which the launcher filled.
        for name in names(&folder) {
            fs::remove_dir_all(folder.join(name)).unwrap();
        }
        files::write_made(&folder, Made::Inside).unwrap();
        put(&folder, "Trove_x64.exe", "game");
        assert_eq!(out.remove(&settings, true), Ok(None));
        assert!(names(&folder).is_empty());
    }

    #[test]
    fn the_program_goes_once_it_has_ended() {
        let all = tempfile::tempdir().unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        for stays in [false, true] {
            let own = all.path().join(format!("own {stays}"));
            fs::create_dir(&own).unwrap();
            let exe = own.join(install::NAME);
            fs::copy(Path::new(&system).join("System32/ping.exe"), &exe).unwrap();
            if stays {
                put(&own, "Game/a", "a");
            }
            let mut runs = Command::new(&exe)
                .args(["-n", "3", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .creation_flags(pc::CREATE_NO_WINDOW)
                .spawn()
                .unwrap();
            let out = Out { own: &own, key: "", links: "", places: "" };
            out.end(runs.id()).unwrap();
            runs.wait().unwrap();
            let since = Instant::now();
            while (exe.exists() || (!stays && own.exists())) && since.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(!exe.exists());
            assert_eq!(own.join("Game/a").exists(), stays);
            assert_eq!(own.exists(), stays);
        }
    }
}
