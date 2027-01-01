//! A colour wheel: the hue goes around it, and the middle is white.

use std::f32::consts::TAU;
use std::sync::LazyLock;

use iced::advanced::image::{Handle, Image, Renderer as _};
use iced::advanced::renderer::{Quad, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Layout, Shell, layout, mouse, renderer};
use iced::border::Radius;
use iced::{
    Background, Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme,
};

/// The width of the wheel.
const WIDE: f32 = 168.0;
/// The width of the ring around the colour picked.
const RING: f32 = 16.0;

/// The colour with this hue, so much of it and so bright, each from 0 to 1.
pub fn colour_of((hue, much, bright): (f32, f32, f32)) -> Color {
    let one = |n: f32| {
        let k = (n + hue * 6.0) % 6.0;
        bright - bright * much * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    Color::from_rgb(one(5.0), one(3.0), one(1.0))
}

/// The hue of `colour`, how much of it and how bright, each from 0 to 1.
pub fn parts_of(colour: Color) -> (f32, f32, f32) {
    let Color { r, g, b, .. } = colour;
    let bright = r.max(g).max(b);
    let span = bright - r.min(g).min(b);
    if span <= 0.0 {
        return (0.0, 0.0, bright);
    }
    let hue = if bright == r {
        ((g - b) / span).rem_euclid(6.0)
    } else if bright == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    (hue / 6.0, span / bright, bright)
}

/// The hue and how much of it at `x` and `y` from the middle, the edge being at 1.
fn at(x: f32, y: f32) -> (f32, f32) {
    ((y.atan2(x) / TAU).rem_euclid(1.0), x.hypot(y).min(1.0))
}

static PICTURE: LazyLock<Handle> = LazyLock::new(|| {
    let wide = WIDE as u32 * 2;
    let half = wide as f32 / 2.0;
    let mut pixels = Vec::with_capacity((wide * wide * 4) as usize);
    for y in 0..wide {
        for x in 0..wide {
            let (x, y) = (x as f32 + 0.5 - half, y as f32 + 0.5 - half);
            let (hue, much) = at(x / half, y / half);
            let edge = (half - x.hypot(y)).clamp(0.0, 1.0);
            let colour = Color { a: edge, ..colour_of((hue, much, 1.0)) };
            pixels.extend(colour.into_rgba8());
        }
    }
    Handle::from_rgba(wide, wide, pixels)
});

pub struct Wheel<Message> {
    picked: (f32, f32),
    on_pick: fn(f32, f32) -> Message,
    on_done: Option<Message>,
}

impl<Message> Wheel<Message> {
    pub fn new(picked: (f32, f32), on_pick: fn(f32, f32) -> Message) -> Self {
        Self { picked, on_pick, on_done: None }
    }

    /// What is sent when the mouse lets go of it.
    pub fn on_done(mut self, message: Message) -> Self {
        self.on_done = Some(message);
        self
    }
}

/// Whether the mouse holds it.
#[derive(Default)]
struct Held(bool);

fn picked(bounds: Rectangle, mouse: Point) -> (f32, f32) {
    let middle = bounds.center();
    let half = bounds.width / 2.0;
    at((mouse.x - middle.x) / half, (mouse.y - middle.y) / half)
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Wheel<Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Held>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Held::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(WIDE), Length::Fixed(WIDE))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(WIDE, WIDE))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let Held(held) = tree.state.downcast_mut();
        let bounds = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(mouse) = cursor.position_over(bounds) else { return };
                if mouse.distance(bounds.center()) > WIDE / 2.0 {
                    return;
                }
                *held = true;
                let (hue, much) = picked(bounds, mouse);
                shell.publish((self.on_pick)(hue, much));
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if *held => {
                if let Some(mouse) = cursor.land().position() {
                    let (hue, much) = picked(bounds, mouse);
                    shell.publish((self.on_pick)(hue, much));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if *held => {
                *held = false;
                if let Some(done) = &self.on_done {
                    shell.publish(done.clone());
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        match cursor.is_over(layout.bounds()) {
            true => mouse::Interaction::Crosshair,
            false => mouse::Interaction::default(),
        }
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(seen) = bounds.intersection(viewport) else { return };
        renderer.draw_image(Image::new(PICTURE.clone()), bounds, seen);
        let (hue, much) = self.picked;
        let (sin, cos) = (hue * TAU).sin_cos();
        let far = much * bounds.width / 2.0;
        let middle = bounds.center();
        let ring = |wide: f32, colour: Color, fill: Color| {
            let corner =
                Point::new(middle.x + cos * far - wide / 2.0, middle.y + sin * far - wide / 2.0);
            let border = Border { color: colour, width: 2.0, radius: Radius::from(wide / 2.0) };
            let bounds = Rectangle::new(corner, Size::new(wide, wide));
            (Quad { bounds, border, ..Quad::default() }, Background::Color(fill))
        };
        // Pictures are drawn over what else is in their layer.
        renderer.with_layer(*viewport, |renderer| {
            for (quad, fill) in [
                ring(RING + 4.0, Color::BLACK, Color::BLACK),
                ring(RING, Color::WHITE, colour_of((hue, much, 1.0))),
            ] {
                renderer.fill_quad(quad, fill);
            }
        });
    }
}

impl<'a, Message: Clone + 'a> From<Wheel<Message>> for Element<'a, Message> {
    fn from(wheel: Wheel<Message>) -> Self {
        Self::new(wheel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::hex;

    #[test]
    fn a_colour_and_its_parts_are_the_same() {
        for number in [0xff0000, 0x00ff00, 0x0000ff, 0xffc526, 0x4a1fa3, 0x808080, 0, 0xffffff] {
            let colour = hex(number);
            let back = colour_of(parts_of(colour));
            assert_eq!(back.into_rgba8(), colour.into_rgba8(), "{number:06x}");
        }
    }

    #[test]
    fn the_mouse_picks_what_it_is_on() {
        let bounds = Rectangle::new(Point::new(10.0, 10.0), Size::new(WIDE, WIDE));
        let middle = bounds.center();
        assert_eq!(picked(bounds, middle).1, 0.0);
        let right = picked(bounds, Point::new(middle.x + WIDE / 2.0, middle.y));
        assert_eq!(right, (0.0, 1.0), "red is at the right");
        let far = picked(bounds, Point::new(middle.x, middle.y + 500.0));
        assert_eq!(far, (0.25, 1.0), "outside it the edge counts");
    }
}
