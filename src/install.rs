//! The launcher's own place, in the user's local data: no admin rights to install or update it.

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

#[cfg(not(windows))]
use crate::linux;
use crate::{VERSION, settings, update};
#[cfg(windows)]
use crate::{log, pc, uninstall};

#[cfg(windows)]
pub const NAME: &str = "LibreTRV-Launcher.exe";
#[cfg(not(windows))]
pub const NAME: &str = "LibreTRV-Launcher";

/// The installed launcher's version, beside it.
pub const VERSION_FILE: &str = "version.txt";

/// The desktop and the Start menu, as Windows calls them.
#[cfg(windows)]
pub const PLACES: &str = "Desktop|Programs";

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
    let own = settings::own_folder();
    let home = own.join(NAME);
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
        let _ = uninstall::end_links(uninstall::LINKS, &home);
        return false;
    }
    let installed = fs::read_to_string(own.join(VERSION_FILE)).unwrap_or_default();
    if !home.is_file() || update::newer(VERSION, installed.trim()) {
        if place(&exe, &home).is_err() {
            return false;
        }
        #[cfg(windows)]
        shortcuts(&home, PLACES);
    }
    let server = exe.with_file_name(settings::SERVER_FILE);
    if server.is_file() && copy(&server, &own.join(settings::SERVER_FILE)).is_err() {
        return false;
    }
    Command::new(&home).spawn().is_ok()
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
    let home = settings::own_folder().join(NAME).canonicalize();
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
