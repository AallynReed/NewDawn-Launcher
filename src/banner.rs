//! A picture that covers its place. The software renderer scales all of a picture again for each
//! part of the window that is new, so this one is in tiles, and only those behind that part are.

use std::sync::Arc;

use iced::advanced::image::{Handle, Image, Renderer as _};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Layout, layout, mouse, renderer};
use iced::{Element, Length, Rectangle, Renderer, Size, Theme};
use image::{GenericImageView, RgbaImage};

/// The width and height of a tile.
const TILE: u32 = 64;

#[derive(Debug, Clone)]
pub struct Banner(Arc<Tiles>);

#[derive(Debug)]
struct Tiles {
    size: Size,
    /// Where each one is in the picture.
    tiles: Vec<(Rectangle, Handle)>,
}

impl Banner {
    pub fn new(picture: &RgbaImage) -> Self {
        let (width, height) = picture.dimensions();
        let mut tiles = Vec::new();
        for y in (0..height).step_by(TILE as usize) {
            for x in (0..width).step_by(TILE as usize) {
                let (wide, high) = (TILE.min(width - x), TILE.min(height - y));
                let tile = picture.view(x, y, wide, high).to_image();
                let at = Rectangle { x, y, width: wide, height: high };
                tiles.push((at.into(), Handle::from_rgba(wide, high, tile.into_raw())));
            }
        }
        Self(Arc::new(Tiles { size: Size::new(width as f32, height as f32), tiles }))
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
        let (scale, x, y) = covers(self.0.size, bounds);
        for (at, tile) in &self.0.tiles {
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
}
