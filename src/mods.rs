//! The mods in a game folder, as Better Trove Tools' library reads them: what the server's rules
//! about mods need.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use btt_core::ctx::{Dialog, Host};
use btt_core::http;
use serde_json::{Value, json};

use crate::files;
use crate::switches::Switches;

/// What the name of a mod file that is off ends with.
pub const OFF: &str = ".disabled";

const ANSWER_MAX: u64 = 32 * 1024 * 1024;

/// A mod from Steam's workshop that is on.
struct Workshop {
    path: String,
    /// What the game's settings call it when it is off.
    switch: String,
}

/// The name of a mod file when it is turned on; none for a file that is no mod.
pub fn name(file: &Path) -> Option<String> {
    let name = file.file_name()?.to_str()?;
    let name = name.strip_suffix(OFF).unwrap_or(name);
    let small = name.to_lowercase();
    (small.ends_with(".tmod") || small.ends_with(".zip")).then(|| name.to_owned())
}

fn workshop(folder: &Path) -> Result<Vec<Workshop>, String> {
    // The library writes every folder's list to the same file.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = files::lock(&ONE);
    let answer = call("get_installed_mods", vec![json!(folder), json!(false), json!(false)]);
    told(&answer)?;
    let list = btt_core::paths::get_cache_root().join("installed_mods.json");
    let read = std::fs::read(list).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let list: Value = read.ok_or(t!("mods.the_list_of_mods_cannot_be"))?;
    let off = Switches::now().off();
    let is_on = |entry: &Value| match &off {
        Some(off) => {
            let file_is_on = entry["status"] == "enabled" || entry["disabled_by_trove"] == true;
            file_is_on && !off.contains(&switch(entry))
        }
        None => entry["status"] == "enabled",
    };
    let on = items(&list["mods"]).iter().filter(|one| one["workshop"] == true && is_on(one));
    Ok(on.map(|one| Workshop { path: text(&one["path"]), switch: switch(one) }).collect())
}

/// The files of the mods from Steam's workshop that the game in `folder` would load.
pub fn from_steam(folder: &Path) -> Result<Vec<PathBuf>, String> {
    Ok(workshop(folder)?.into_iter().map(|one| one.path.into()).collect())
}

/// What the game's settings call a mod that is off.
fn switch(entry: &Value) -> String {
    let (name, author) = (text(&entry["name"]), text(&entry["author"]));
    btt_core::game::trove_cfg::mod_key(&name, &author, entry["workshop"] == true)
}

/// Turns off the mods from Steam's workshop with these paths; which could not be, when some
/// could not.
pub fn turn_off(folder: &Path, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let switches = Switches::now();
    let before = if switches.is_own() { workshop(folder)? } else { Vec::new() };
    let answer = call("set_mods_enabled", vec![json!(folder), json!(paths), json!(false)]);
    told(&answer)?;
    let asked = before.into_iter().filter(|one| paths.contains(&one.path));
    switches.set(&[], &asked.map(|one| one.switch).collect::<Vec<_>>());
    turned_off(&answer)
}

fn turned_off(answer: &Value) -> Result<(), String> {
    let failed = items(&answer["failed"]).iter().map(|entry| {
        let name = name(Path::new(&text(&entry["path"]))).unwrap_or_default();
        t!("mods.could_not_be_turned_off", name, why = text(&entry["error"]))
    });
    let failed: Vec<String> = failed.collect();
    if failed.is_empty() { Ok(()) } else { Err(failed.join(" ")) }
}

pub fn is_id(id: &str) -> bool {
    let part =
        |part: &str| !part.is_empty() && part != "." && part != ".." && !part.contains(['/', '\\']);
    id.len() <= 255
        && !id.contains(char::is_control)
        && id.split_once('/').is_some_and(|(owner, name)| part(owner) && part(name))
}

fn read(answer: Result<http::Response, impl std::fmt::Display>) -> Result<Option<Value>, String> {
    let answer = answer.map_err(|error| t!("mods.the_mods_hub_cannot_be_reached", error))?;
    match answer.status() {
        200 => {
            let bytes = http::read_bytes(answer, ANSWER_MAX).map_err(|error| error.to_string());
            let read = bytes.ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
            read.map(Some).ok_or_else(|| t!("mods.the_mods_hubs_answer_cannot_be").into())
        }
        404 | 410 => Ok(None),
        status => Err(t!("mods.the_mods_hub_answered_with_an", status)),
    }
}

/// The SHA-256 of every version that the hub has of the mod `id`.
pub fn releases(hub: &str, id: &str) -> Result<HashSet<String>, String> {
    let about = about(hub, id)?;
    let all = about["releases"].as_array().into_iter().flatten();
    Ok(all.map(|release| text(&release["sha256"]).to_lowercase()).collect())
}

/// What the hub tells about the mod `id`, nothing when it does not have it.
fn about(hub: &str, id: &str) -> Result<Value, String> {
    let (owner, name) = id.split_once('/').unwrap_or_default();
    let url = format!("{hub}/mods/{}/{}", http::quote(owner), http::quote(name));
    let answer = http::send(http::get(&url).timeout(Duration::from_secs(30)));
    Ok(read(answer)?.unwrap_or_default())
}

/// A value as words, empty for none.
fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn told(answer: &Value) -> Result<(), String> {
    if answer["success"] == true {
        return Ok(());
    }
    let why = text(&answer["error"]);
    Err(if why.is_empty() { t!("mods.that_did_not_work").into() } else { why })
}

fn failed(why: &str) -> Value {
    json!({ "success": false, "error": why })
}

fn call(name: &str, args: Vec<Value>) -> Value {
    static READY: LazyLock<()> = LazyLock::new(|| {
        btt_core::init(Box::new(Window), PathBuf::new(), false, None);
    });
    LazyLock::force(&READY);
    match btt_core::call(name, args) {
        Some(Ok(answer)) => answer,
        Some(Err(why)) => failed(&why),
        None => failed(t!("mods.the_mod_manager_does_not_know")),
    }
}

/// What the library may ask of the program around it.
struct Window;

impl Host for Window {
    fn call_js(&self, _: &str, _: Vec<Value>, _: Option<&str>) {}

    fn page_ready(&self) -> bool {
        true
    }

    fn pick_folder(&self, _: Dialog) -> Option<PathBuf> {
        None
    }

    fn pick_file(&self, _: Dialog) -> Option<PathBuf> {
        None
    }

    fn pick_files(&self, _: Dialog) -> Vec<PathBuf> {
        Vec::new()
    }

    fn save_file(&self, _: Dialog) -> Option<PathBuf> {
        None
    }

    fn notify(&self, _: &str, _: &str) -> bool {
        false
    }

    fn notifications_available(&self) -> bool {
        false
    }

    fn set_reminders_active(&self, _: bool) {}

    fn exit_after(&self, _: f64) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_are_told_from_other_files() {
        for (file, is) in [("a.tmod", "a.tmod"), ("B.ZIP.disabled", "B.ZIP")] {
            assert_eq!(name(Path::new(file)).as_deref(), Some(is));
        }
        assert_eq!(name(Path::new("a.txt")), None);
    }

    #[test]
    fn why_it_failed_is_told() {
        assert_eq!(told(&json!({ "success": true })), Ok(()));
        assert_eq!(told(&failed("Why.")), Err("Why.".into()));
        assert!(told(&Value::Null).is_err());
        let answer = json!({ "failed": [{ "path": "C:/mods/Hat.tmod", "error": "Why." }] });
        assert_eq!(turned_off(&answer), Err("Hat.tmod could not be turned off: Why.".into()));
        assert_eq!(turned_off(&json!({ "failed": [] })), Ok(()));
    }
}
