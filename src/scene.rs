//! What a season puts on the board and over the banner: land of blocks, and slow snow or leaves.
//! It moves only while it is told to.

use std::time::{Duration, Instant};

use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, layout, mouse, renderer};
use iced::gradient::{ColorStop, Linear};
use iced::{Background, Color, Element, Event, Length, Rectangle, Renderer, Size, Theme, window};

use crate::look::mix;
use crate::seasons::{Falls, Season};

const FRAME: Duration = Duration::from_millis(33);
/// Over a picture, which costs far more to draw again.
const OVER_PICTURE: Duration = Duration::from_millis(60);
/// The pixels from which on a scene takes half as many steps, as each one costs more.
const LARGE: f32 = 2_000_000.0;
const PIECES: u32 = 64;
/// The width of a block of land.
const BLOCK: f32 = 40.0;

pub struct Scene {
    season: &'static Season,
    /// Whether there is land below; a picture has its own.
    land: bool,
    light: bool,
    moves: bool,
}

/// The scene of `season`, which `moves` or stands still.
pub fn scene<'a, Message: 'a>(
    season: &'static Season,
    land: bool,
    light: bool,
    moves: bool,
) -> Element<'a, Message> {
    Element::new(Scene { season, land, light, moves })
}

#[derive(Default)]
struct State {
    /// How long it has moved, in seconds, and when that was last counted.
    moved: f32,
    last: Option<Instant>,
    /// Counts the steps, up to [`STEPS`].
    step: u8,
}

/// More than the pictures that a window has in turn, as each step is drawn over an older one.
const STEPS: u8 = 5;

/// The layer that all is drawn in. The renderer draws all the land again for each part that is
/// new. Where the layer is another one than before, all of it is one part, and not each piece its
/// own. Two of them together are all of `bounds`, as what is only partly in a part costs more.
fn layer(bounds: Rectangle, step: u8) -> Rectangle {
    let (none, little) = (iced::Padding::ZERO, 0.01);
    bounds.shrink(match step {
        1 => none.top(little),
        2 => none.right(little),
        3 => none.bottom(little),
        4 => none.left(little),
        _ => none,
    })
}

/// A number from 0 to 1 that is always the same for `n`.
fn chance(n: u32) -> f32 {
    let mut n = n.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    n = (n ^ (n >> 15)).wrapping_mul(0x85eb_ca6b);
    ((n ^ (n >> 13)) & 0xffff) as f32 / 65_535.0
}

/// Where the piece `n` is after `moved` seconds, and how large.
fn piece(falls: &Falls, n: u32, moved: f32, bounds: Rectangle) -> Rectangle {
    let own = |k| chance(n * 4 + k);
    let size = falls.size * (0.6 + 0.7 * own(0));
    let speed = falls.speed * (0.6 + 0.8 * own(1));
    let way = bounds.height + size;
    let down = (own(2) * way + moved * speed) % way;
    let sway = (moved * 0.6 + own(3) * std::f32::consts::TAU).sin() * falls.sway;
    let across = (own(3) * bounds.width + sway).rem_euclid(bounds.width);
    Rectangle::new(
        iced::Point::new(bounds.x + across, bounds.y + down - size),
        Size::new(size.round(), size.round()),
    )
}

/// `piece` on whole pixels, with its first and last line as faint as it leaves them: what falls
/// slowly would jump from line to line, and a piece between pixels can leave a line of the picture
/// behind it out.
fn soft(piece: Rectangle, colour: Color) -> (Rectangle, Linear) {
    let (y, rest) = (piece.y.floor(), piece.y - piece.y.floor());
    let height = piece.height + 1.0;
    let stop = |line: f32, seen: f32| (line / height, Color { a: colour.a * seen, ..colour });
    let stops =
        [stop(0.5, 1.0 - rest), stop(1.5, 1.0), stop(height - 1.5, 1.0), stop(height - 0.5, rest)];
    let stops = stops.map(|(offset, color)| ColorStop { offset, color });
    let place = Rectangle { x: piece.x.round(), y, width: piece.width, height };
    (place, Linear::new(iced::Radians::PI).add_stops(stops))
}

impl<Message> Widget<Message, Theme, Renderer> for Scene {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else { return };
        let state = tree.state.downcast_mut::<State>();
        if !self.moves || self.season.falls.is_none() {
            state.last = None;
            return;
        }
        let frame = if self.land { FRAME } else { OVER_PICTURE };
        let frame = if layout.bounds().area() < LARGE { frame } else { 2 * frame };
        if let Some(last) = state.last {
            // After a pause it goes on from where it was.
            state.moved += now.duration_since(last).min(2 * frame).as_secs_f32();
        }
        state.last = Some(*now);
        state.step = (state.step + 1) % STEPS;
        shell.request_redraw_at(*now + frame);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<State>();
        let layer = if self.land { layer(bounds, state.step) } else { bounds };
        let block = |renderer: &mut Renderer, bounds, colour: Background| {
            renderer.fill_quad(renderer::Quad { bounds, ..renderer::Quad::default() }, colour);
        };
        renderer.with_layer(layer, |renderer| {
            if self.land {
                let dim = if self.light { 0.0 } else { 0.25 };
                let night = |colour| mix(colour, Color::BLACK, dim);
                let columns = (bounds.width / BLOCK).ceil() as u32;
                for n in 0..columns {
                    // Two slow waves make hills, which end on whole steps.
                    let at = n as f32;
                    let hill = (at * 0.42).sin() + (at * 0.17 + 1.0).sin();
                    let (height, top, under) = (34.0 + (hill * 1.5).round() * 8.0, 8.0, 12.0);
                    let layers = [(0.0, top), (top, under), (top + under, height)];
                    for ((from, tall), colour) in layers.into_iter().zip(self.season.land) {
                        let part = Rectangle {
                            x: bounds.x + at * BLOCK,
                            y: bounds.y + bounds.height - height + from,
                            width: BLOCK,
                            height: tall,
                        };
                        let shade = mix(night(colour), Color::BLACK, 0.06 * chance(n));
                        block(renderer, part, shade.into());
                    }
                }
            }
            if let Some(falls) = &self.season.falls {
                let moved = state.moved;
                for n in 0..PIECES {
                    let colour = falls.colours[n as usize % falls.colours.len()];
                    let colour = Color { a: 0.75 + 0.25 * chance(n + 900), ..colour };
                    let (place, colours) = soft(piece(falls, n, moved, bounds), colour);
                    block(renderer, place, colours.into());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::tests::Window;
    use crate::look;
    use crate::seasons::ALL;

    #[test]
    fn it_moves_only_when_told_to() {
        let size = Size::new(400.0, 200.0);
        let theme = look::theme(&look::DARK);
        let frames = |moves| {
            let mut window = Window::<()>::new(scene(&ALL[0], true, false, moves), size);
            let first = window.picture(&theme);
            let next = window.next_frame();
            std::thread::sleep(3 * FRAME);
            (next, first == window.picture(&theme))
        };
        assert_eq!(frames(false), (false, true));
        assert_eq!(frames(true), (true, false));
    }

    #[test]
    #[ignore = "a measurement, not a check"]
    fn a_frame_costs_little() {
        use iced::widget::stack;
        let theme = look::theme(&look::DARK);
        for (wide, high) in [(950.0, 830.0), (1920.0, 1000.0), (2560.0, 1300.0)] {
            for land in [false, true] {
                let below: iced::Element<'_, ()> = match land {
                    true => iced::widget::container(iced::widget::space())
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .style(look::filled(look::BOARD))
                        .into(),
                    false => look::own_banner().unwrap().into(),
                };
                let board = stack![below, scene(&ALL[0], land, false, true)];
                let mut window = Window::<()>::new(board, Size::new(wide, high));
                println!("{wide} by {high}, land {land}: {:?}", window.frames(&theme, 1.0, 20));
            }
        }
    }

    #[test]
    fn what_falls_is_on_whole_pixels_with_soft_ends() {
        let falls = ALL[0].falls.as_ref().unwrap();
        let bounds = Rectangle::new(iced::Point::new(180.0, 0.0), Size::new(900.0, 400.0));
        for n in 0..PIECES {
            let piece = piece(falls, n, n as f32 * 0.37, bounds);
            let (place, colours) = soft(piece, Color::WHITE);
            let Rectangle { x, y, width, height } = place;
            assert!([x, y, width, height].iter().all(|at| at.fract() == 0.0), "{place:?}");
            let stops: Vec<_> = colours.stops.iter().flatten().collect();
            assert_eq!(stops.len(), 4, "{height}");
            let (first, last) = (stops[0].color.a, stops[3].color.a);
            assert!((first + last - 1.0).abs() < 0.001 && (last - (piece.y - y)).abs() < 0.001);
        }
    }

    #[test]
    fn a_step_is_another_layer_than_those_shortly_before() {
        let bounds = Rectangle::new(iced::Point::new(0.0, 48.0), Size::new(1920.0, 1400.0));
        for step in 0..STEPS {
            for ago in 1..4 {
                let before = layer(bounds, (step + STEPS - ago) % STEPS);
                assert_ne!(layer(bounds, step), before, "{step}, {ago} before");
                assert_eq!(layer(bounds, step).union(&before), bounds);
            }
        }
    }

    #[test]
    fn pieces_stay_over_the_banner() {
        let bounds = Rectangle::new(iced::Point::new(10.0, 48.0), Size::new(900.0, 300.0));
        for season in ALL.iter().filter(|season| season.falls.is_some()) {
            let falls = season.falls.unwrap();
            for n in 0..PIECES {
                for moved in [0.0, 7.3, 4000.0] {
                    let at = piece(&falls, n, moved, bounds);
                    assert!(at.x >= 10.0 && at.x <= 910.0 && at.y >= 30.0 && at.y <= 349.0);
                }
            }
        }
    }
}
