//! A picture that covers its place. The software renderer scales all of a picture again for each
//! part of the window that is new, so this one is in tiles, and only those behind that part are.
//! The launcher's own is a scene with the logo over it, which fits a place of any shape.

use std::sync::{Arc, LazyLock};

use iced::advanced::image::{Handle, Image, Renderer as _};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Layout, layout, mouse, renderer};
use iced::{Element, Length, Rectangle, Renderer, Size, Theme};
use image::{GenericImageView, RgbaImage};

use crate::look;

/// The width and height of a tile.
const TILE: u32 = 64;

#[derive(Debug, Clone)]
pub enum Banner {
    One(Arc<Tiles>),
    /// The launcher's own.
    Own,
}

#[derive(Debug)]
pub struct Tiles {
    size: Size,
    /// Where each one is in the picture.
    tiles: Vec<(Rectangle, Handle)>,
}

/// A picture larger than any place needs, and what of it has to be seen.
struct Scene {
    tiles: LazyLock<Option<Tiles>>,
    seen: Rectangle,
    logo: Rectangle,
}

/// The castle and the tower at the sides of the logo, and both under it.
static SCENES: [Scene; 2] = [
    Scene {
        tiles: LazyLock::new(|| own(include_bytes!("../assets/banner-wide.webp"))),
        seen: at(485.0, 131.0, 1190.0, 267.0),
        logo: at(817.0, 159.8, 526.0, 209.4),
    },
    Scene {
        tiles: LazyLock::new(|| own(include_bytes!("../assets/banner-tall.webp"))),
        seen: at(400.0, 358.0, 1000.0, 667.0),
        logo: at(453.0, 375.0, 894.0, 356.0),
    },
];

static LOGO: LazyLock<Option<Tiles>> = LazyLock::new(|| own(include_bytes!("../assets/logo.png")));

const fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle { x, y, width, height }
}

fn own(bytes: &[u8]) -> Option<Tiles> {
    look::pixels(bytes, 4096, 4096).map(|picture| Tiles::new(&picture))
}

impl Scene {
    /// The scale at which all that has to be seen fits `bounds`.
    fn fits(&self, bounds: Rectangle) -> f32 {
        (bounds.width / self.seen.width).min(bounds.height / self.seen.height)
    }

    /// Where a picture of `size` and the logo go, so that the first covers `bounds` and what has
    /// to be seen is in their middle.
    fn places(&self, size: Size, bounds: Rectangle) -> (Rectangle, Rectangle) {
        let fits = self.fits(bounds);
        // Drawing moves it by up to a pixel of its own, so it is that much larger.
        let covers = |place: f32, all: f32| place / (all - 1.0);
        let scale = fits.max(covers(bounds.width, size.width));
        let scale = scale.max(covers(bounds.height, size.height));
        let start = |from: f32, place: f32, seen: f32, most: f32, all: f32| {
            let start = from + (place - most * scale) / 2.0 - seen * scale;
            start.clamp(from + place - all * scale, from)
        };
        let Rectangle { x, y, width, height } = self.seen;
        let x = start(bounds.x, bounds.width, x, width, size.width);
        let y = start(bounds.y, bounds.height, y, height, size.height);
        let (wide, high) = (self.logo.width * fits, self.logo.height * fits);
        let middle = self.logo.center();
        let logo = Rectangle {
            x: (x + middle.x * scale - wide / 2.0).clamp(bounds.x, bounds.x + bounds.width - wide),
            y: (y + middle.y * scale - high / 2.0).clamp(bounds.y, bounds.y + bounds.height - high),
            width: wide,
            height: high,
        };
        (Rectangle { x, y, width: size.width * scale, height: size.height * scale }, logo)
    }
}

/// The scene that suits the shape of `bounds`.
fn scene(bounds: Rectangle) -> &'static Scene {
    let [wide, tall] = &SCENES;
    if bounds.width >= bounds.height * 2.58 { wide } else { tall }
}

impl Banner {
    pub fn new(picture: &RgbaImage) -> Self {
        Self::One(Arc::new(Tiles::new(picture)))
    }

    /// The launcher's own, for a server that has none.
    pub fn own() -> Option<Self> {
        LOGO.is_some().then_some(Self::Own)
    }
}

impl Tiles {
    fn new(picture: &RgbaImage) -> Self {
        let (width, height) = picture.dimensions();
        let mut tiles = Vec::new();
        for y in (0..height).step_by(TILE as usize) {
            for x in (0..width).step_by(TILE as usize) {
                let (wide, high) = (TILE.min(width - x), TILE.min(height - y));
                let tile = picture.view(x, y, wide, high).to_image();
                if tile.pixels().all(|pixel| pixel[3] == 0) {
                    continue;
                }
                let at = Rectangle { x, y, width: wide, height: high };
                tiles.push((at.into(), Handle::from_rgba(wide, high, tile.into_raw())));
            }
        }
        Self { size: Size::new(width as f32, height as f32), tiles }
    }

    /// Draws those that are in `bounds`, with the corner of the picture at `x` and `y` in its own
    /// pixels, each `scale` large.
    fn draw(&self, renderer: &mut Renderer, bounds: Rectangle, (scale, x, y): (f32, f32, f32)) {
        for (at, tile) in &self.tiles {
            let place = Rectangle {
                x: whole(x + at.x) * scale,
                y: whole(y + at.y) * scale,
                width: at.width * scale,
                height: at.height * scale,
            };
            if place.intersects(&bounds) {
                renderer.draw_image(Image::new(tile.clone()), place, bounds);
            }
        }
    }
}

/// The scale at which a picture of `size` covers `bounds`, and its corner then, in its own pixels.
fn covers(size: Size, bounds: Rectangle) -> (f32, f32, f32) {
    let scale = (bounds.width / size.width).max(bounds.height / size.height);
    let start = |from: f32, place: f32, own: f32| from + (place - own * scale) / 2.0;
    let x = start(bounds.x, bounds.width, size.width);
    let y = start(bounds.y, bounds.height, size.height);
    (scale, (x / scale).floor(), (y / scale).floor())
}

/// The renderer puts a picture on whole pixels of its own and cuts the rest off, so a little more
/// keeps it on `at` when the scale does not divide evenly. With much more, the renderer would take
/// a tile to begin later than it does, and leave it out where only its edge is new.
fn whole(at: f32) -> f32 {
    at + 0.01f32.copysign(at)
}

impl<Message> Widget<Message, Theme, Renderer> for Banner {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let own = match self {
            Self::One(tiles) => return tiles.draw(renderer, bounds, covers(tiles.size, bounds)),
            Self::Own => scene(bounds),
        };
        let Some(tiles) = own.tiles.as_ref() else { return };
        let (place, logo) = own.places(tiles.size, bounds);
        let corner = |place: Rectangle, size: Size| {
            let scale = place.width / size.width;
            (scale, (place.x / scale).floor(), (place.y / scale).floor())
        };
        tiles.draw(renderer, bounds, corner(place, tiles.size));
        if let Some(tiles) = LOGO.as_ref() {
            tiles.draw(renderer, bounds, corner(logo, tiles.size));
        }
    }
}

impl<'a, Message: 'a> From<Banner> for Element<'a, Message> {
    fn from(banner: Banner) -> Self {
        Self::new(banner)
    }
}

#[cfg(test)]
mod tests {
    use iced::ContentFit;
    use iced::widget::image as whole_picture;

    use super::*;
    use crate::keys::tests::Window;
    use crate::look;

    #[test]
    fn no_line_shows_between_its_tiles() {
        use iced::widget::stack;
        let theme = look::theme(&look::DARK);
        for (shape, wide) in [(1.0, 1300.0), (1.25, 1111.0), (1.5, 1280.0), (1.75, 900.0)] {
            let falls = crate::scene::scene(&crate::seasons::ALL[0], false, false, true);
            let board = stack![Banner::new(&slope())].push(falls);
            let mut window = Window::<()>::new(board, Size::new(wide, 500.0));
            let (_, parts, stray) = window.frames(&theme, shape, 12);
            assert!(parts > 1);
            assert_eq!(stray, 0, "at {shape}");
        }
    }

    /// Runs over the whole width and height, so that a tile out of its place shows.
    fn slope() -> RgbaImage {
        RgbaImage::from_fn(300, 200, |x, y| {
            image::Rgba([(x * 255 / 299) as u8, (y * 255 / 199) as u8, 90, 255])
        })
    }

    #[test]
    fn its_tiles_look_like_the_whole_picture() {
        let theme = look::theme(&look::DARK);
        let picture = slope();
        for (wide, high) in [(300.0, 200.0), (820.0, 300.0), (411.0, 733.0), (1531.0, 600.0)] {
            let size = Size::new(wide, high);
            let tiles = Window::<()>::new(Banner::new(&picture), size).picture(&theme);
            let handle = Handle::from_rgba(300, 200, picture.as_raw().clone());
            let whole = whole_picture(handle).content_fit(ContentFit::Cover);
            let whole = whole.width(Length::Fill).height(Length::Fill);
            let whole = Window::<()>::new(whole, size).picture(&theme);
            let most = tiles.iter().zip(&whole).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(most.unwrap() <= 3, "{most:?} at {wide} by {high}");
        }
    }

    /// From a line over a high page to the banner of a high window.
    const PLACES: [(f32, f32); 11] = [
        (820.0, 156.0),
        (1908.0, 176.0),
        (820.0, 192.0),
        (1728.0, 311.0),
        (1400.0, 436.0),
        (1908.0, 611.0),
        (1908.0, 827.0),
        (820.0, 372.0),
        (950.0, 830.0),
        (820.0, 1130.0),
        (3440.0, 1200.0),
    ];

    #[test]
    fn all_of_its_own_shows_in_any_place() {
        for (width, height) in PLACES {
            let bounds = at(180.0, 48.0, width, height);
            let scene = scene(bounds);
            let size = scene.tiles.as_ref().unwrap().size;
            let (place, logo) = scene.places(size, bounds);
            let scale = place.width / size.width;
            assert!((place.height / size.height - scale).abs() < 0.001, "stretched");
            assert!((logo.width / logo.height - 1788.0 / 712.0).abs() < 0.01, "stretched");
            let seen = Rectangle {
                x: place.x + scene.seen.x * scale,
                y: place.y + scene.seen.y * scale,
                width: scene.seen.width * scale,
                height: scene.seen.height * scale,
            };
            let fits = |inner: Rectangle, outer: Rectangle| inner.is_within(&outer.expand(0.1));
            assert!(fits(logo, bounds), "the logo at {width} by {height}");
            assert!(fits(bounds, place), "the scene at {width} by {height}");
            // The scene ends at the sides of a place that is hardly more than a line.
            assert!(
                fits(seen, bounds) || width > 7.0 * height,
                "the castle at {width} by {height}"
            );
        }
    }

    #[test]
    fn no_line_shows_in_its_own() {
        use iced::widget::stack;
        let theme = look::theme(&look::DARK);
        for (shape, (wide, high)) in [(1.0, PLACES[4]), (1.25, PLACES[3]), (0.95, PLACES[8])] {
            let falls = crate::scene::scene(&crate::seasons::ALL[0], false, false, true);
            let board = stack![Banner::Own].push(falls);
            let mut window = Window::<()>::new(board, Size::new(wide, high));
            let (_, _, stray) = window.frames(&theme, shape, 8);
            assert_eq!(stray, 0, "at {shape}");
        }
        for (wide, high) in PLACES {
            let mut window = Window::<()>::new(Banner::Own, Size::new(wide, high));
            window.save(&theme, &format!("banner-{wide}-{high}"));
        }
    }
}
