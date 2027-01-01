#![windows_subsystem = "windows"]

#[macro_use]
mod texts;

mod account;
mod account_view;
mod ahead;
mod apart;
mod app;
mod appearance;
mod banner;
mod bug;
mod changes;
mod discord;
mod explorer;
mod faces;
mod files;
mod home;
mod install;
mod kept;
mod keys;
mod layouts;
#[cfg(target_os = "linux")]
mod linux;
mod log;
mod look;
mod measure;
mod mods;
mod moving;
mod network;
mod network_account;
mod one;
mod pc;
mod play;
mod rules;
mod scene;
mod seasons;
mod server;
mod servers;
mod settings;
mod shots;
mod switches;
mod tabs;
mod uninstall;
mod update;
mod view;
mod wheel;
#[cfg(target_os = "linux")]
mod x11;

pub const VERSION: &str = "2027.01.02b";

fn main() -> iced::Result {
    log_panics();
    let own = settings::own_folder();
    texts::pick(settings::language(&own));
    if uninstall::asked() {
        uninstall::run();
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if let Err(error) = linux::keep_private(&own) {
        log::Log::new(&own).error(&error.to_string(), &[]);
    }
    if install::settle() {
        return Ok(());
    }
    let updated = update::just_updated();
    let wait = std::time::Duration::from_secs(if updated { 15 } else { 0 });
    let _alone = match one::claim(&own, wait) {
        Ok(Some(alone)) => alone,
        Ok(None) => return Ok(()),
        Err(why) => {
            log::Log::new(&own).error(&why, &[]);
            uninstall::say(rfd::MessageLevel::Error, &why);
            return Ok(());
        }
    };
    app::run()
}

fn log_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        log::Log::new(&settings::own_folder()).error(&format!("The launcher broke: {panic}"), &[]);
        before(panic);
    }));
}
