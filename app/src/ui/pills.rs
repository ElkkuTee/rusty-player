use gpui::{
    AnimationExt, App, ClickEvent, FontWeight, IntoElement, ParentElement, SharedString, SpringAnimation, SpringConfig, Styled,
    TextRun, Window, div, font, prelude::*,
};

use super::theme;
use super::zoom::{letters, px, unpx};

const GLIDE: SpringConfig = SpringConfig::new(273.0, 28.4, 1.0);
const PAD: f32 = 14.;
const H: f32 = 32.;
const SIZE: f32 = 13.;

pub(super) type OnPick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

pub(super) fn text_w(text: &SharedString, size: f32, weight: FontWeight, window: &Window) -> f32 {
    let mut f = font(theme::font());
    f.weight = weight;
    let run = TextRun { len: text.len(), font: f, color: theme::text().into(), background_color: None, underline: None, strikethrough: None };
    unpx(window.text_system().shape_line(text.clone(), letters(size), &[run], None).width).ceil()
}

fn glide_width(lefts: &[f32], widths: &[f32], x: f32) -> f32 {
    let last = lefts.len() - 1;
    if x <= lefts[0] {
        return widths[0];
    }
    if x >= lefts[last] {
        return widths[last];
    }
    let k = lefts.windows(2).position(|w| x <= w[1]).unwrap_or(last - 1);
    let t = (x - lefts[k]) / (lefts[k + 1] - lefts[k]);
    widths[k] + t * (widths[k + 1] - widths[k])
}

fn chip(text: SharedString, w: f32) -> gpui::Div {
    div()
        .w(px(w))
        .h(px(H))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(letters(SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

pub(super) fn pills(
    id: &'static str,
    items: Vec<(SharedString, OnPick)>,
    current: usize,
    gap: f32,
    chip_bg: bool,
    fill: Option<f32>,
    window: &Window,
) -> impl IntoElement {
    let texts: Vec<SharedString> = items.iter().map(|(t, _)| t.clone()).collect();
    let mut widths: Vec<f32> = texts.iter().map(|t| text_w(t, SIZE, FontWeight::SEMIBOLD, window)).collect();
    let around = fill.map_or(2. * PAD, |total| {
        let n = texts.len().max(1) as f32;
        (total - gap * (n - 1.) - widths.iter().sum::<f32>()) / n
    });
    widths.iter_mut().for_each(|w| *w = if fill.is_some() { (*w + around).floor() } else { *w + around });
    let lefts: Vec<f32> = widths.iter().scan(0., |x, w| {
        let at = *x;
        *x += w + gap;
        Some(at)
    }).collect();
    let target = lefts.get(current).copied().unwrap_or(0.);
    let (mask_texts, mask_widths, mask_lefts) = (texts.clone(), widths.clone(), lefts.clone());
    let glider = div()
        .absolute()
        .top_0()
        .h(px(H))
        .rounded_full()
        .overflow_hidden()
        .bg(theme::accent())
        .with_spring((id, 0usize), SpringAnimation::new(GLIDE).to(px(target)), move |el, x| {
            let x = unpx(x);
            el.left(px(x)).w(px(glide_width(&mask_lefts, &mask_widths, x))).child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(-x))
                    .flex()
                    .gap(px(gap))
                    .text_color(theme::on_accent())
                    .children(mask_texts.into_iter().zip(mask_widths.iter().copied()).map(|(t, w)| chip(t, w))),
            )
        });
    div()
        .relative()
        .flex()
        .flex_wrap()
        .gap(px(gap))
        .children(items.into_iter().zip(widths).enumerate().map(|(i, ((text, pick), w))| {
            chip(text, w)
                .id((id, i + 1))
                .cursor_pointer()
                .when(chip_bg, |d| d.bg(theme::key()))
                .text_color(if chip_bg { theme::text() } else { theme::text_2() })
                .hover(move |s| s.bg(if chip_bg { theme::track() } else { theme::selected() }).text_color(theme::text()))
                .on_click(move |e, window, cx| pick(e, window, cx))
        }))
        .child(glider)
}

#[cfg(test)]
mod tests {
    use super::glide_width;

    #[test]
    fn glider_width_blends_between_neighbouring_pills() {
        let lefts = [0., 50., 140.];
        let widths = [40., 80., 60.];
        assert_eq!(glide_width(&lefts, &widths, -5.), 40.);
        assert_eq!(glide_width(&lefts, &widths, 0.), 40.);
        assert_eq!(glide_width(&lefts, &widths, 25.), 60.);
        assert_eq!(glide_width(&lefts, &widths, 50.), 80.);
        assert_eq!(glide_width(&lefts, &widths, 95.), 70.);
        assert_eq!(glide_width(&lefts, &widths, 200.), 60.);
    }
}
