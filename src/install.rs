//! The launcher's own place, in the user's local data: no admin rights to install or update it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

#[cfg(not(windows))]
use crate::linux;
use crate::{VERSION, one, play, settings, update};
#[cfg(windows)]
use crate::{log, pc, uninstall};

#[cfg(windows)]
pub const NAME: &str = "NewDawn-Launcher.exe";
#[cfg(not(windows))]
pub const NAME: &str = "NewDawn-Launcher";

/// Its name before 2027.01.02, which it keeps in its old folder.
#[cfg(windows)]
pub const BEFORE: &str = "LibreTRV-Launcher.exe";
#[cfg(not(windows))]
pub const BEFORE: &str = "LibreTRV-Launcher";

/// Given to the launcher when its old folder could not be moved this time.
const STAY: &str = "--stay";

/// Where the launcher runs while its old folder is moved, in the folder for temporary files.
#[cfg(windows)]
const ASIDE: &str = "NewDawn-Launcher-moves.exe";

/// How long something may hold the old folder.
const HELD: Duration = Duration::from_secs(5);

/// The installed launcher's version, beside it.
pub const VERSION_FILE: &str = "version.txt";

/// The desktop and the Start menu, as Windows calls them.
#[cfg(windows)]
pub const PLACES: &str = "Desktop|Programs";

/// And what the player pinned.
#[cfg(windows)]
pub const PINNED: &str = "Desktop|Programs|PinnedTaskBar|PinnedStartMenu";

/// Turns every shortcut to `TRV_OLD` in `TRV_PLACES` to `TRV_EXE`.
#[cfg(windows)]
const TURN: &str = "$ErrorActionPreference = 'Stop'
$shell = New-Object -ComObject WScript.Shell
$pinned = Join-Path $env:APPDATA 'Microsoft\\Internet Explorer\\Quick Launch\\User Pinned'
foreach ($place in ($env:TRV_PLACES -split '\\|' | Where-Object { $_ })) {
  if ($place -like 'Pinned*') { $place = Join-Path $pinned $place.Substring(6) }
  elseif (-not [IO.Path]::IsPathRooted($place)) { $place = [Environment]::GetFolderPath($place) }
  if (-not (Test-Path -LiteralPath $place)) { continue }
  foreach ($file in Get-ChildItem -LiteralPath $place -Filter *.lnk) {
    $link = $shell.CreateShortcut($file.FullName)
    if ($env:TRV_OLD, $env:TRV_OLD_LONG -notcontains $link.TargetPath) { continue }
    $link.TargetPath = $env:TRV_EXE
    $link.WorkingDirectory = Split-Path $env:TRV_EXE
    if ($link.IconLocation -like '*LibreTRV*') { $link.IconLocation = $env:TRV_EXE + ',0' }
    $link.Save()
  }
}";

/// Opens the shortcut to `TRV_EXE` in each of `TRV_PLACES`: names of Windows' folders, or paths. The
/// second name is the one that it had before.
#[cfg(windows)]
const EACH_SHORTCUT: &str = "$ErrorActionPreference = 'Stop'
$shell = New-Object -ComObject WScript.Shell
foreach ($place in ($env:TRV_PLACES -split '\\|' | Where-Object { $_ })) {
  if (-not [IO.Path]::IsPathRooted($place)) { $place = [Environment]::GetFolderPath($place) }
  foreach ($name in 'New Dawn Launcher', 'LibreTRV Launcher') {
    $path = Join-Path $place ($name + '.lnk')
    $link = $shell.CreateShortcut($path)
    $ours = (Test-Path -LiteralPath $path) -and $env:TRV_EXE, $env:TRV_LONG -contains $link.TargetPath
";

#[cfg(windows)]
const MAKE: &str = "    if ($name -eq 'New Dawn Launcher') {
      $link.TargetPath = $env:TRV_EXE
      $link.WorkingDirectory = Split-Path $env:TRV_EXE
      $link.Save()
    } elseif ($ours) {
      Remove-Item -LiteralPath $path
    }
  }
}";

#[cfg(windows)]
const RENAME: &str = "    if ($ours -and $name -ne 'New Dawn Launcher') {
      Move-Item -Force -LiteralPath $path -Destination (Join-Path $place 'New Dawn Launcher.lnk')
    }
  }
}";

#[cfg(windows)]
const REMOVE: &str = "    if ($ours) { Remove-Item -LiteralPath $path }
  }
}";

/// Goes on in the installed launcher, put there or renewed from this one. False when this one is
/// it, or when it cannot be installed: then this one runs where it is.
pub fn settle() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let updated = update::just_updated();
    #[cfg(windows)]
    let stays = match leave_old(updated) {
        Left::Goes => return true,
        Left::Stays => true,
        Left::Not => false,
    };
    #[cfg(not(windows))]
    let stays = false;
    let moved = !stays && move_folder(&exe, updated);
    let own = settings::own_folder();
    let home = home_in(&own);
    #[cfg(not(windows))]
    if linux::is_packaged() {
        linux::list(&own);
        return false;
    }
    if is_home() {
        let file = own.join(VERSION_FILE);
        #[cfg(windows)]
        if fs::read_to_string(&file).is_ok_and(|before| before.trim() != VERSION) {
            rename_shortcuts(&home, PLACES);
        }
        let _ = fs::write(file, VERSION);
        #[cfg(not(windows))]
        linux::list(&own);
        #[cfg(windows)]
        if let Err(error) = uninstall::list(&home) {
            let why = t!("install.the_launcher_is_not_among_windows", error);
            log::Log::new(&own).error(&why, &[]);
        }
        // Launchers before 2026.12.19 opened links to mods.
        #[cfg(windows)]
        for home in settings::own_folders().map(|own| home_in(&own)) {
            let _ = uninstall::end_links(uninstall::LINKS, &home);
        }
        #[cfg(windows)]
        if !is_before(&own) {
            let _ = fs::remove_file(std::env::temp_dir().join(ASIDE));
            let _ = fs::remove_file(own.join(BEFORE));
            if let Err(why) = uninstall::take_over(&home) {
                log::Log::new(&own).error(&why, &[]);
            }
        }
        return false;
    }
    let installed = fs::read_to_string(own.join(VERSION_FILE)).unwrap_or_default();
    if !home.is_file() || update::newer(VERSION, installed.trim()) {
        if place(&exe, &home).is_err() {
            return false;
        }
        #[cfg(windows)]
        if !is_before(&own) {
            shortcuts(&home, PLACES);
        }
    }
    let server = exe.with_file_name(settings::SERVER_FILE);
    if server.is_file() && copy(&server, &own.join(settings::SERVER_FILE)).is_err() {
        return false;
    }
    let mut next = Command::new(&home);
    if updated {
        next.arg(update::UPDATED);
    }
    if !moved && is_before(&own) {
        next.arg(STAY);
    }
    next.spawn().is_ok()
}

/// Where the launcher is in its folder `own`.
pub fn home_in(own: &Path) -> PathBuf {
    own.join(if is_before(own) { BEFORE } else { NAME })
}

/// Whether `own` is the launcher's old folder.
pub fn is_before(own: &Path) -> bool {
    own == settings::own_folders()[1]
}

#[cfg(windows)]
enum Left {
    /// The launcher goes on from elsewhere.
    Goes,
    /// Not this time.
    Stays,
    /// It is not in its old folder.
    Not,
}

/// Goes on outside of the launcher's old folder when it runs in there: Windows moves no folder with a program in it
/// that runs.
#[cfg(windows)]
fn leave_old(updated: bool) -> Left {
    let own = settings::own_folder();
    if !is_before(&own) || !is_home() {
        return Left::Not;
    }
    if std::env::args().any(|arg| arg == STAY) || !play::running(&own).is_empty() {
        return Left::Stays;
    }
    let aside = std::env::temp_dir().join(ASIDE);
    let went = std::env::current_exe().and_then(|exe| copy(&exe, &aside)).and_then(|()| {
        let mut next = Command::new(&aside);
        if updated {
            next.arg(update::UPDATED);
        }
        next.current_dir(std::env::temp_dir()).spawn()
    });
    if went.is_ok() { Left::Goes } else { Left::Stays }
}

/// Gives the launcher's old folder its new name, with `exe` in it. Nothing changes when a game or another launcher
/// uses it.
fn move_folder(exe: &Path, updated: bool) -> bool {
    let [new, old] = settings::own_folders();
    if settings::own_folder() != old || !play::running(&old).is_empty() {
        return false;
    }
    let wait = Duration::from_secs(if updated { 15 } else { 0 });
    let Ok(Some(alone)) = one::claim(&old, wait) else { return false };
    // Its own file in there would hold the folder.
    drop(alone);
    #[cfg(not(windows))]
    let packaged = linux::is_packaged();
    #[cfg(windows)]
    let packaged = false;
    let moved = move_to(&old, &new, (!packaged).then_some(exe));
    #[cfg(not(windows))]
    if moved {
        linux::follow_prefix(&old, &new);
    }
    moved
}

fn move_to(old: &Path, new: &Path, exe: Option<&Path>) -> bool {
    if exe.is_some_and(|exe| place(exe, &old.join(NAME)).is_err()) {
        return false;
    }
    let _ = fs::remove_dir(new);
    let since = Instant::now();
    loop {
        match fs::rename(old, new) {
            Ok(()) => return true,
            Err(_) if since.elapsed() < HELD => std::thread::sleep(Duration::from_millis(200)),
            Err(_) => {
                let _ = fs::remove_file(old.join(NAME));
                return false;
            }
        }
    }
}

fn place(exe: &Path, home: &Path) -> io::Result<()> {
    fs::create_dir_all(home.parent().unwrap_or(home))?;
    let new = home.with_extension(format!("new{}", std::process::id()));
    copy(exe, &new)?;
    update::may_run(&new)?;
    if home.is_file() { update::swap(home, &new) } else { fs::rename(&new, home) }
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::write(to, fs::read(from)?)
}

/// Whether this program is the installed one.
pub fn is_home() -> bool {
    let home = home_in(&settings::own_folder()).canonicalize();
    let exe = std::env::current_exe().and_then(|exe| exe.canonicalize());
    home.is_ok_and(|home| exe.is_ok_and(|exe| exe == home))
}

#[cfg(windows)]
pub fn shortcuts(home: &Path, places: &str) {
    let _ = each_shortcut(MAKE, home, places);
}

/// Gives the shortcuts to `home` their new name, and makes none that the player removed.
#[cfg(windows)]
pub fn rename_shortcuts(home: &Path, places: &str) {
    let _ = each_shortcut(RENAME, home, places);
}

/// Turns the shortcuts to the launcher at `old`, which is gone, to `home`.
#[cfg(windows)]
pub fn turn_shortcuts(old: &Path, home: &Path, places: &str) -> Result<(), String> {
    // Windows writes a short folder name out in the shortcut.
    let base = old.parent().and_then(Path::parent).unwrap_or(old);
    let long = base.canonicalize().unwrap_or_else(|_| base.to_owned());
    let long = long.join(old.strip_prefix(base).unwrap_or(old));
    let long = long.to_string_lossy().trim_start_matches(r"\\?\").to_owned();
    let given = [
        ("TRV_EXE", home.as_os_str()),
        ("TRV_OLD", old.as_os_str()),
        ("TRV_OLD_LONG", long.as_ref()),
        ("TRV_PLACES", places.as_ref()),
    ];
    pc::powershell(TURN, &given).map(drop)
}

/// Removes the shortcuts to `home`, and no other of the same name.
#[cfg(windows)]
pub fn remove_shortcuts(home: &Path, places: &str) -> Result<(), String> {
    each_shortcut(REMOVE, home, places)
        .map_err(|why| t!("install.the_shortcuts_could_not_be_removed", why))
}

#[cfg(windows)]
fn each_shortcut(job: &str, home: &Path, places: &str) -> Result<(), String> {
    // Windows writes a short folder name such as RUNNER~1 out in the shortcut.
    let long = home.canonicalize().unwrap_or_else(|_| home.to_owned());
    let long = long.to_string_lossy().trim_start_matches(r"\\?\").to_owned();
    let given = [
        ("TRV_EXE", home.as_os_str()),
        ("TRV_LONG", long.as_ref()),
        ("TRV_PLACES", places.as_ref()),
    ];
    pc::powershell(&format!("{EACH_SHORTCUT}{job}"), &given).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_folder_moves_whole_or_not_at_all() {
        let base = tempfile::tempdir().unwrap();
        let [new, old, exe] = ["NewDawn", "LibreTRV", "download.exe"].map(|n| base.path().join(n));
        fs::write(&exe, "program").unwrap();
        fs::create_dir_all(old.join("Game/mods")).unwrap();
        fs::write(old.join("launcher.json"), "{}").unwrap();
        fs::create_dir(&new).unwrap();
        // Something else is there already.
        fs::write(new.join("other"), "").unwrap();
        assert!(!move_to(&old, &new, Some(&exe)));
        assert!(old.join("launcher.json").exists() && !old.join(NAME).exists());
        fs::remove_file(new.join("other")).unwrap();
        #[cfg(windows)]
        {
            let held = fs::File::open(old.join("launcher.json")).unwrap();
            assert!(!move_to(&old, &new, Some(&exe)));
            assert!(old.join("Game/mods").exists() && !old.join(NAME).exists());
            drop(held);
        }
        assert!(move_to(&old, &new, Some(&exe)));
        assert!(!old.exists() && new.join("Game/mods").exists());
        assert_eq!(fs::read_to_string(new.join(NAME)).unwrap(), "program");
    }

    #[test]
    fn a_launcher_is_placed_and_renewed() {
        let folder = tempfile::tempdir().unwrap();
        let exe = folder.path().join("download.exe");
        let home = folder.path().join("own").join(NAME);
        for content in ["one", "two"] {
            fs::write(&exe, content).unwrap();
            place(&exe, &home).unwrap();
            assert_eq!(fs::read_to_string(&home).unwrap(), content);
            #[cfg(unix)]
            assert_eq!(
                std::os::unix::fs::PermissionsExt::mode(
                    &fs::metadata(&home).unwrap().permissions()
                ) & 0o777,
                0o755
            );
        }
    }
}
