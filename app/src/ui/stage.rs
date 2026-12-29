use std::time::Duration;

use gpui::{App, Bounds, Context, DisplayId, Entity, IntoElement, ParentElement, Pixels, Render, StyleRefinement, Styled, Task, Window, WindowBounds, div, point, prelude::*, px, size};

use super::shell::Shell;
use super::sky::Sky;
use super::theme;
use engine::backend::Backend;
use engine::store::{Placed, Prefs};

const USUAL: (f32, f32) = (1280., 800.);
pub const LEAST: (f32, f32) = (1100., 640.);
const SETTLED: Duration = Duration::from_millis(600);

fn fits(at: &Placed, screens: &[Bounds<Pixels>]) -> Option<(usize, Bounds<Pixels>)> {
    let bounds = Bounds { origin: point(px(at.x), px(at.y)), size: size(px(at.w.max(LEAST.0)), px(at.h.max(LEAST.1))) };
    let top = point(bounds.center().x, bounds.top() + px(20.));
    let screen = screens.iter().position(|s| s.contains(&bounds.center()))?;
    screens.iter().any(|s| s.contains(&top)).then_some((screen, bounds))
}

pub fn last_place(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    if let Some((wide, tall)) = engine::pretend().filter(|_| engine::mobile()) {
        return (WindowBounds::Windowed(Bounds::centered(None, size(px(wide), px(tall)), cx)), None);
    }
    let displays = cx.displays();
    let screens: Vec<_> = displays.iter().map(|d| d.bounds()).collect();
    let last = Prefs::load().window_at.and_then(|at| Some((fits(&at, &screens)?, at.full)));
    let Some(((screen, bounds), full)) = last else {
        return (WindowBounds::Windowed(Bounds::centered(None, size(px(USUAL.0), px(USUAL.1)), cx)), None);
    };
    (if full { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }, Some(displays[screen].id()))
}

pub struct Stage {
    pub(super) shell: Entity<Shell>,
    pub(super) sky: Entity<Sky>,
    placing: Option<Task<()>>,
}

impl Stage {
    pub fn new(backend: Backend, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shell = cx.new(|cx| {
            let mut shell = Shell::new(backend, cx);
            shell.attach(window, cx);
            shell
        });
        Self::around(shell, window, cx)
    }

    pub(super) fn around(shell: Entity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sky = cx.new(Sky::new);
        cx.observe_window_activation(window, |this, _, cx| this.sky.update(cx, |_, cx| cx.notify())).detach();
        cx.observe_window_bounds(window, Self::moved).detach();
        Self { shell, sky, placing: None }
    }

    fn moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if engine::mobile() {
            return;
        }
        let (bounds, full) = match window.window_bounds() {
            WindowBounds::Windowed(b) => (b, false),
            WindowBounds::Maximized(b) => (b, true),
            WindowBounds::Fullscreen(_) => return,
        };
        let at = Placed { x: bounds.left().into(), y: bounds.top().into(), w: bounds.size.width.into(), h: bounds.size.height.into(), full };
        let screens: Vec<_> = cx.displays().iter().map(|d| d.bounds()).collect();
        if fits(&at, &screens).is_none() {
            return;
        }
        let model = self.shell.read(cx).model.clone();
        self.placing = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(SETTLED).await;
            model.update(cx, |m, _| {
                if m.prefs.window_at != Some(at) {
                    m.prefs.window_at = Some(at);
                    m.prefs.save();
                }
            });
        }));
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((scene, dim)) = self.shell.update(cx, |shell, cx| shell.scene(cx)) {
            let (room, scale) = (window.viewport_size(), window.scale_factor());
            self.sky.update(cx, |sky, cx| sky.ask(scene, dim, room, scale, cx));
        }
        div()
            .size_full()
            .relative()
            .bg(theme::base())
            .child(div().absolute().inset_0().child(self.sky.clone()))
            .child(self.shell.clone().cached(StyleRefinement::default().absolute().size_full()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_where_it_was_unless_that_screen_is_gone() {
        let screen = |x: f32| Bounds { origin: point(px(x), px(0.)), size: size(px(1920.), px(1080.)) };
        let at = Placed { x: 2000., y: 40., w: 1400., h: 900., full: false };
        let there = Bounds { origin: point(px(2000.), px(40.)), size: size(px(1400.), px(900.)) };
        assert_eq!(fits(&at, &[screen(0.), screen(1920.)]), Some((1, there)));
        assert_eq!(fits(&at, &[screen(0.)]), None);
        let minimised = Placed { x: -32000., y: -32000., ..at };
        assert_eq!(fits(&minimised, &[screen(0.)]), None);
        let tiny = Placed { x: 10., y: 10., w: 200., h: 100., full: false };
        assert_eq!(fits(&tiny, &[screen(0.)]).unwrap().1.size, size(px(LEAST.0), px(LEAST.1)));
    }
}
