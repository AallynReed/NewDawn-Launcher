//! A small face for every account, as nobody knows here what its character looks like in the game.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ::image::imageops::{self, FilterType};
use ::image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use iced::widget::image;
use iced::widget::image::Handle;
use sha2::{Digest, Sha256};

use crate::app::Launcher;
use crate::files;
use crate::look::hex;
use crate::view::Part;

const BACKS: [u32; 8] =
    [0x2f6fb5, 0x8c2f4f, 0x1f6d72, 0x7a5bd0, 0x3d6b2a, 0x9a5a1c, 0x70407f, 0x44507a];
const SKINS: [u32; 5] = [0xf2d3b8, 0xe0a981, 0xb57a52, 0x8a5a3c, 0xd9b48f];
const HAIRS: [u32; 7] = [0xe8f1ff, 0xff8a3c, 0x163a4a, 0x3a2413, 0xe7c04a, 0xd95fa0, 0x9fd8ff];
const EYES: u32 = 0x0d1230;

/// What each dot is: the back, the hair, the skin or an eye.
const FACE: [&[u8; 10]; 10] = [
    b"..........",
    b"..hhhhhh..",
    b"..hhhhhh..",
    b"..hssssh..",
    b"..hssssh..",
    b"..sesses..",
    b"..ssssss..",
    b"..ssssss..",
    b".hhhhhhhh.",
    b".hhhhhhhh.",
];

const COUNT: usize = BACKS.len() * SKINS.len() * HAIRS.len();
/// How many pixels a dot is wide. The software renderer puts a picture at whole pixels of its own.
const DOT: usize = 12;

static ALL: [OnceLock<Handle>; COUNT] = [const { OnceLock::new() }; COUNT];

fn pixels(number: usize) -> Vec<u8> {
    let back = BACKS[number % BACKS.len()];
    let skin = SKINS[number / BACKS.len() % SKINS.len()];
    let hair = HAIRS[number / (BACKS.len() * SKINS.len()) % HAIRS.len()];
    let colour = |dot: u8| match dot {
        b'h' => hair,
        b's' => skin,
        b'e' => EYES,
        _ => back,
    };
    let wide = FACE.len() * DOT;
    let dots = (0..wide * wide).map(|at| FACE[at / wide / DOT][at % wide / DOT]);
    dots.flat_map(|dot| hex(colour(dot)).into_rgba8()).collect()
}

/// Which face the login name `name` has. It is the same one at every start.
fn number(name: &str) -> usize {
    let mixed = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| {
        (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    // Names that end alike differ in few digits of such a sum until it is mixed once more.
    let mixed = (mixed ^ (mixed >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93);
    ((mixed ^ (mixed >> 32)) % COUNT as u64) as usize
}

/// The face of the account `name`, or the picture that the player chose for it.
pub fn face<'a>(app: &Launcher, name: &str, size: f32) -> Part<'a> {
    if let Some(own) = app.own_picture(name) {
        let picture = if size > SMALL as f32 { &own.large } else { &own.small };
        return image(picture.clone()).width(size).height(size).into();
    }
    let number = number(name);
    let wide = (FACE.len() * DOT) as u32;
    let drawn = ALL[number].get_or_init(|| Handle::from_rgba(wide, wide, pixels(number)));
    image(drawn.clone()).width(size).height(size).into()
}

/// The kinds of pictures that can be chosen, by the ends of their names.
pub const KINDS: [&str; 8] = ["png", "jpg", "jpeg", "jfif", "webp", "bmp", "ico", "tga"];

/// Where the pictures are in the launcher's folder.
const FOLDER: &str = "faces";
/// The width of a picture as it is kept, and of the one for small places: the renderer leaves out
/// pixels where it draws a picture much smaller.
const LARGE: u32 = 192;
const SMALL: u32 = 64;
/// The largest file that is read.
const MOST: u64 = 64 * 1024 * 1024;

/// A picture that the player chose.
#[derive(Debug, Clone)]
pub struct Picture {
    large: Handle,
    small: Handle,
}

impl Picture {
    fn new(picture: &RgbaImage) -> Self {
        let sized = |wide| {
            let sized = imageops::resize(picture, wide, wide, FilterType::Triangle);
            Handle::from_rgba(wide, wide, sized.into_raw())
        };
        Self { large: sized(LARGE), small: sized(SMALL) }
    }
}

/// What the picture for the account `name` of `server` is called. It does not tell who that is.
pub fn key(server: &str, name: &str) -> String {
    files::hex(&Sha256::digest(format!("{server}\n{name}")))[..32].to_owned()
}

fn place(own: &Path, key: &str) -> PathBuf {
    own.join(FOLDER).join(format!("{key}.png"))
}

/// The middle of the picture in `file` as a square, the right way up.
fn square(file: &Path) -> Option<RgbaImage> {
    if fs::metadata(file).ok()?.len() > MOST {
        return None;
    }
    let mut reader = ImageReader::open(file).ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(768 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    // A phone turns its pictures by a note in the file.
    let turned = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    Some(picture.resize_to_fill(LARGE, LARGE, FilterType::Triangle).to_rgba8())
}

/// Keeps the picture in `file` for the account with `key`.
pub fn keep(own: &Path, key: &str, file: &Path) -> Result<Picture, String> {
    let picture = square(file).ok_or_else(|| t!("appearance.no_picture").to_owned())?;
    let to = place(own, key);
    let half = to.with_extension("new");
    let kept = fs::create_dir_all(own.join(FOLDER))
        .and_then(|()| {
            picture.save_with_format(&half, ImageFormat::Png).map_err(std::io::Error::other)
        })
        .and_then(|()| fs::rename(&half, &to));
    kept.map_err(|error| t!("appearance.not_kept", error))?;
    Ok(Picture::new(&picture))
}

pub fn forget(own: &Path, key: &str) -> Result<(), String> {
    match fs::remove_file(place(own, key)) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(t!("appearance.not_removed", error))
        }
        _ => Ok(()),
    }
}

/// The files that are kept in the launcher's folder.
pub fn files(own: &Path) -> Vec<PathBuf> {
    let inside = fs::read_dir(own.join(FOLDER)).into_iter().flatten().flatten();
    let files = inside.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
    let files = files.map(|entry| entry.path());
    files.filter(|file| file.extension().is_some_and(|end| end == "png" || end == "new")).collect()
}

/// Removes the folder of the pictures once it is empty.
pub fn remove_folder(own: &Path) {
    let _ = fs::remove_dir(own.join(FOLDER));
}

/// The pictures that were kept, by their keys.
pub fn load(own: &Path) -> BTreeMap<String, Picture> {
    let read = |file: PathBuf| {
        let key = file.file_stem()?.to_str()?.to_owned();
        let picture = square(&file).filter(|_| file.extension().is_some_and(|end| end == "png"))?;
        Some((key, Picture::new(&picture)))
    };
    files(own).into_iter().filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_its_face_and_names_differ() {
        assert_eq!(pixels(0).len(), 120 * 120 * 4);
        assert_eq!(number("nw_7dcd119ff6320062"), number("nw_7dcd119ff6320062"));
        let mut faces: Vec<usize> = (0..6).map(|at| number(&format!("nw_{at}"))).collect();
        faces.sort_unstable();
        faces.dedup();
        assert_eq!(faces.len(), 6);
    }

    #[test]
    fn every_kind_of_picture_is_taken() {
        let own = tempfile::tempdir().unwrap();
        let picture = ::image::RgbImage::from_fn(200, 100, |x, _| {
            ::image::Rgb(if (50..150).contains(&x) { [200, 40, 40] } else { [0, 0, 0] })
        });
        for kind in KINDS.into_iter().filter(|kind| *kind != "jfif") {
            let file = own.path().join(format!("One.{kind}"));
            // Icons have four parts to each dot.
            DynamicImage::from(picture.clone())
                .to_rgba8()
                .save(&file)
                .or_else(|_| picture.save(&file))
                .unwrap();
            // The content counts, not the name.
            let other = own.path().join(format!("{kind}.dat"));
            fs::copy(&file, &other).unwrap();
            // Nothing at the start of this kind tells what it is.
            let file = if kind == "tga" { file } else { other };
            let made = square(&file).unwrap_or_else(|| panic!("{kind}"));
            assert_eq!(made.dimensions(), (LARGE, LARGE), "{kind}");
            let corner = made.get_pixel(4, 4);
            assert!(corner[0] > 180 && corner[1] < 60, "{kind}: the middle is kept, {corner:?}");
        }
    }
}
