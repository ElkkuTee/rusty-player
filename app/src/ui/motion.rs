use std::time::Duration;

use gpui::{Animation, AnimationExt, AnyElement, App, Div, ElementId, IntoElement, ParentElement, RenderOnce, Rgba, SpringAnimation, SpringConfig, Styled, Window, div, prelude::*};

use super::touch::Near;
use super::zoom::px;

const QUICK: SpringConfig = SpringConfig::new(900., 60., 1.);
const STEPS: f32 = 100.;
const LIFT: f32 = 2.;
const PAGE_IN: Duration = Duration::from_millis(240);
const PAGE_RISE: f32 = 6.;

#[derive(IntoElement)]
pub(super) struct Over {
    id: ElementId,
    frame: Div,
    draw: Box<dyn FnOnce(f32) -> AnyElement>,
}

pub(super) fn over(id: impl Into<ElementId>, frame: Div, draw: impl FnOnce(f32) -> AnyElement + 'static) -> Over {
    Over { id: id.into(), frame, draw: Box::new(draw) }
}

impl RenderOnce for Over {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let near = window.use_keyed_state((self.id.clone(), "over"), cx, |_, _| Near::default());
        let target = if *near.read(cx) == Near::default() { 0. } else { STEPS };
        let feel = engine::mobile().then(|| super::touch::feel(&near));
        let draw = self.draw;
        self.frame
            .id(self.id.clone())
            .on_hover(move |now, window, cx| {
                // Where a finger was last is no place that anything points at.
                let on = *now && !window.last_input_was_touch();
                near.update(cx, |near, cx| {
                    if near.mouse != on {
                        near.mouse = on;
                        cx.notify();
                    }
                })
            })
            .children(feel)
            .with_spring((self.id, "ease"), SpringAnimation::new(QUICK).to(gpui::px(target)), move |el, at| {
                el.child(draw((f32::from(at) / STEPS).clamp(0., 1.)))
            })
    }
}

pub(super) fn halo(id: impl Into<ElementId>, colour: Rgba, radius: f32) -> Over {
    over((id.into(), "halo"), div().absolute().inset_0(), move |t| {
        div().size_full().rounded(px(radius)).bg(colour.opacity(t)).into_any_element()
    })
}

pub(super) fn lift(id: impl Into<ElementId>, el: impl IntoElement) -> Over {
    let el = el.into_any_element();
    over((id.into(), "lift"), div(), move |t| div().relative().top(px(-LIFT * t)).child(el).into_any_element())
}

pub(super) fn page_in(frame: Div, seq: usize) -> impl IntoElement {
    let ease = |t: f32| 1. - (1. - t).powi(3);
    frame.relative().with_animation(("page-in", seq), Animation::new(PAGE_IN).with_easing(ease), |el, t| el.opacity(t).top(px((1. - t) * PAGE_RISE)))
}

const DRIFT: Duration = Duration::from_millis(900);

struct Drift {
    from: Rgba,
    to: Rgba,
    seq: usize,
}

#[derive(IntoElement)]
pub(super) struct Blend {
    id: &'static str,
    colour: Rgba,
    draw: Box<dyn Fn(Rgba) -> AnyElement>,
}

pub(super) fn blend(id: &'static str, colour: Rgba, draw: impl Fn(Rgba) -> AnyElement + 'static) -> Blend {
    Blend { id, colour, draw: Box::new(draw) }
}

impl RenderOnce for Blend {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, colour, draw } = self;
        let drift = window.use_keyed_state(id, cx, |_, _| Drift { from: colour, to: colour, seq: 0 });
        let (from, to, seq) = drift.update(cx, |d, _| {
            if d.to != colour {
                *d = Drift { from: d.to, to: colour, seq: d.seq + 1 };
            }
            (d.from, d.to, d.seq)
        });
        div().absolute().inset_0().with_animation((id, seq), Animation::new(DRIFT), move |el, t| el.child(draw(super::theme::mix(from, to, t))))
    }
}
