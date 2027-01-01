//! The Linux side: how the Windows game is started, where its own Windows folders are, and what the
//! launcher asks of the desktop.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

use crate::uninstall::{ASKED, TITLE};
use crate::{VERSION, install, log, settings};

/// The Windows that the game sees, in the launcher's own folder.
pub const PREFIX: &str = "prefix";
/// What Proton or Wine said about the game that started last.
pub const GAME_LOG: &str = "game.log";
/// The version and place of the launcher that is in the menu.
const LISTED: &str = "menu.txt";
const ICON: &str = "icon.png";
const ENTRY: &str = "newdawn-launcher.desktop";
/// The name of the window, by which a desktop finds its entry in the menu.
pub const APP: &str = "newdawn-launcher";

/// What the game runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Runner {
    /// `umu-run`, with the folder of a Proton. Without one it fetches its own.
    Umu(PathBuf, Option<PathBuf>),
    Wine(PathBuf),
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|folder| folder.join(name)).find(|file| is_program(file))
}

fn is_program(file: &Path) -> bool {
    fs::metadata(file).is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
}

fn runner() -> Option<Runner> {
    let umu = on_path("umu-run").map(|umu| {
        // One that the player names reaches umu-run by itself.
        let named = std::env::var_os("PROTONPATH").is_some_and(|path| !path.is_empty());
        Runner::Umu(umu, if named { None } else { proton(&steams()) })
    });
    umu.or_else(|| on_path("wine").map(Runner::Wine))
}

/// Where Steam may be.
fn steams() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else { return Vec::new() };
    [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"]
        .map(|at| home.join(at))
        .into()
}

/// The newest Proton that Steam has installed: Experimental, or else the highest number.
fn proton(steams: &[PathBuf]) -> Option<PathBuf> {
    let newest = |name: &str| {
        let which = name.strip_prefix("Proton ")?.trim_start_matches("- ");
        if which == "Experimental" {
            return Some((u32::MAX, 0));
        }
        let number = which.split(' ').next()?;
        let (major, minor) = number.split_once('.').unwrap_or((number, "0"));
        Some((major.parse().ok()?, minor.parse().ok()?))
    };
    let all = steams.iter().flat_map(|steam| fs::read_dir(steam.join("steamapps/common")));
    let all = all.flatten().flatten().map(|entry| entry.path());
    let all = all.filter(|folder| is_program(&folder.join("proton")));
    let known = all.filter_map(|folder| Some((newest(folder.file_name()?.to_str()?)?, folder)));
    known.max_by_key(|(number, _)| *number).map(|(_, folder)| folder)
}

/// A command that runs the Windows program `exe`; none without anything to run it in.
pub fn windows(exe: &Path, own: &Path) -> io::Result<Option<Command>> {
    // A test starts no game: any program does that ends. An empty file is none.
    if cfg!(test) {
        if fs::metadata(exe)?.len() == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        return Ok(Some(Command::new("true")));
    }
    let Some(runner) = runner() else { return Ok(None) };
    let prefix = own.join(PREFIX);
    fs::create_dir_all(&prefix)?;
    let mut command = command(&runner, exe, &prefix);
    let said = File::create(own.join(GAME_LOG))?;
    command.stdin(Stdio::null()).stdout(said.try_clone()?).stderr(said);
    Ok(Some(command))
}

fn command(runner: &Runner, exe: &Path, prefix: &Path) -> Command {
    let mut command = match runner {
        Runner::Umu(umu, proton) => {
            let mut command = Command::new(umu);
            // The usual way waits until every other program in the prefix has ended, and so holds
            // back the game of a second account.
            command.env("PROTON_VERB", "run").env("GAMEID", "umu-newdawn");
            command.envs(proton.iter().map(|proton| ("PROTONPATH", proton)));
            command
        }
        Runner::Wine(wine) => Command::new(wine),
    };
    command.env("WINEPREFIX", prefix).arg(exe);
    command
}

/// The game that was given `ticket`, once it runs. What starts it is no measure of it: Proton stays
/// until the last game in the prefix has ended.
pub fn game_with(ticket: &Path) -> Option<u32> {
    let ticket = for_windows(ticket);
    fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let id = entry.file_name().to_str()?.parse().ok()?;
        is_game(&fs::read(entry.path().join("cmdline")).ok()?, &ticket).then_some(id)
    })
}

/// Whether `command` is the game's own. In those of the programs that start it, the game itself
/// comes before what it is given.
fn is_game(command: &[u8], ticket: &str) -> bool {
    let mut words = command.split(|byte| *byte == 0).skip(1);
    words.next() == Some(b"-C") && words.any(|word| word.ends_with(ticket.as_bytes()))
}

/// `path` as the game has to be given it.
pub fn for_windows(path: &Path) -> String {
    let whole = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    format!("Z:{}", whole.display()).replace('/', "\\")
}

/// The user's folder in the Windows of the game. Proton names every user alike.
pub fn user_folder(own: &Path) -> PathBuf {
    let users = own.join(PREFIX).join("drive_c/users");
    let proton = users.join("steamuser");
    let user = std::env::var_os("USER").filter(|_| !proton.is_dir());
    user.map(|user| users.join(user)).filter(|folder| folder.is_dir()).unwrap_or(proton)
}

/// Leads Proton's link to its own folder, which names it in full, to where the folder is now.
pub fn follow_prefix(old: &Path, new: &Path) {
    let link = new.join(PREFIX).join("pfx");
    let inside = fs::read_link(&link).ok();
    let inside = inside.and_then(|to| to.strip_prefix(old).map(|rest| new.join(rest)).ok());
    if let Some(to) = inside {
        let _ = fs::remove_file(&link).and_then(|()| std::os::unix::fs::symlink(to, &link));
    }
}

/// Keeps other users of the PC out of `own`, which holds sign-ins while a game starts.
pub fn keep_private(own: &Path) -> io::Result<()> {
    fs::create_dir_all(own)?;
    fs::set_permissions(own, fs::Permissions::from_mode(0o700))
}

/// What the desktop says of `key`, none when it is not one that keeps its settings like this.
fn desktop(key: &str) -> Option<String> {
    let mut ask = Command::new("gsettings");
    let said = ask.args(["get", "org.gnome.desktop.interface", key]).output().ok()?;
    said.status.success().then(|| String::from_utf8_lossy(&said.stdout).trim().to_owned())
}

pub fn is_light() -> bool {
    !cfg!(test) && desktop("color-scheme").is_some_and(|scheme| scheme.contains("prefer-light"))
}

pub fn reduces_motion() -> bool {
    !cfg!(test) && desktop("enable-animations").is_some_and(|on| on == "false")
}

/// Opens a file, folder or web address with the program that the desktop has for it.
pub fn open(what: &std::ffi::OsStr) -> io::Result<()> {
    let mut opener = Command::new("xdg-open").arg(what).stdin(Stdio::null()).spawn()?;
    // Without this it stays in the list of programs until the launcher ends.
    std::thread::spawn(move || opener.wait());
    Ok(())
}

/// A question or word to the player in `kdialog`, where the usual `zenity` is missing.
fn kdialog(kind: &str, words: &str) -> Option<i32> {
    if on_path("zenity").is_some() {
        return None;
    }
    let mut dialog = Command::new(on_path("kdialog")?);
    dialog.args(["--title", TITLE, kind, words]).status().ok()?.code()
}

pub fn say(level: MessageLevel, words: &str) {
    eprintln!("{words}");
    let kind = if matches!(level, MessageLevel::Error) { "--error" } else { "--msgbox" };
    if kdialog(kind, words).is_none() {
        MessageDialog::new().set_title(TITLE).set_description(words).set_level(level).show();
    }
}

/// The answer to a question, none when there is none.
pub fn yes(words: &str, may_stop: bool) -> Option<bool> {
    let kind = if may_stop { "--warningyesnocancel" } else { "--warningyesno" };
    if let Some(answer) = kdialog(kind, words) {
        return [Some(true), Some(false)].get(usize::try_from(answer).ok()?).copied()?;
    }
    let buttons = if may_stop { MessageButtons::YesNoCancel } else { MessageButtons::YesNo };
    let dialog = MessageDialog::new().set_title(TITLE).set_level(MessageLevel::Warning);
    match dialog.set_description(words).set_buttons(buttons).show() {
        MessageDialogResult::Yes => Some(true),
        MessageDialogResult::No => Some(false),
        _ => None,
    }
}

/// Runs the first of `programs` that is installed; none when no one is.
fn first(programs: &[&[&str]], path: &Path, piped: bool) -> Option<io::Result<()>> {
    let (program, arguments) =
        programs.iter().find_map(|all| Some((on_path(all[0])?, &all[1..])))?;
    let run = || {
        let mut command = Command::new(program);
        command.args(arguments).stdout(Stdio::null()).stderr(Stdio::null());
        if piped {
            command.stdin(File::open(path)?)
        } else {
            command.arg(path)
        };
        let status = command.status()?;
        if status.success() { Ok(()) } else { Err(io::Error::other(status.to_string())) }
    };
    Some(run())
}

/// Whether the launcher's window is one of Wayland's.
pub fn is_wayland() -> bool {
    let given = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    given("WAYLAND_DISPLAY") || given("WAYLAND_SOCKET")
}

/// Puts the picture at `path` on the clipboard.
pub fn copy_picture(path: &Path) -> Option<io::Result<()>> {
    let wayland: &[&str] = &["wl-copy", "--type", "image/png"];
    let x11: &[&str] = &["xclip", "-selection", "clipboard", "-target", "image/png", "-in"];
    let programs = [wayland, x11];
    first(&programs[usize::from(!is_wayland())..], path, true)
}

/// Moves `path` to the desktop's wastebasket.
pub fn trash(path: &Path) -> Option<io::Result<()>> {
    first(&[&["gio", "trash"], &["trash-put"]], path, false)
}

/// The file that the player starts. In an AppImage that is not the program itself.
pub fn program() -> io::Result<PathBuf> {
    let image = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|image| image.is_file());
    image.map_or_else(std::env::current_exe, Ok)
}

fn menu() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("applications"))
}

/// Whether this program is part of a package, which is renewed and removed as one.
pub fn is_packaged() -> bool {
    std::env::var_os("APPIMAGE").is_some()
        || std::env::current_exe()
            .is_ok_and(|exe| ["/usr", "/opt", "/nix", "/app"].iter().any(|at| exe.starts_with(at)))
}

/// How long before its end a game writes what it leaves when it crashes, at the most.
const DUMPED: Duration = Duration::from_secs(60);

/// Whether the game that has run in `folder` since `since` and ended just now left what it writes
/// when it crashes. An older one is of another game in the same folder.
pub fn has_crashed(folder: &Path, since: SystemTime) -> bool {
    let since = since.max(SystemTime::now() - DUMPED);
    fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| {
        let is_dump = entry.path().extension().is_some_and(|end| end == "dmp");
        is_dump
            && entry
                .metadata()
                .and_then(|about| about.modified())
                .is_ok_and(|modified| modified >= since)
    })
}

/// Puts the launcher in the menu of the desktop, once for each version and place, so that an entry
/// that the player removed stays away. A package brings an entry of its own.
pub fn list(own: &Path) {
    if cfg!(debug_assertions) {
        return;
    }
    let listed = || {
        let program = program()?;
        // The menu of a package is its own, but an AppImage has none.
        let packaged = is_packaged() && std::env::var_os("APPIMAGE").is_none();
        let Some(menu) = menu().filter(|_| !packaged) else { return Ok(()) };
        let now = format!("{VERSION}\n{}\n{}", program.display(), t!("install.remove"));
        if fs::read_to_string(own.join(LISTED)).is_ok_and(|before| before == now) {
            return Ok(());
        }
        list_in(&menu, own, &program)?;
        fs::write(own.join(LISTED), now)
    };
    if let Err(error) = listed() {
        log::Log::new(own).error(&t!("install.the_launcher_is_not_in_the_menu", error), &[]);
    }
}

fn list_in(menu: &Path, own: &Path, program: &Path) -> io::Result<()> {
    let icon = own.join(ICON);
    fs::write(&icon, include_bytes!("../assets/icon.png"))?;
    fs::create_dir_all(menu)?;
    fs::write(menu.join(ENTRY), entry(program, &icon))
}

fn entry(program: &Path, icon: &Path) -> String {
    let icon = icon.display().to_string().replace('\\', r"\\");
    let program = quoted(&program.display().to_string());
    format!(
        "[Desktop Entry]\nType=Application\nName={TITLE}\nExec={program}\nIcon={icon}\n\
         Terminal=false\nCategories=Game;\nStartupWMClass={APP}\n\
         Actions=remove;\n\n[Desktop Action remove]\nName={}\nExec={program} {ASKED}\n",
        t!("install.remove")
    )
}

/// `path` as one word of an entry's command. The entry's own rules for text come on top of those
/// for a command.
fn quoted(path: &str) -> String {
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            '\\' => out.push_str(r"\\\\"),
            '"' | '`' | '$' => out.extend(['\\', '\\', c]),
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out + "\""
}

/// Takes the launcher out of the menu, unless the entry there starts another program than this one
/// or the one installed in `own`.
pub fn unlist(own: &Path) -> io::Result<()> {
    let (Some(menu), Ok(program)) = (menu(), program()) else { return Ok(()) };
    unlist_in(&menu, &program)?;
    unlist_in(&menu, &install::home_in(own))
}

fn unlist_in(menu: &Path, program: &Path) -> io::Result<()> {
    let entry = menu.join(ENTRY);
    let command = format!("Exec={}", quoted(&program.display().to_string()));
    let ours = fs::read_to_string(&entry).is_ok_and(|text| text.lines().any(|at| at == command));
    if ours { fs::remove_file(entry) } else { Ok(()) }
}

/// The launcher's files that only Linux has.
pub const FILES: [&str; 3] = [GAME_LOG, LISTED, ICON];

/// The settings of the server's own client, in the Windows of the game.
pub fn client_settings() -> PathBuf {
    user_folder(&settings::own_folder()).join("AppData/Roaming/NewDawn/NewDawn.cfg")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program_at(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn the_newest_proton_is_taken() {
        let steam = tempfile::tempdir().unwrap();
        let steams = [steam.path().join("none"), steam.path().to_owned()];
        let common = steam.path().join("steamapps/common");
        assert_eq!(proton(&steams), None);
        for name in ["Proton 9.0 (Beta)", "Proton 10.0", "Trove", "Proton Hotfix"] {
            program_at(&common.join(name).join("proton"));
        }
        fs::create_dir_all(common.join("Proton 11.0")).unwrap();
        assert_eq!(proton(&steams), Some(common.join("Proton 10.0")), "11.0 is not whole");
        program_at(&common.join("Proton - Experimental/proton"));
        assert_eq!(proton(&steams), Some(common.join("Proton - Experimental")));
    }

    #[test]
    fn a_game_is_run_beside_others() {
        let has = |command: &Command, name: &str| {
            let all: Vec<_> = command.get_envs().collect();
            let value = all.iter().find(|(key, _)| *key == name).and_then(|(_, value)| *value);
            value.map(|value| value.to_string_lossy().into_owned())
        };
        let (exe, prefix) = (Path::new("/g/a b.exe"), Path::new("/own/prefix"));
        let umu = Runner::Umu("/bin/umu-run".into(), Some("/steam/Proton 10.0".into()));
        let command_ = command(&umu, exe, prefix);
        assert_eq!(has(&command_, "PROTON_VERB").as_deref(), Some("run"));
        assert_eq!(has(&command_, "PROTONPATH").as_deref(), Some("/steam/Proton 10.0"));
        assert_eq!(has(&command_, "WINEPREFIX").as_deref(), Some("/own/prefix"));
        assert_eq!(command_.get_args().collect::<Vec<_>>(), ["/g/a b.exe"]);
        let command_ = command(&Runner::Umu("/bin/umu-run".into(), None), exe, prefix);
        assert_eq!(has(&command_, "PROTONPATH"), None, "umu-run finds one");
        let command_ = command(&Runner::Wine("/bin/wine".into()), exe, prefix);
        assert_eq!(command_.get_program(), "/bin/wine");
    }

    #[test]
    fn the_game_is_told_from_what_starts_it() {
        let ticket = for_windows(Path::new("/own/sign-in-1.txt"));
        let given = format!("-C\0[Auth] ChannelId = 1\0-C\0[User] Ticket = {ticket}\0\0\0");
        let is = |start: &str| is_game(format!("{start}\0{given}").as_bytes(), &ticket);
        assert!(is(r"S:\own\Game\NewDawn.exe"));
        for starts in
            ["python3\0/bin/umu-run\0/g/a.exe", "c:\\steam.exe\0/g/a.exe", "wine\0/g/a.exe"]
        {
            assert!(!is(starts), "{starts}");
        }
        let other = for_windows(Path::new("/own/sign-in-2.txt"));
        assert!(!is_game(format!("a.exe\0{given}").as_bytes(), &other), "another account's");
    }

    #[test]
    fn paths_are_as_windows_has_them() {
        assert_eq!(for_windows(Path::new("/home/a b/t.txt")), r"Z:\home\a b\t.txt");
    }

    #[test]
    fn a_crash_is_known_by_what_it_leaves() {
        let game = tempfile::tempdir().unwrap();
        let (dump, now) = (game.path().join("NewDawn.300.dmp"), SystemTime::now());
        fs::write(&dump, "").unwrap();
        let hour = Duration::from_secs(3600);
        assert!(has_crashed(game.path(), now - hour));
        assert!(!has_crashed(game.path(), now + hour), "an earlier game left it");
        let set = |at| fs::File::options().write(true).open(&dump).unwrap().set_modified(at);
        set(now - DUMPED * 2).unwrap();
        assert!(!has_crashed(game.path(), now - hour), "another game left it a while ago");
        set(now).unwrap();
        fs::rename(dump, game.path().join("NewDawn.300.txt")).unwrap();
        assert!(!has_crashed(game.path(), now - hour));
    }

    #[test]
    fn others_cannot_read_the_launchers_folder() {
        let all = tempfile::tempdir().unwrap();
        let own = all.path().join("own");
        keep_private(&own).unwrap();
        assert_eq!(fs::metadata(&own).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn the_menu_has_the_launcher_until_it_goes() {
        let all = tempfile::tempdir().unwrap();
        let (menu, own) = (all.path().join("menu"), all.path().join("own"));
        fs::create_dir(&own).unwrap();
        let program = Path::new("/home/a b/100%/Launcher");
        list_in(&menu, &own, program).unwrap();
        let text = fs::read_to_string(menu.join(ENTRY)).unwrap();
        assert!(text.contains("\nExec=\"/home/a b/100%%/Launcher\"\n"), "{text}");
        assert!(text.contains("/Launcher\" --uninstall\n"), "{text}");
        assert!(own.join(ICON).is_file());
        unlist_in(&menu, Path::new("/other")).unwrap();
        assert!(menu.join(ENTRY).exists(), "it starts another program");
        unlist_in(&menu, program).unwrap();
        assert!(!menu.join(ENTRY).exists());
        unlist_in(&menu, program).unwrap();
        assert_eq!(quoted(r#"/a$b"c\d"#), r#""/a\\$b\\"c\\\\d""#);
    }
}
