//! The windows of the games, which Wine opens as X11 ones on every desktop.

use std::error::Error;
use std::path::Path;
use std::time::{Duration, Instant};

use iced::Rectangle;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask, MapState,
    Window,
};
use x11rb::rust_connection::RustConnection;

use crate::pc::grid;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WORKAREA,
    }
}

/// How long a game may take to open its window, and a desktop to place one.
const OPENS: Duration = Duration::from_secs(60);
const PLACES: Duration = Duration::from_secs(2);

struct Desktop {
    x: RustConnection,
    root: Window,
    atoms: Atoms,
}

type Done<T> = Result<T, Box<dyn Error>>;

/// Whether the windows of games can be reached.
pub fn arranges() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|name| !name.is_empty())
}

/// The parts of the screens that windows may take, the main one first. None under Wayland, where no
/// program knows or picks where its own window is.
pub fn screens() -> Result<Vec<Rectangle>, String> {
    if crate::linux::is_wayland() || !arranges() {
        return Ok(Vec::new());
    }
    let screens = Desktop::open().and_then(|desktop| desktop.screens());
    screens.map_err(|error| t!("pc.the_screens_are_not_known", error))
}

/// Puts the windows of the programs `ids` beside each other, each once it is open.
pub fn arrange(ids: &[u32]) -> Result<(), String> {
    let placed = Desktop::open().and_then(|desktop| {
        let screen = *desktop.screens()?.first().ok_or("0")?;
        desktop.place(ids.iter().copied().zip(grid(ids.len(), screen)).collect(), OPENS)
    });
    if placed.map_err(|error| t!("pc.the_screens_are_not_known", error))? {
        Ok(())
    } else {
        Err(t!("pc.the_desktop_places_windows_itself").into())
    }
}

impl Desktop {
    fn open() -> Done<Self> {
        let (x, screen) = x11rb::connect(None)?;
        let root = x.setup().roots[screen].root;
        let atoms = Atoms::new(&x)?.reply()?;
        Ok(Self { x, root, atoms })
    }

    fn screens(&self) -> Done<Vec<Rectangle>> {
        let work = self.numbers(self.root, self.atoms._NET_WORKAREA)?;
        let work = work.first_chunk().map(|part| rectangle(part.map(u32::cast_signed)));
        let mut all = self.x.randr_get_monitors(self.root, true)?.reply()?.monitors;
        all.sort_by_key(|screen| !screen.primary);
        let screens = all.iter().map(|at| {
            let [x, y] = [at.x, at.y].map(i32::from);
            let whole = rectangle([x, y, at.width.into(), at.height.into()]);
            work.and_then(|work| whole.intersection(&work)).unwrap_or(whole)
        });
        Ok(screens.collect())
    }

    /// False when the desktop did not let one go where it should.
    fn place(&self, mut left: Vec<(u32, Rectangle)>, wait: Duration) -> Done<bool> {
        let (since, mut all) = (Instant::now(), true);
        while !left.is_empty() && since.elapsed() < wait {
            let windows = self.windows()?;
            let mut waits = Vec::new();
            for (id, at) in left {
                if let Some((_, window)) = windows.iter().find(|(owner, _)| *owner == id) {
                    // One that closes meanwhile is no reason to leave the others.
                    all &= self.move_to(*window, at).unwrap_or(true);
                } else if Path::new("/proc").join(id.to_string()).exists() {
                    waits.push((id, at));
                }
            }
            left = waits;
            if !left.is_empty() {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        Ok(all)
    }

    /// The windows that are open, the largest first, each with the program that it is of.
    fn windows(&self) -> Done<Vec<(u32, Window)>> {
        let mut found = Vec::new();
        let mut look = vec![self.root];
        // A window manager puts them into frames of its own.
        for _ in 0..4 {
            let trees = look.iter().filter_map(|at| self.x.query_tree(*at).ok()?.reply().ok());
            let inside: Vec<Window> = trees.flat_map(|tree| tree.children).collect();
            look.clear();
            for window in inside {
                let owner = self.numbers(window, self.atoms._NET_WM_PID).unwrap_or_default();
                match owner.first() {
                    Some(owner) if self.is_shown(window) => found.push((*owner, window)),
                    Some(_) => {}
                    None => look.push(window),
                }
            }
        }
        let size = |window| self.size(window).map_or(0, |at| (at.width * at.height) as u64);
        found.sort_by_cached_key(|(_, window)| std::cmp::Reverse(size(*window)));
        Ok(found)
    }

    fn is_shown(&self, window: Window) -> bool {
        let about = self.x.get_window_attributes(window).ok().and_then(|about| about.reply().ok());
        about.is_some_and(|at| at.map_state != MapState::UNMAPPED && !at.override_redirect)
    }

    fn numbers(&self, window: Window, name: u32) -> Done<Vec<u32>> {
        let said = self.x.get_property(false, window, name, AtomEnum::CARDINAL, 0, 64)?.reply()?;
        Ok(said.value32().map(Iterator::collect).unwrap_or_default())
    }

    /// Where the inside of a window is on the screen.
    fn size(&self, window: Window) -> Done<Rectangle> {
        let size = self.x.get_geometry(window)?.reply()?;
        let at = self.x.translate_coordinates(window, self.root, 0, 0)?.reply()?;
        Ok(rectangle([at.dst_x.into(), at.dst_y.into(), size.width.into(), size.height.into()]))
    }

    fn move_to(&self, window: Window, to: Rectangle) -> Done<bool> {
        let at = &self.atoms;
        let (wide, high) = (at._NET_WM_STATE_MAXIMIZED_HORZ, at._NET_WM_STATE_MAXIMIZED_VERT);
        for (one, two) in [(at._NET_WM_STATE_FULLSCREEN, 0), (wide, high)] {
            // The first number takes a state away, and the 2 says that the player asks for it.
            let ask = ClientMessageEvent::new(32, window, at._NET_WM_STATE, [0, one, two, 2, 0]);
            let hears = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
            self.x.send_event(false, self.root, hears, ask)?;
        }
        self.x.flush()?;
        std::thread::sleep(Duration::from_millis(200));
        let place = ConfigureWindowAux::new()
            .x(to.x as i32)
            .y(to.y as i32)
            .width(to.width as u32)
            .height(to.height as u32);
        let since = Instant::now();
        loop {
            self.x.configure_window(window, &place)?;
            self.x.flush()?;
            std::thread::sleep(Duration::from_millis(200));
            // A frame takes some of the room.
            let near = |is: f32, should: f32| (is - should).abs() <= 64.0;
            let is = self.size(window)?;
            if near(is.x, to.x) && near(is.y, to.y) && near(is.width, to.width) {
                return Ok(true);
            }
            if since.elapsed() > PLACES {
                return Ok(false);
            }
        }
    }
}

fn rectangle(numbers: [i32; 4]) -> Rectangle {
    let [x, y, width, height] = numbers.map(|n| n as f32);
    Rectangle { x, y, width, height }
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::protocol::xproto::{CreateWindowAux, PropMode, WindowClass};
    use x11rb::wrapper::ConnectionExt as _;

    #[test]
    #[ignore = "opens a small window for a moment"]
    fn windows_are_arranged() {
        let desktop = Desktop::open().unwrap();
        let x = &desktop.x;
        let id = std::process::id();
        let window = x.generate_id().unwrap();
        let (kind, look) = (WindowClass::INPUT_OUTPUT, CreateWindowAux::new());
        x.create_window(0, window, desktop.root, 5, 5, 300, 200, 0, kind, 0, &look).unwrap();
        let pid = desktop.atoms._NET_WM_PID;
        x.change_property32(PropMode::REPLACE, window, pid, AtomEnum::CARDINAL, &[id]).unwrap();
        x.map_window(window).unwrap();
        x.flush().unwrap();
        let right = grid(2, desktop.screens().unwrap()[0])[1];
        assert!(desktop.place(vec![(id, right)], Duration::from_secs(5)).unwrap());
        assert_eq!(desktop.size(window).unwrap(), right);
    }
}
