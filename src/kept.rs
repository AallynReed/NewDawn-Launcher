//! The token of a kept sign-in, in Windows' Credential Manager or the desktop's Secret Service:
//! encrypted for the user, one per account.

use std::sync::{Mutex, PoisonError};

use keyring::{Entry, Error};
use zeroize::Zeroizing;

const SERVICE: &str = "New Dawn Launcher";
/// What launchers before 2027.01.02 kept them under.
const BEFORE: &str = "LibreTRV Launcher";

/// Runs `job` on an entry alone: Windows mixes up what several threads ask of it at once.
fn with<T>(
    service: &str,
    server: &str,
    name: &str,
    job: impl FnOnce(Entry) -> Result<T, Error>,
) -> Result<T, Error> {
    static ONE: Mutex<()> = Mutex::new(());
    let _alone = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    job(Entry::new(service, format!("{server} {name}").trim_end())?)
}

pub fn load(server: &str, name: &str) -> Option<Zeroizing<String>> {
    let read = |service| {
        let token = with(service, server, name, |entry| entry.get_password()).ok()?;
        Some(Zeroizing::new(token))
    };
    read(SERVICE).or_else(|| {
        let token = read(BEFORE)?;
        // Saving it also takes the old one away.
        let _ = save(server, name, &token);
        Some(token)
    })
}

/// Why the sign-in of `name` cannot be read though it may be there, as in a keyring that is locked.
pub fn unread(server: &str, name: &str) -> Option<String> {
    let read =
        |service| with(service, server, name, |entry| entry.get_password().map(Zeroizing::new));
    let read = match read(SERVICE) {
        Err(Error::NoEntry) => read(BEFORE),
        read => read,
    };
    match read {
        Ok(_) | Err(Error::NoEntry) => None,
        #[cfg(windows)]
        Err(_) => None,
        #[cfg(not(windows))]
        Err(error) => Some(t!("kept.the_keyring_could_not_be_opened", error)),
    }
}

pub fn save(server: &str, name: &str, token: &str) -> Result<(), String> {
    let saved = with(SERVICE, server, name, |entry| entry.set_password(token));
    if saved.is_ok() {
        let _ = with(BEFORE, server, name, |entry| entry.delete_credential());
    }
    #[cfg(windows)]
    return saved.map_err(|error| t!("kept.windows_could_not_keep_the_sign", error));
    #[cfg(not(windows))]
    saved.map_err(|error| t!("kept.the_keyring_could_not_keep", error))
}

/// Moves the one sign-in that older launchers kept for a server to its account, `name`.
pub fn adopt(server: &str, name: &str) -> bool {
    let old = load(server, "").filter(|_| !name.is_empty());
    let moved = old.is_some_and(|token| save(server, name, &token).is_ok());
    moved && forget(server, "").is_ok()
}

/// Moves the sign-in of `name` from one address to another, which keeps the one it has.
pub fn carry(from: &str, to: &str, name: &str) {
    let Some(token) = load(from, name) else { return };
    if load(to, name).is_some() || save(to, name, &token).is_ok() {
        let _ = forget(from, name);
    }
}

pub fn forget(server: &str, name: &str) -> Result<(), String> {
    let remove = |service| match with(service, server, name, |entry| entry.delete_credential()) {
        Err(Error::NoEntry) => Ok(()),
        done => done,
    };
    match remove(BEFORE).and_then(|()| remove(SERVICE)) {
        Ok(()) => Ok(()),
        #[cfg(windows)]
        Err(error) => Err(t!("kept.windows_could_not_forget_the_sign", error)),
        #[cfg(not(windows))]
        Err(error) => Err(t!("kept.the_keyring_could_not_forget", error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    #[ignore = "needs DBUS_SESSION_BUS_ADDRESS to name no bus"]
    fn a_keyring_that_does_not_open_is_not_an_empty_one() {
        assert!(load("https://test.invalid", "a").is_none());
        assert!(unread("https://test.invalid", "a").is_some());
    }

    #[test]
    fn a_token_is_kept_until_forgotten() {
        let server = format!("https://test-{}.invalid", std::process::id());
        forget(&server, "a").unwrap();
        assert!(load(&server, "a").is_none() && unread(&server, "a").is_none());
        save(&server, "a", "one").unwrap();
        save(&server, "a", "two").unwrap();
        save(&server, "b", "three").unwrap();
        assert_eq!(load(&server, "a").unwrap().as_str(), "two");
        forget(&server, "a").unwrap();
        forget(&server, "a").unwrap();
        assert!(load(&server, "a").is_none());
        assert_eq!(load(&server, "b").unwrap().as_str(), "three");
        forget(&server, "b").unwrap();
    }

    #[test]
    fn a_sign_in_of_an_older_launcher_is_taken_over() {
        let server = format!("https://test-before-{}.invalid", std::process::id());
        let old = |token: &str| {
            with(BEFORE, &server, "a", |entry| entry.set_password(token)).unwrap();
        };
        let has = |service| with(service, &server, "a", |entry| entry.get_password()).is_ok();
        old("one");
        assert!(unread(&server, "a").is_none());
        assert_eq!(load(&server, "a").unwrap().as_str(), "one");
        assert!(has(SERVICE) && !has(BEFORE));
        old("older");
        assert_eq!(load(&server, "a").unwrap().as_str(), "one");
        save(&server, "a", "two").unwrap();
        assert!(!has(BEFORE));
        old("older");
        forget(&server, "a").unwrap();
        assert!(!has(SERVICE) && !has(BEFORE));
    }

    #[test]
    fn a_sign_in_follows_its_server() {
        let [old, new] =
            ["old", "new"].map(|s| format!("https://test-{s}-{}.invalid", std::process::id()));
        save(&old, "a", "one").unwrap();
        save(&old, "b", "two").unwrap();
        save(&new, "b", "three").unwrap();
        ["a", "b", "c"].iter().for_each(|name| carry(&old, &new, name));
        assert_eq!(load(&new, "a").unwrap().as_str(), "one");
        assert_eq!(load(&new, "b").unwrap().as_str(), "three");
        assert!(
            load(&old, "a").is_none() && load(&old, "b").is_none() && load(&new, "c").is_none()
        );
        forget(&new, "a").unwrap();
        forget(&new, "b").unwrap();
    }

    #[test]
    fn an_older_sign_in_moves_to_its_account() {
        let server = format!("https://test-older-{}.invalid", std::process::id());
        save(&server, "", "one").unwrap();
        assert!(!adopt(&server, ""));
        assert!(adopt(&server, "a") && !adopt(&server, "a"));
        assert_eq!(load(&server, "a").unwrap().as_str(), "one");
        forget(&server, "a").unwrap();
    }
}
