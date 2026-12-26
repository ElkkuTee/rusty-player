use std::cell::Cell;

use gpui::{AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, Window};

thread_local! {
    static PERCENT: Cell<u16> = const { Cell::new(100) };
    static TEXT: Cell<u16> = const { Cell::new(100) };
    static HERE: Cell<f32> = const { Cell::new(1.) };
}

pub fn set(percent: u16, text: u16) -> bool {
    let sizes = PERCENT.replace(percent) != percent;
    let letters = TEXT.replace(text) != text;
    sizes || letters
}

pub fn px(design: f32) -> Pixels {
    scale(design * HERE.get(), PERCENT.get())
}

pub fn letters(design: f32) -> Pixels {
    px(design * f32::from(TEXT.get()) / 100.)
}

pub fn unpx(screen: Pixels) -> f32 {
    unscale(screen, PERCENT.get())
}

pub fn within<T>(by: f32, draw: impl FnOnce() -> T) -> T {
    let before = HERE.replace(by);
    let drawn = draw();
    HERE.set(before);
    drawn
}

pub struct Scaled {
    by: f32,
    inside: AnyElement,
}

pub fn scaled(by: f32, inside: impl IntoElement) -> Scaled {
    Scaled { by, inside: inside.into_any_element() }
}

impl Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (within(self.by, || self.inside.request_layout(window, cx)), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        within(self.by, || self.inside.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        within(self.by, || self.inside.paint(window, cx));
    }
}

fn scale(design: f32, percent: u16) -> Pixels {
    gpui::px(design * f32::from(percent) / 100.)
}

fn unscale(screen: Pixels, percent: u16) -> f32 {
    f32::from(screen) * 100. / f32::from(percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_scale_and_measurements_come_back() {
        for (percent, shown) in [(90, 45.), (100, 50.), (115, 57.5)] {
            assert_eq!(scale(50., percent), gpui::px(shown));
            assert!((unscale(scale(50., percent), percent) - 50.).abs() < 1e-3);
        }
    }

    #[test]
    fn one_part_can_have_its_own_size() {
        assert_eq!(within(1.4, || px(10.)), gpui::px(14.));
        assert_eq!(px(10.), gpui::px(10.));
    }
}
