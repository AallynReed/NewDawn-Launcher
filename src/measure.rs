//! Tells how large the window is. How large all is drawn follows from that, so the size comes from
//! where both are known at the same moment: a size that iced tells later may be in units of before.

use std::cell::Cell;

use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Layout, Shell, layout, mouse, renderer};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme};

/// Lies under the whole page and says each new size of the window with `told`. `scale` is how
/// large all is drawn.
pub fn measure<'a, Message: 'a>(
    scale: &'a Cell<f32>,
    told: fn(Size) -> Message,
) -> Element<'a, Message> {
    Element::new(Measure { scale, told })
}

struct Measure<'a, Message> {
    scale: &'a Cell<f32>,
    told: fn(Size) -> Message,
}

impl<Message> Widget<Message, Theme, Renderer> for Measure<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Size>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Size::ZERO)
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
        _: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let last = tree.state.downcast_mut::<Size>();
        let size = layout.bounds().size() * self.scale.get();
        if (size.width - last.width).abs() > 0.5 || (size.height - last.height).abs() > 0.5 {
            *last = size;
            shell.publish((self.told)(size));
        }
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }
}
