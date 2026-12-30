//! The Game files tab: what is in the game's archives, to search, tick and extract.

use std::collections::BTreeMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use btt_core::game::archive;
use iced::widget::scrollable::AbsoluteOffset;
use iced::widget::text::Wrapping;
use iced::widget::{
    Column, button, center, checkbox, column, container, operation, progress_bar, row, scrollable,
    space, text_input,
};
use iced::{Alignment, Length, Task};

use crate::app::{self, Launcher, work};
use crate::files::{self, Progress};
use crate::keys::reach;
use crate::look::{self, words};
use crate::view::{Part, link, plain, steady};
use crate::{apart, play, shots};

const LIST: &str = "game files";
const HIGH: f32 = 32.0;
/// Rows drawn past each end of what is seen.
const SPARE: usize = 6;
/// The fewest letters to search for.
const LEAST: usize = 3;

struct Folder {
    name: String,
    path: String,
    depth: usize,
    folders: Vec<usize>,
    /// The files right in it, and with those of its folders. Files are numbered as they are shown.
    own: Range<usize>,
    all: Range<usize>,
}

struct File {
    name: String,
    folder: usize,
    index: usize,
    archive: u32,
    offset: u32,
    size: u32,
}

/// What is in the archives; the first folder is the game's.
pub struct Tree {
    folders: Vec<Folder>,
    files: Vec<File>,
    indexes: Vec<PathBuf>,
    /// What to say of an index that cannot be read.
    broken: Option<String>,
}

#[derive(Default)]
struct Raw {
    folders: BTreeMap<String, Raw>,
    files: BTreeMap<String, (usize, u32, u32, u32)>,
}

impl Tree {
    fn read(game: &Path) -> Result<Self, String> {
        let entries = fs::read_dir(game);
        let entries = entries.map_err(|why| t!("explorer.could_not_be_read", why))?;
        let mut indexes = archive::find_index_files(game);
        // Linked folders are only looked into right in the game's folder.
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                indexes.extend(archive::find_index_files(&entry.path()));
            }
        }
        let inside = |index: &Path| index.strip_prefix(game).unwrap_or(index).to_owned();
        indexes.retain(|index| {
            let path = inside(index).to_string_lossy().replace('\\', "/").to_lowercase();
            let mut parts = path.split('/');
            let first = parts.next().unwrap_or_default();
            // An account's folder is the game's again, but for its mods.
            first != files::OWN
                && (first != apart::FOLDERS.to_lowercase() || parts.nth(1) == Some("mods"))
        });
        indexes.sort();
        let mut raw = Raw::default();
        let mut broken = None;
        for (at, index) in indexes.iter().enumerate() {
            let Ok(entries) = archive::read_index_file(index) else {
                broken = Some(t!("explorer.is_broken", file = index.display()));
                continue;
            };
            let folder = inside(index).parent().unwrap_or(Path::new("")).to_owned();
            let folder = folder.to_string_lossy().replace('\\', "/");
            for entry in entries {
                let name = entry.name.replace('\\', "/");
                let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
                if !files::inside(&path) {
                    continue;
                }
                let mut parts: Vec<&str> = path.split('/').collect();
                let name = parts.pop().unwrap_or_default().to_owned();
                let into = parts
                    .into_iter()
                    .fold(&mut raw, |raw, part| raw.folders.entry(part.to_owned()).or_default());
                let place = (at, entry.archive_index, entry.offset, entry.size);
                into.files.entry(name).or_insert(place);
            }
        }
        let mut tree = Self { folders: Vec::new(), files: Vec::new(), indexes, broken };
        tree.add(String::new(), String::new(), 0, raw);
        Ok(tree)
    }

    fn add(&mut self, name: String, path: String, depth: usize, raw: Raw) -> usize {
        let id = self.folders.len();
        let (first, folders) = (self.files.len(), Vec::new());
        self.folders.push(Folder {
            name,
            path: path.clone(),
            depth,
            folders,
            own: 0..0,
            all: 0..0,
        });
        for (name, raw) in raw.folders {
            let path = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
            let inner = self.add(name, path, depth + 1, raw);
            self.folders[id].folders.push(inner);
        }
        let own = self.files.len();
        self.files.extend(raw.files.into_iter().map(|(name, (index, archive, offset, size))| {
            File { name, folder: id, index, archive, offset, size }
        }));
        self.folders[id].own = own..self.files.len();
        self.folders[id].all = first..self.files.len();
        id
    }

    fn path(&self, file: usize) -> String {
        let file = &self.files[file];
        match self.folders[file.folder].path.as_str() {
            "" => file.name.clone(),
            folder => format!("{folder}/{}", file.name),
        }
    }

    /// The files whose path has `term` in it, which is in small letters.
    fn find(&self, term: &str) -> Vec<usize> {
        let mut found = Vec::new();
        for folder in &self.folders {
            let mut path = folder.path.to_lowercase();
            if !path.is_empty() {
                path.push('/');
            }
            let start = path.len();
            for at in folder.own.clone() {
                path.truncate(start);
                path.push_str(&self.files[at].name.to_lowercase());
                if path.contains(term) {
                    found.push(at);
                }
            }
        }
        found.sort_unstable();
        found
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Folder(usize),
    File(usize),
}

/// How an extraction went: how many files were written, how many were there with other contents
/// and stay, and whether the player stopped it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done {
    written: usize,
    kept: usize,
    stopped: bool,
}

#[derive(Clone)]
pub enum Message {
    Show,
    Again,
    Read(PathBuf, Result<Arc<Tree>, String>),
    Typed(String),
    Open(usize),
    Tick(Row),
    All,
    Nothing,
    Collapse,
    Scrolled(f32, f32),
    Extract,
    To(Option<PathBuf>),
    Extracted(PathBuf, Result<Done, String>),
    Stop,
    Folder(PathBuf),
}

fn send(message: Message) -> app::Message {
    app::Message::Explorer(message)
}

#[derive(Default)]
pub struct Explorer {
    pub open: bool,
    game: PathBuf,
    tree: Option<Arc<Tree>>,
    reading: bool,
    unfolded: Vec<bool>,
    ticked: Vec<bool>,
    /// How many are ticked, and their bytes.
    count: (usize, u64),
    typed: String,
    rows: Vec<Row>,
    at: f32,
    high: f32,
    working: Option<Arc<Progress>>,
    /// Where the files of the last extraction are.
    there: Option<PathBuf>,
    said: Option<String>,
    pub trouble: Option<String>,
}

impl Explorer {
    pub fn working(&self) -> bool {
        self.working.is_some()
    }

    fn read(&mut self) -> Task<app::Message> {
        self.reading = true;
        let game = self.game.clone();
        work(move || {
            let tree = Tree::read(&game).map(Arc::new);
            send(Message::Read(game, tree))
        })
    }

    /// Shows the files of the game in `game`.
    pub fn show(&mut self, game: PathBuf) -> Task<app::Message> {
        self.open = true;
        if self.game != game {
            *self = Self { open: true, game, working: self.working.take(), ..Self::default() };
        }
        if self.tree.is_some() || self.reading || !self.game.join(play::EXE).is_file() {
            return Task::none();
        }
        self.read()
    }

    /// Forgets the files, which an update has changed.
    pub fn forget(&mut self) {
        (self.tree, self.reading) = (None, false);
        self.game = PathBuf::new();
    }

    fn searches(&self) -> bool {
        self.typed.trim().chars().count() >= LEAST
    }

    fn list(&mut self) {
        let Some(tree) = &self.tree else { return };
        self.rows.clear();
        if self.searches() {
            let found = tree.find(&self.typed.trim().to_lowercase().replace('\\', "/"));
            self.rows.extend(found.into_iter().map(Row::File));
            return;
        }
        let mut next: Vec<usize> = vec![0];
        // A folder's own files come after its folders, so they wait as the folder again.
        let mut seen = vec![false; tree.folders.len()];
        while let Some(id) = next.pop() {
            let folder = &tree.folders[id];
            if seen[id] {
                self.rows.extend(folder.own.clone().map(Row::File));
                continue;
            }
            seen[id] = true;
            if id > 0 {
                self.rows.push(Row::Folder(id));
            }
            if id == 0 || self.unfolded[id] {
                next.push(id);
                next.extend(folder.folders.iter().rev());
            }
        }
    }

    fn set(&mut self, files: impl Iterator<Item = usize>, on: bool) {
        let Some(tree) = &self.tree else { return };
        for file in files {
            if std::mem::replace(&mut self.ticked[file], on) != on {
                let size = u64::from(tree.files[file].size);
                let (count, bytes) = self.count;
                self.count = if on { (count + 1, bytes + size) } else { (count - 1, bytes - size) };
            }
        }
    }

    fn is_ticked(&self, row: Row) -> bool {
        match (row, &self.tree) {
            (Row::File(file), _) => self.ticked[file],
            (Row::Folder(id), Some(tree)) => {
                self.ticked[tree.folders[id].all.clone()].iter().all(|on| *on)
            }
            _ => false,
        }
    }

    fn has_ticked(&self, row: Row) -> bool {
        match (row, &self.tree) {
            (Row::Folder(id), Some(tree)) => {
                self.ticked[tree.folders[id].all.clone()].contains(&true)
            }
            _ => self.is_ticked(row),
        }
    }

    fn top(&mut self) -> Task<app::Message> {
        self.at = 0.0;
        operation::scroll_to(LIST, AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    pub fn update(&mut self, message: Message) -> Task<app::Message> {
        match message {
            // The window opens the tab, which knows the game's folder.
            Message::Show => {}
            Message::Again if !self.reading => return self.read(),
            Message::Again => {}
            Message::Read(game, _) if game != self.game => {}
            Message::Read(_, Err(why)) => (self.reading, self.trouble) = (false, Some(why)),
            Message::Read(_, Ok(tree)) => {
                (self.reading, self.trouble) = (false, tree.broken.clone());
                self.unfolded = vec![false; tree.folders.len()];
                self.ticked = vec![false; tree.files.len()];
                self.count = (0, 0);
                self.tree = Some(tree);
                self.list();
                return self.top();
            }
            Message::Typed(typed) => {
                self.typed = typed;
                self.list();
                return self.top();
            }
            Message::Open(id) => {
                self.unfolded[id] ^= true;
                self.list();
            }
            Message::Collapse => {
                self.unfolded.fill(false);
                self.list();
                return self.top();
            }
            Message::Tick(row) => {
                let Some(tree) = &self.tree else { return Task::none() };
                let files = match row {
                    Row::Folder(id) => tree.folders[id].all.clone(),
                    Row::File(file) => file..file + 1,
                };
                self.set(files, !self.is_ticked(row));
            }
            Message::All if self.searches() => {
                let found: Vec<usize> = self
                    .rows
                    .iter()
                    .filter_map(|row| match row {
                        Row::File(file) => Some(*file),
                        Row::Folder(_) => None,
                    })
                    .collect();
                self.set(found.into_iter(), true);
            }
            Message::All => self.set(0..self.ticked.len(), true),
            Message::Nothing => self.set(0..self.ticked.len(), false),
            Message::Scrolled(at, high) => (self.at, self.high) = (at, high),
            Message::Extract => {
                return work(|| send(Message::To(rfd::FileDialog::new().pick_folder())));
            }
            Message::To(None) => {}
            Message::To(Some(to)) => return self.extract(to),
            Message::Extracted(to, done) => {
                self.working = None;
                match done {
                    Err(why) => self.trouble = Some(why),
                    Ok(done) => {
                        let mut said =
                            many!(done.written, "explorer.extracted", count = done.written);
                        if done.kept > 0 {
                            said =
                                said + " " + &many!(done.kept, "explorer.kept", count = done.kept);
                        }
                        if done.stopped {
                            said = format!("{} {said}", t!("explorer.stopped"));
                        }
                        (self.said, self.there) = (Some(said), Some(to));
                    }
                }
            }
            Message::Stop => {
                if let Some(progress) = &self.working {
                    progress.stop.store(true, Ordering::Relaxed);
                }
            }
            Message::Folder(folder) => self.trouble = shots::explorer(&[folder.as_os_str()]).err(),
        }
        Task::none()
    }

    fn extract(&mut self, to: PathBuf) -> Task<app::Message> {
        let Some(tree) = self.tree.clone().filter(|_| self.working.is_none()) else {
            return Task::none();
        };
        (self.said, self.trouble, self.there) = (None, None, None);
        // The game loads loose files in its folder instead of those in its archives.
        let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        if real(&to).starts_with(real(&self.game)) {
            self.trouble = Some(t!("explorer.pick_a_folder_outside").into());
            return Task::none();
        }
        let picked: Vec<usize> = (0..self.ticked.len()).filter(|&file| self.ticked[file]).collect();
        let progress = Arc::new(Progress::default());
        progress.total.store(self.count.1, Ordering::Relaxed);
        self.working = Some(Arc::clone(&progress));
        work(move || {
            let done = extract(&tree, &picked, &to, &progress);
            send(Message::Extracted(to, done))
        })
    }
}

/// Writes the files `picked` below `to`. One that is there with other contents stays as it is.
fn extract(tree: &Tree, picked: &[usize], to: &Path, progress: &Progress) -> Result<Done, String> {
    let mut archives: BTreeMap<(usize, u32), Vec<usize>> = BTreeMap::new();
    for &at in picked {
        let file = &tree.files[at];
        archives.entry((file.index, file.archive)).or_default().push(at);
    }
    let archives: Vec<_> = archives.into_iter().collect();
    let (written, kept) = (AtomicUsize::new(0), AtomicUsize::new(0));
    files::each_of(&archives, 4, |((index, number), inside)| {
        if progress.stopped() {
            return Ok(());
        }
        let from = tree.indexes[*index].with_file_name(format!("archive{number}.tfa"));
        let broken = || t!("explorer.is_broken", file = from.display());
        let data = archive::decompress_file(&from).map_err(|_| broken())?;
        for &at in inside {
            if progress.stopped() {
                return Ok(());
            }
            let file = &tree.files[at];
            let start = file.offset as usize;
            let body = data.get(start..start + file.size as usize).ok_or_else(broken)?;
            let path = to.join(tree.path(at));
            let write = || {
                if let Some(folder) = path.parent() {
                    fs::create_dir_all(folder)?;
                }
                match fs::read(&path) {
                    Ok(there) if there == body => {}
                    Ok(_) => {
                        kept.fetch_add(1, Ordering::Relaxed);
                        return Ok(());
                    }
                    Err(_) => fs::write(&path, body)?,
                }
                written.fetch_add(1, Ordering::Relaxed);
                Ok(())
            };
            write().map_err(|error| files::cannot_write(&path, &error))?;
            progress.done.fetch_add(u64::from(file.size), Ordering::Relaxed);
        }
        Ok(())
    })?;
    let (written, kept) = (written.into_inner(), kept.into_inner());
    Ok(Done { written, kept, stopped: progress.stopped() })
}

pub fn view(app: &Launcher) -> Part<'_> {
    let explorer = &app.explorer;
    let middle = |said| center(words(said, 16.0, look::INK_2)).into();
    if !app.folder().join(play::EXE).is_file() {
        return middle(t!("explorer.install_the_game_first"));
    }
    let trouble = explorer.trouble.as_ref().map(|why| words(why.as_str(), 14.0, look::BAD));
    let body: Part = match &explorer.tree {
        Some(tree) if !explorer.reading => {
            let list = match explorer.rows.is_empty() {
                true => middle(t!("explorer.nothing_found")),
                false => rows(explorer, tree),
            };
            column![head(explorer), list, foot(explorer)].spacing(12).into()
        }
        _ if explorer.reading => middle(t!("explorer.reading")),
        _ => center(plain(t!("explorer.read_again"), Some(send(Message::Again)))).into(),
    };
    column![].push(trouble).push(body).spacing(12).padding([16, 28]).into()
}

fn head(explorer: &Explorer) -> Part<'_> {
    let field = text_input(t!("explorer.search"), &explorer.typed)
        .id("explorer")
        .on_input(|typed| send(Message::Typed(typed)))
        .padding([8, 12])
        .size(15)
        .style(look::field)
        .font(look::font())
        .width(Length::Fill);
    let found = explorer.rows.len();
    let found = explorer
        .searches()
        .then(|| words(many!(found, "explorer.found", count = found), 14.0, look::INK_2));
    let all =
        if explorer.searches() { t!("explorer.select_found") } else { t!("explorer.select_all") };
    let all = steady(all, (!explorer.rows.is_empty()).then_some(send(Message::All)));
    let unfolded = !explorer.searches() && explorer.unfolded.contains(&true);
    let collapse = steady(t!("explorer.collapse"), unfolded.then_some(send(Message::Collapse)));
    row![field].push(found).push(all).push(collapse).spacing(10).align_y(Alignment::Center).into()
}

/// The rows in sight, between two gaps as high as the others.
fn rows<'a>(explorer: &'a Explorer, tree: &'a Tree) -> Part<'a> {
    let high = if explorer.high > 0.0 { explorer.high } else { 800.0 };
    let first = ((explorer.at / HIGH) as usize).saturating_sub(SPARE);
    let first = first.min(explorer.rows.len());
    let last = (((explorer.at + high) / HIGH) as usize + 1 + SPARE).min(explorer.rows.len());
    let last = last.max(first);
    let shown = explorer.rows[first..last].iter().map(|row| line(explorer, tree, *row));
    let gap = |many: usize| space().height(many as f32 * HIGH);
    let all = Column::new()
        .push(gap(first))
        .extend(shown)
        .push(gap(explorer.rows.len() - last))
        .padding(iced::Padding::ZERO.right(16));
    scrollable(all)
        .id(LIST)
        .on_scroll(|at| send(Message::Scrolled(at.absolute_offset().y, at.bounds().height)))
        .style(look::scroll)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// The size of one file.
fn small_size(bytes: u32) -> String {
    match bytes {
        0..0x10_0000 => t!("look.kb", size = bytes.div_ceil(1024)),
        _ => look::size(u64::from(bytes)),
    }
}

fn line<'a>(explorer: &'a Explorer, tree: &'a Tree, row: Row) -> Part<'a> {
    let (depth, name, about, press) = match row {
        Row::Folder(id) => {
            let folder = &tree.folders[id];
            let mark = if explorer.unfolded[id] { "\u{25be}" } else { "\u{25b8}" };
            let name = format!("{mark}  {}", folder.name);
            let count = folder.all.len();
            let about = many!(count, "explorer.files", count);
            (folder.depth - 1, name, about, Message::Open(id))
        }
        Row::File(at) => {
            let file = &tree.files[at];
            let size = small_size(file.size);
            let (depth, name) = match explorer.searches() {
                true => (0, tree.path(at)),
                false => (tree.folders[file.folder].depth, file.name.clone()),
            };
            (depth, name, size, Message::Tick(row))
        }
    };
    let part = !explorer.is_ticked(row) && explorer.has_ticked(row);
    let mark = part.then_some(checkbox::Icon {
        font: look::font(),
        code_point: '-',
        size: Some(20.into()),
        line_height: iced::widget::text::LineHeight::Relative(1.0),
        shaping: iced::widget::text::Shaping::Basic,
    });
    let tick = checkbox(part || explorer.is_ticked(row))
        .on_toggle(move |_| send(Message::Tick(row)))
        .size(18)
        .style(look::check)
        .font(look::font());
    let tick = match mark {
        Some(mark) => tick.icon(mark),
        None => tick,
    };
    let name = container(look::label(name).size(15).wrapping(Wrapping::None));
    let name = button(name.width(Length::Fill).clip(true))
        .padding([4, 6])
        .width(Length::Fill)
        .style(look::link)
        .on_press(send(press));
    let line = row![
        space().width(depth as f32 * 20.0),
        reach(tick, true),
        reach(name, true),
        words(about, 13.0, look::INK_2),
    ];
    let line = line.spacing(6).align_y(Alignment::Center);
    container(line).height(HIGH).align_y(Alignment::Center).into()
}

fn foot(explorer: &Explorer) -> Part<'_> {
    if let Some(progress) = &explorer.working {
        let done = progress.done.load(Ordering::Relaxed);
        let total = progress.total.load(Ordering::Relaxed);
        let bar = progress_bar(0.0..=1.0, done as f32 / total.max(1) as f32);
        let said = t!("explorer.extracting", done = look::size(done), total = look::size(total));
        let stop = plain(t!("explorer.stop"), Some(send(Message::Stop)));
        return row![
            container(bar.girth(8).style(look::bar)).width(Length::Fill),
            words(said, 14.0, look::INK_2),
            stop,
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .into();
    }
    let (count, bytes) = explorer.count;
    let chosen = many!(count, "explorer.selected", count, size = look::size(bytes));
    let said = explorer.said.as_ref().map(|said| words(said.as_str(), 14.0, look::INK));
    let there = explorer.there.as_ref();
    let there =
        there.map(|to| link(t!("explorer.open_the_folder"), send(Message::Folder(to.clone()))));
    let some = count > 0;
    row![words(chosen, 14.0, look::INK_2)]
        .push(some.then(|| link(t!("explorer.clear"), send(Message::Nothing))))
        .push(space::horizontal())
        .push(said)
        .push(there)
        .push(steady(t!("explorer.extract"), some.then_some(send(Message::Extract))))
        .spacing(16)
        .align_y(Alignment::Center)
        .into()
}

#[cfg(test)]
pub mod tests {
    use std::io::Write;

    use super::*;
    use crate::app::tests::{press, ready};
    use crate::keys::tests::{Window, each_look};
    use crate::view as window;

    fn number(mut value: usize, out: &mut Vec<u8>) {
        while value > 0x7f {
            out.push(value as u8 | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    /// Writes an index and its one archive into `folder`.
    pub fn pack(folder: &Path, files: &[(&str, &[u8])]) {
        let (mut index, mut body) = (Vec::new(), Vec::new());
        for (name, data) in files {
            number(name.len(), &mut index);
            index.extend(name.as_bytes());
            for value in [0, body.len(), data.len(), 7] {
                number(value, &mut index);
            }
            body.extend(*data);
        }
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("index.tfi"), index).unwrap();
        let mut zip = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        zip.write_all(&body).unwrap();
        fs::write(folder.join("archive0.tfa"), zip.finish().unwrap()).unwrap();
    }

    fn game(folder: &Path) {
        pack(&folder.join("prefabs"), &[("b.binfab", b"second"), ("a.binfab", b"first")]);
        pack(&folder.join("prefabs/item"), &[("Sword.binfab", b"blade"), ("../out.txt", b"no")]);
        pack(&folder.join("ui"), &[("icons/hat.png", b"picture")]);
    }

    fn opened(game: &Path) -> Explorer {
        let mut explorer = Explorer { game: game.into(), ..Explorer::default() };
        let tree = Tree::read(game).map(Arc::new);
        let _ = explorer.update(Message::Read(game.into(), tree));
        explorer
    }

    fn shown(explorer: &Explorer) -> Vec<String> {
        let tree = explorer.tree.as_ref().unwrap();
        let name = |row: &Row| match row {
            Row::Folder(id) => tree.folders[*id].name.clone() + "/",
            Row::File(at) => tree.files[*at].name.clone(),
        };
        explorer.rows.iter().map(name).collect()
    }

    #[test]
    fn folders_open_and_a_search_finds() {
        let folder = tempfile::tempdir().unwrap();
        game(folder.path());
        let mut explorer = opened(folder.path());
        assert_eq!(shown(&explorer), ["prefabs/", "ui/"]);
        let Row::Folder(prefabs) = explorer.rows[0] else { panic!() };
        let _ = explorer.update(Message::Open(prefabs));
        assert_eq!(shown(&explorer), ["prefabs/", "item/", "a.binfab", "b.binfab", "ui/"]);
        let _ = explorer.update(Message::Typed("ITEM\\sw".into()));
        assert_eq!(shown(&explorer), ["Sword.binfab"]);
        let _ = explorer.update(Message::All);
        assert_eq!(explorer.count, (1, 5));
        let _ = explorer.update(Message::Typed(String::new()));
        let row = Row::Folder(prefabs);
        assert!(!explorer.is_ticked(row) && explorer.has_ticked(row));
        let _ = explorer.update(Message::Tick(Row::Folder(prefabs)));
        assert_eq!(explorer.count, (3, 16));
        let _ = explorer.update(Message::Tick(Row::Folder(prefabs)));
        assert_eq!(explorer.count, (0, 0));
    }

    #[test]
    fn what_is_ticked_is_extracted_and_nothing_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("game"), folder.path().join("out"));
        game(&from);
        let tree = Tree::read(&from).unwrap();
        let all: Vec<usize> = (0..tree.files.len()).collect();
        let progress = Progress::default();
        fs::create_dir_all(to.join("prefabs")).unwrap();
        fs::write(to.join("prefabs/a.binfab"), "changed by hand").unwrap();
        let done = extract(&tree, &all, &to, &progress).unwrap();
        assert_eq!(done, Done { written: 3, kept: 1, stopped: false });
        assert_eq!(fs::read(to.join("ui/icons/hat.png")).unwrap(), b"picture");
        assert_eq!(fs::read(to.join("prefabs/a.binfab")).unwrap(), b"changed by hand");
        progress.stop.store(true, Ordering::Relaxed);
        let done = extract(&tree, &all, &to, &progress).unwrap();
        assert_eq!(done, Done { written: 0, kept: 0, stopped: true });
        fs::write(from.join("ui/archive0.tfa"), "broken").unwrap();
        assert!(extract(&tree, &all, &to, &Progress::default()).is_err());
    }

    #[test]
    fn an_index_is_found_in_any_folder() {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path();
        for name in ["my own/deep/er", "mods/x", "nd_assets/ui"] {
            pack(&game.join(name), &[("a.txt", b"x")]);
        }
        pack(game, &[("root.txt", b"x")]);
        pack(&game.join("Accounts/anna game"), &[("no.txt", b"x")]);
        pack(&game.join("Accounts/anna game/mods/y"), &[("a.txt", b"x")]);
        pack(&game.join(".libretrv/next/ui"), &[("no.txt", b"x")]);
        fs::create_dir_all(game.join("bad")).unwrap();
        fs::write(game.join("bad/index.tfi"), [0xff; 9]).unwrap();
        let tree = Tree::read(game).unwrap();
        let mut all: Vec<String> = (0..tree.files.len()).map(|at| tree.path(at)).collect();
        all.sort();
        let own = ["Accounts/anna game/mods/y/a.txt", "mods/x/a.txt", "my own/deep/er/a.txt"];
        assert_eq!(all, [&own[..], &["nd_assets/ui/a.txt", "root.txt"]].concat());
        assert!(tree.broken.is_some());
        assert_eq!(tree.find("my own/").len(), 1);
        let to = tempfile::tempdir().unwrap();
        let all: Vec<usize> = (0..tree.files.len()).collect();
        let done = extract(&tree, &all, to.path(), &Progress::default()).unwrap();
        assert_eq!(done.written, all.len());
        assert!(to.path().join("my own/deep/er/a.txt").is_file());
    }

    #[test]
    fn nothing_goes_into_the_game() {
        let folder = tempfile::tempdir().unwrap();
        game(folder.path());
        let mut explorer = opened(folder.path());
        let _ = explorer.update(Message::All);
        let _ = explorer.update(Message::To(Some(folder.path().join("ui"))));
        assert!(explorer.trouble.is_some() && !explorer.working());
    }

    #[test]
    fn the_tab_fits_every_window() {
        let own = tempfile::tempdir().unwrap();
        let mut launcher = ready(own.path());
        game(&launcher.folder());
        press(&mut launcher, "Game files", "explorer-before");
        assert!(launcher.explorer.open);
        launcher.explorer = Explorer { open: true, ..opened(&launcher.folder()) };
        for id in 1..launcher.explorer.unfolded.len() {
            launcher.explorer.unfolded[id] = true;
        }
        launcher.explorer.list();
        let _ = launcher.update(send(Message::Tick(Row::File(0))));
        each_look(|shade, size, look| {
            let _ = launcher.update(app::Message::Shade(shade));
            let theme = launcher.theme.clone();
            Window::new(window::view(&launcher), size).save(&theme, &format!("explorer-{look}"));
        });
        press(&mut launcher, "Play", "explorer");
        assert!(!launcher.explorer.open);
    }

    #[test]
    #[ignore = "needs the game in TRV_GAME"]
    fn the_whole_game_is_read() {
        let game = PathBuf::from(std::env::var_os("TRV_GAME").unwrap());
        let since = std::time::Instant::now();
        let mut explorer = opened(&game);
        let tree = explorer.tree.clone().unwrap();
        println!(
            "{} files, {} folders, {:?}",
            tree.files.len(),
            tree.folders.len(),
            since.elapsed()
        );
        let since = std::time::Instant::now();
        let _ = explorer.update(Message::Typed("dragon".into()));
        println!("{} found in {:?}", explorer.rows.len(), since.elapsed());
        let to = tempfile::tempdir_in(std::env::var_os("TRV_OUT").unwrap()).unwrap();
        let since = std::time::Instant::now();
        let some: Vec<usize> = tree.find("prefabs/");
        let done = extract(&tree, &some, to.path(), &Progress::default()).unwrap();
        println!("{done:?} in {:?}", since.elapsed());
        assert_eq!(done.written, some.len());
    }
}
