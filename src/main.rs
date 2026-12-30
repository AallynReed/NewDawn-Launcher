#![windows_subsystem = "windows"]

#[macro_use]
mod texts;

mod account;
mod account_view;
mod ahead;
mod apart;
mod app;
mod banner;
mod bug;
mod discord;
mod explorer;
mod files;
mod home;
#[cfg(windows)]
mod install;
mod kept;
mod keys;
#[cfg(target_os = "linux")]
mod linux;
mod log;
mod look;
mod mods;
mod moving;
mod network;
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

pub const VERSION: &str = "2026.12.22b";

fn main() -> iced::Result {
    log_panics();
    let own = settings::own_folder();
    texts::pick(settings::language(&own));
    if uninstall::asked() {
        uninstall::run();
        return Ok(());
    }
    #[cfg(windows)]
    if install::settle() {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        if let Err(error) = linux::keep_private(&own) {
            log::Log::new(&own).error(&error.to_string(), &[]);
        }
        linux::list(&own);
    }
    let updated = update::just_updated();
    let wait = std::time::Duration::from_secs(if updated { 15 } else { 0 });
    let _alone = match one::claim(&own, wait) {
        Ok(Some(alone)) => alone,
        Ok(None) => return Ok(()),
        Err(why) => {
            log::Log::new(&own).error(&why, &[]);
            let told =
                rfd::MessageDialog::new().set_title("New Dawn Launcher").set_description(why);
            told.set_level(rfd::MessageLevel::Error).show();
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
