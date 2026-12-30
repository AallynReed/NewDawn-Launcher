//! The mods that a player turned off in the game. Trove lists them in its `Trove.cfg`, which the
//! mod library reads and writes; a server's own client has a settings file of its own.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use btt_core::game::trove_cfg;

static OWN_CLIENT: AtomicBool = AtomicBool::new(false);

/// Whether the shown server plays with a client of its own.
pub fn plays_own_client(own: bool) {
    OWN_CLIENT.store(own, Ordering::Relaxed);
}

/// The settings of the server's own client, once it has some.
fn own_settings() -> Option<PathBuf> {
    if !OWN_CLIENT.load(Ordering::Relaxed) {
        return None;
    }
    #[cfg(not(windows))]
    let file = crate::linux::client_settings();
    #[cfg(windows)]
    let file = PathBuf::from(std::env::var_os("APPDATA")?).join("NewDawn").join("NewDawn.cfg");
    file.is_file().then_some(file)
}

pub struct Switches(Option<PathBuf>);

impl Switches {
    pub fn now() -> Self {
        Self(own_settings())
    }

    /// The names of the mods that are off, `None` when the library's own answer counts.
    pub fn off(&self) -> Option<HashSet<String>> {
        let file = self.0.as_deref()?;
        trove_cfg::ensure_mods_enabled(Some(file));
        Some(trove_cfg::read_disabled_mods(Some(file)))
    }

    pub fn is_own(&self) -> bool {
        self.0.is_some()
    }

    pub fn set(&self, on: &[String], off: &[String]) {
        if let Some(file) = self.0.as_deref() {
            trove_cfg::set_mods_disabled(on, off, Some(file));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_settings_keep_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("NewDawn.cfg");
        let text = "[Mods]\r\nDisableAllMods = true\r\nDisabledMods = Trove-A-b|Trove-C-d\r\n[X]\r\nY = 1\r\n";
        std::fs::write(&file, text).unwrap();
        let switches = Switches(Some(file.clone()));
        assert!(switches.off().unwrap().contains("Trove-A-b"));
        switches.set(&["Trove-A-b".into()], &["Workshop-E-f".into()]);
        let off = switches.off().unwrap();
        assert_eq!(off, ["Trove-C-d", "Workshop-E-f"].map(String::from).into());
        let now = std::fs::read_to_string(file).unwrap();
        assert!(now.ends_with("[X]\r\nY = 1\r\n") && !now.contains("= true"));
    }

    #[test]
    fn without_own_settings_the_library_counts() {
        assert!(Switches(None).off().is_none());
        Switches(None).set(&["Trove-A-b".into()], &[]);
    }
}
