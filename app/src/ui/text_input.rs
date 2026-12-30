// Adapted from gpui 0.3.0 examples/input.rs (Apache-2.0, Zed Industries).
use std::cell::RefCell;
use std::ops::Range;

use gpui::{
    Action, App, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    AvailableSpace, EventEmitter, FocusHandle, Focusable, FontWeight, GlobalElementId, HitboxBehavior, KeyBinding, LayoutId, LongPressEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ScrollHandle, ShapedLine, SharedString, Style, TextRun, TouchPhase,
    UTF16Selection, UnderlineStyle, Window, actions, anchored, canvas, deferred, div, fill, point, prelude::*, relative, size,
};
use unicode_segmentation::*;

use super::rows::Rows;
use super::touch::Hot as _;
use super::zoom::{letters, px};
use super::{label, theme};

actions!(
    text_input,
    [Backspace, Delete, Left, Right, SelectLeft, SelectRight, SelectAll, Home, End, Paste, Cut, Copy, Submit, Clear, Up, Down, SelectUp, SelectDown, Break]
);

const CONTEXT: &str = "TextInput";
/// A field with several lines is a `TextInput` too, and some keys do something else there.
const LINES: &str = "Lines";
const DOT: &str = "•";
const TOOL_H: f32 = 40.;

thread_local! {
    static TYPING: RefCell<Option<(FocusHandle, Bounds<Pixels>)>> = const { RefCell::new(None) };
}

/// The field that has the keyboard, and where it was drawn last.
pub(super) fn typing(window: &Window) -> Option<(FocusHandle, Bounds<Pixels>)> {
    TYPING.with_borrow(Clone::clone).filter(|(field, _)| field.is_focused(window))
}

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new(primary!("a"), SelectAll, c),
        KeyBinding::new(primary!("v"), Paste, c),
        KeyBinding::new(primary!("c"), Copy, c),
        KeyBinding::new(primary!("x"), Cut, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("enter", Submit, c),
        KeyBinding::new("escape", Clear, c),
    ]);
    let lines = Some(LINES);
    cx.bind_keys([
        KeyBinding::new("up", Up, lines),
        KeyBinding::new("down", Down, lines),
        KeyBinding::new("shift-up", SelectUp, lines),
        KeyBinding::new("shift-down", SelectDown, lines),
        KeyBinding::new("enter", Break, lines),
        KeyBinding::new("shift-enter", Break, lines),
        KeyBinding::new(primary!("enter"), Submit, lines),
    ]);
}

pub enum InputEvent {
    Changed(String),
    Submit(String),
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    scroll: Pixels,
    is_selecting: bool,
    /// The word a finger is held on.
    held: Option<Range<usize>>,
    /// Whether the buttons to copy and paste show, which only a finger needs.
    tools: bool,
    masked: bool,
    letter: f32,
    /// The text of a field with several lines, as it was drawn last.
    rows: Option<Rows>,
    many: bool,
    view: ScrollHandle,
    /// The cursor moved, so the field scrolls to where it is.
    follow: bool,
    most: usize,
}

impl EventEmitter<InputEvent> for TextInput {}

impl TextInput {
    pub fn new(placeholder: &'static str, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll: Pixels::ZERO,
            is_selecting: false,
            held: None,
            tools: false,
            masked: false,
            letter: 14.,
            rows: None,
            many: false,
            view: ScrollHandle::new(),
            follow: false,
            most: usize::MAX,
        }
    }

    /// Room for several lines. Enter starts a new one.
    pub fn many_lines(mut self) -> Self {
        self.many = true;
        self
    }

    /// Takes no more letters than this.
    pub fn most(mut self, letters: usize) -> Self {
        self.most = letters;
        self
    }

    pub fn letter(mut self, size: f32) -> Self {
        self.letter = size;
        self
    }

    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    fn shown(&self, offset: usize) -> usize {
        if self.masked { self.content[..offset].chars().count() * DOT.len() } else { offset }
    }

    fn real(&self, shown: usize) -> usize {
        if !self.masked {
            return shown;
        }
        self.content.char_indices().nth(shown / DOT.len()).map_or(self.content.len(), |(i, _)| i)
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.content != text {
            self.content = text.to_owned().into();
            self.selected_range = text.len()..text.len();
            self.forget_word();
            self.tools = false;
            cx.notify();
        }
    }

    /// The keyboard of a phone keeps the word it works on to itself, and would bring it back after a change it didn't make.
    fn forget_word(&mut self) {
        if self.marked_range.take().is_some() {
            #[cfg(target_os = "android")]
            gpui_mobile::show_keyboard();
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.tools = false;
        cx.emit(InputEvent::Changed(self.content.to_string()));
        cx.notify();
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    pub fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.in_row(Pixels::ZERO).unwrap_or(0);
        self.move_to(start, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        let end = self.in_row(Pixels::MAX).unwrap_or(self.content.len());
        self.move_to(end, window, cx);
    }

    /// The letter at `x` in the row of the cursor. None when the field has only one line.
    fn in_row(&self, x: Pixels) -> Option<usize> {
        let rows = self.rows.as_ref()?;
        Some(self.near(rows.index_at(point(x, rows.place(self.cursor_offset()).y))))
    }

    /// The letter one row above or below the cursor. At the ends of the text, its first or last one.
    fn row_away(&self, down: bool) -> usize {
        let Some(rows) = &self.rows else { return self.cursor_offset() };
        let (at, high) = (rows.place(self.cursor_offset()), rows.row_height());
        match down {
            true if at.y + high >= rows.height() => self.content.len(),
            false if at.y < high => 0,
            true => self.near(rows.index_at(at + point(Pixels::ZERO, high))),
            false => self.near(rows.index_at(at - point(Pixels::ZERO, high))),
        }
    }

    /// The text may have changed since it was drawn.
    fn near(&self, index: usize) -> usize {
        self.content.floor_char_boundary(index)
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_away(false), window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_away(true), window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_away(false), window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_away(true), window, cx);
    }

    fn line_break(&mut self, _: &Break, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_word();
        self.replace_text_in_range(None, "\n", window, cx);
    }

    /// What of this text the field takes in place of `range`.
    fn fitting(&self, text: &str, range: &Range<usize>) -> String {
        let text = if self.many { text.replace("\r\n", "\n").replace(['\r', '\t'], " ") } else { text.replace('\n', " ") };
        if self.most == usize::MAX {
            return text;
        }
        let kept = self.content[..range.start].chars().count() + self.content[range.end..].chars().count();
        let room = self.most.saturating_sub(kept);
        text.grapheme_indices(true).scan(0, |used, (_, g)| { *used += g.chars().count(); (*used <= room).then_some(g) }).collect()
    }

    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Submit(self.content.to_string()));
        if engine::mobile() {
            // The keyboard is in the way of what comes next.
            window.blur(cx);
        }
    }

    fn escape(&mut self, _: &Clear, window: &mut Window, cx: &mut Context<Self>) {
        // On a phone this is Back or the keyboard's own arrow, and both only put the keyboard away.
        if engine::mobile() {
            window.blur(cx);
            cx.notify();
        } else if self.many {
            // One key shouldn't throw a whole text away. It closes what is around the field instead.
            cx.propagate();
        } else {
            self.clear(&Clear, window, cx);
        }
    }

    pub fn clear(&mut self, _: &Clear, window: &mut Window, cx: &mut Context<Self>) {
        if !self.content.is_empty() {
            self.content = "".into();
            self.selected_range = 0..0;
            self.forget_word();
            window.notify_text_input_changed(&self.focus_handle);
            self.changed(cx);
        } else {
            cx.propagate();
        }
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.forget_word();
        self.tools = false;
        #[cfg(target_os = "android")]
        if crate::android::covered().is_some_and(|c| c.keyboard == 0) {
            gpui_mobile::show_keyboard();
        }
        let at = self.index_for_mouse_position(event.position);
        self.is_selecting = event.click_count < 2;
        match event.click_count {
            2 => self.select(self.word_at(at), window, cx),
            3.. => self.select(0..self.content.len(), window, cx),
            _ if event.modifiers.shift => self.select_to(at, window, cx),
            _ => self.move_to(at, window, cx),
        }
        // Two quick taps are how a finger selects a word too.
        self.tools = event.click_count > 1 && window.last_input_was_touch();
    }

    fn select(&mut self, range: Range<usize>, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = range;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn word_at(&self, offset: usize) -> Range<usize> {
        if self.masked { 0..self.content.len() } else { word_in(&self.content, offset) }
    }

    /// A finger that stays on a word selects it, and more when it moves on.
    fn hold(&mut self, e: &LongPressEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.index_for_mouse_position(e.position);
        match e.phase {
            TouchPhase::Started => {
                window.focus(&self.focus_handle, cx);
                self.forget_word();
                let word = self.word_at(at);
                self.tools = false;
                self.held = Some(word.clone());
                self.select(word, window, cx);
                #[cfg(target_os = "android")]
                crate::android::buzz();
            }
            TouchPhase::Moved => {
                if let Some(word) = self.held.clone() {
                    self.select(word.start.min(at)..word.end.max(at), window, cx);
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.held = None;
                self.tools = true;
                cx.notify();
            }
        }
    }

    fn holds(cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        canvas(
            |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    let starts = e.phase == TouchPhase::Started && hitbox.is_hovered(window);
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let ours = view.update(cx, |input, cx| {
                        let ours = starts || e.phase != TouchPhase::Started && input.held.is_some();
                        if ours {
                            input.hold(e, window, cx);
                        }
                        ours
                    });
                    if ours.unwrap_or(false) {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .left_0()
        .right_0()
        .top(px(-10.))
        .bottom(px(-10.))
    }

    /// What Ctrl + X, C, V and A do on a keyboard with those keys.
    fn tool_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let field = self.last_bounds.filter(|_| self.tools && self.focus_handle.is_focused(window))?;
        let selected = !self.selected_range.is_empty();
        let everything = self.selected_range == (0..self.content.len());
        let tool = |id: &'static str, name: &'static str, action: fn() -> Box<dyn Action>, cx: &mut Context<Self>| {
            let focus = self.focus_handle.clone();
            div()
                .id(id)
                .h(px(TOOL_H))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded(px(TOOL_H / 2.))
                .hot(theme::selected())
                .child(label(name, 14., FontWeight::SEMIBOLD, theme::text()))
                // The press took the keyboard away from the field.
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.focus(&focus, cx);
                })
                .on_click(cx.listener(move |input, _, window, cx| {
                    cx.stop_propagation();
                    input.tools = action().partial_eq(&SelectAll);
                    window.dispatch_action(action(), cx);
                    cx.notify();
                }))
        };
        let start = self.spot(self.selected_range.start);
        let bar = theme::docked(div(), TOOL_H / 2. + 2.)
            .p(px(2.))
            .flex()
            .occlude()
            .children(super::touch::steady())
            .when(selected && !self.masked, |d| {
                d.child(tool("text-cut", "Cut", || Box::new(Cut), cx)).child(tool("text-copy", "Copy", || Box::new(Copy), cx))
            })
            .child(tool("text-paste", "Paste", || Box::new(Paste), cx))
            .when(!everything, |d| d.child(tool("text-all", "Select all", || Box::new(SelectAll), cx)));
        let at = field.origin + start - point(px(20.), px(TOOL_H + 20.));
        let (above, ..) = super::room::now().covered;
        let edges = gpui::Edges { top: px(above + 8.), right: px(12.), bottom: px(8.), left: px(12.) };
        Some(deferred(anchored().position(at).snap_to_window_with_margin(edges).child(bar)).with_priority(3))
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.forget_word();
            let text = if self.many { text } else { text.replace('\n', " ") };
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
            self.forget_word();
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.follow = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed { self.selected_range.start } else { self.selected_range.end }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        if let (Some(bounds), Some(rows)) = (self.last_bounds, &self.rows) {
            return self.near(rows.index_at(position - bounds.origin));
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref()) else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        self.real(line.closest_index_for_x(position.x - bounds.left()))
    }

    /// Where a letter was drawn, seen from the corner of the text.
    fn spot(&self, index: usize) -> Point<Pixels> {
        match (&self.rows, &self.last_layout) {
            (Some(rows), _) => rows.place(index),
            (None, Some(line)) => point(line.x_for_index(self.shown(index)), Pixels::ZERO),
            (None, None) => Point::default(),
        }
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.follow = true;
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content.grapheme_indices(true).rev().find_map(|(idx, _)| (idx < offset).then_some(idx)).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected_range), reversed: self.selection_reversed })
    }

    fn set_selected_text_range(&mut self, range_utf16: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The keyboard of a phone has no Enter key, only a line break. A field has one line.
        let sent = !self.many && new_text.ends_with('\n');
        let new_text = if self.many { new_text } else { new_text.trim_end_matches('\n') };
        if sent && new_text.is_empty() {
            return self.submit(&Submit, window, cx);
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = &self.fitting(new_text, &range);
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.follow = true;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        self.changed(cx);
        if sent {
            self.submit(&Submit, window, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let new_text = &self.fitting(new_text, &range);
        self.follow = true;
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.marked_range = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        self.changed(cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if let Some(rows) = &self.rows {
            let range = self.range_from_utf16(&range_utf16);
            let (from, to) = (rows.place(range.start), rows.place(range.end));
            let right = if from.y == to.y { to.x.max(from.x) } else { bounds.size.width };
            return Some(Bounds::from_corners(bounds.origin + from, bounds.origin + point(right, from.y + rows.row_height())));
        }
        let last_layout = self.last_layout.as_ref()?;
        if !self.masked && last_layout.text != self.content {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(bounds.left() + last_layout.x_for_index(self.shown(range.start)), bounds.top()),
            point(bounds.left() + last_layout.x_for_index(self.shown(range.end)), bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx).into_iter().collect()
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        if let Some(rows) = &self.rows {
            return Some(self.offset_to_utf16(self.near(rows.index_at(line_point))));
        }
        let last_layout = self.last_layout.as_ref()?;
        if !self.masked && last_layout.text != self.content {
            return None;
        }
        Some(self.offset_to_utf16(self.real(last_layout.closest_index_for_x(line_point.x))))
    }
}

fn word_in(text: &str, offset: usize) -> Range<usize> {
    let words = || text.split_word_bound_indices().map(|(at, word)| (at..at + word.len(), word));
    let found = words().find(|(range, _)| range.contains(&offset)).or_else(|| words().next_back());
    match found {
        // Between two words the one before is meant.
        Some((range, word)) if word.trim().is_empty() => words().take_while(|(r, _)| r.end <= range.start).last().map_or(range, |(r, _)| r),
        Some((range, _)) => range,
        None => 0..0,
    }
}

fn scroll_to_cursor(scroll: Pixels, cursor: Pixels, text: Pixels, room: Pixels) -> Pixels {
    let end = (text - room).max(Pixels::ZERO);
    scroll.min(end).min(cursor).max(cursor - room)
}

struct TextElement {
    input: Entity<TextInput>,
}

enum Shaped {
    Line(ShapedLine),
    Rows(Rows),
}

struct PrepaintState {
    text: Option<Shaped>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    bounds: Bounds<Pixels>,
    scroll: Pixels,
    clip: bool,
}

const CARET: f32 = 1.5;

impl TextInput {
    /// The words to draw, and how each part of them looks.
    fn styled(&self, window: &Window) -> (SharedString, Vec<TextRun>, Pixels) {
        let style = window.text_style();
        let marked = self.marked_range.as_ref().map(|r| self.shown(r.start)..self.shown(r.end));
        let (text, color) = if self.content.is_empty() {
            (self.placeholder.clone(), theme::text_2().into())
        } else if self.masked {
            (DOT.repeat(self.content.chars().count()).into(), style.color)
        } else {
            (self.content.clone(), style.color)
        };
        let run = TextRun { len: text.len(), font: style.font(), color, background_color: None, underline: None, strikethrough: None };
        let runs = match marked {
            Some(marked) => {
                let line = Some(UnderlineStyle { color: Some(run.color), thickness: px(1.0), wavy: false });
                let parts = [
                    TextRun { len: marked.start, ..run.clone() },
                    TextRun { len: marked.end - marked.start, underline: line, ..run.clone() },
                    TextRun { len: text.len() - marked.end, ..run },
                ];
                parts.into_iter().filter(|run| run.len > 0).collect()
            }
            None => vec![run],
        };
        (text, runs, style.font_size.to_pixels(window.rem_size()))
    }
}

fn wrapped(text: SharedString, runs: &[TextRun], letter: Pixels, width: Pixels, high: Pixels, window: &Window) -> Rows {
    let lines = window.text_system().shape_text(text, letter, runs, Some(width - px(CARET)), None).unwrap_or_default();
    Rows::new(lines.into_vec(), high)
}

/// How far the text in a field has to move so that its cursor shows.
fn bring_into_view(offset: Pixels, (top, high): (Pixels, Pixels), room: Pixels) -> Pixels {
    offset.min(room - top - high).max(-top).min(Pixels::ZERO)
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let input = self.input.read(cx);
        if input.many {
            let (text, runs, letter) = input.styled(window);
            let high = window.line_height();
            let measured = window.request_measured_layout(style, move |known, room, window, _| {
                let width = known.width.unwrap_or(match room.width {
                    AvailableSpace::Definite(width) => width,
                    _ => px(300.),
                });
                size(width, wrapped(text.clone(), &runs, letter, width, high, window).height())
            });
            return (measured, ());
        }
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let selected_range = input.selected_range.clone();
        let selected = input.shown(selected_range.start)..input.shown(selected_range.end);
        let cursor = input.shown(input.cursor_offset());
        let (display_text, runs, font_size) = input.styled(window);
        let caret = px(CARET);
        if input.many {
            let high = window.line_height();
            let rows = wrapped(display_text, &runs, font_size, bounds.size.width, high, window);
            let at = if input.content.is_empty() { Point::default() } else { rows.place(cursor) };
            let (was, room) = (input.view.offset(), input.view.bounds().size.height);
            let scroll = if input.follow && room > Pixels::ZERO { bring_into_view(was.y, (at.y, high), room) } else { was.y };
            input.view.set_offset(point(was.x, scroll));
            let bounds = bounds + point(Pixels::ZERO, scroll - was.y);
            let quad = |(from, width): (Point<Pixels>, Pixels)| fill(Bounds::new(bounds.origin + from, size(width, high)), theme::selection());
            let selection = if selected.is_empty() { Vec::new() } else { rows.covered(&selected).into_iter().map(quad).collect() };
            let cursor = selected.is_empty().then(|| fill(Bounds::new(bounds.origin + at, size(caret, high)), theme::text()));
            return PrepaintState { text: Some(Shaped::Rows(rows)), cursor, selection, bounds, scroll: Pixels::ZERO, clip: false };
        }
        let line = window.text_system().shape_line(display_text, font_size, &runs, None);
        let cursor_x = if input.content.is_empty() { px(0.) } else { line.x_for_index(cursor) };
        let room = bounds.size.width - caret;
        let shown = !input.content.is_empty() && input.focus_handle.is_focused(window);
        let scroll = if shown { scroll_to_cursor(input.scroll, cursor_x, line.width(), room) } else { Pixels::ZERO };
        let clip = line.width() > room;
        let bounds = Bounds::from_corners(point(bounds.left() - scroll, bounds.top()), bounds.bottom_right());
        let (selection, cursor) = if selected_range.is_empty() {
            (
                Vec::new(),
                Some(fill(
                    Bounds::new(point(bounds.left() + cursor_x, bounds.top()), size(caret, bounds.bottom() - bounds.top())),
                    theme::text(),
                )),
            )
        } else {
            (
                vec![fill(
                    Bounds::from_corners(
                        point(bounds.left() + line.x_for_index(selected.start), bounds.top()),
                        point(bounds.left() + line.x_for_index(selected.end), bounds.bottom()),
                    ),
                    theme::selection(),
                )],
                None,
            )
        };
        PrepaintState { text: Some(Shaped::Line(line)), cursor, selection, bounds, scroll, clip }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        let mask = prepaint.clip.then_some(gpui::ContentMask { bounds });
        let bounds = prepaint.bounds;
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.input.clone()), cx);
        let Some(text) = prepaint.text.take() else { return };
        window.with_content_mask(mask, |window| {
            for part in prepaint.selection.drain(..) {
                window.paint_quad(part);
            }
            match &text {
                Shaped::Line(line) => _ = line.paint(bounds.origin, window.line_height(), gpui::TextAlign::Left, None, window, cx),
                Shaped::Rows(rows) => rows.paint(bounds.origin, window, cx),
            }
            if focus_handle.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });
        if focus_handle.is_focused(window) {
            let input = self.input.read(cx);
            let seen = if input.many { input.view.bounds() } else { bounds };
            TYPING.set(Some((focus_handle.clone(), seen)));
        }
        self.input.update(cx, |input, _cx| {
            match text {
                Shaped::Line(line) => input.last_layout = Some(line),
                Shaped::Rows(rows) => input.rows = Some(rows),
            }
            input.follow = false;
            input.last_bounds = Some(bounds);
            input.scroll = prepaint.scroll;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = self.tool_bar(window, cx);
        div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .when(!self.many, |d| d.items_center())
            .when(self.many, |d| d.size_full())
            .key_context(if self.many { "TextInput Lines" } else { CONTEXT })
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::escape))
            .when(self.many, |d| {
                d.on_action(cx.listener(Self::up))
                    .on_action(cx.listener(Self::down))
                    .on_action(cx.listener(Self::select_up))
                    .on_action(cx.listener(Self::select_down))
                    .on_action(cx.listener(Self::line_break))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .text_size(letters(self.letter))
            .line_height(letters(self.letter + 6.))
            .text_color(theme::text())
            .children(engine::mobile().then(|| Self::holds(cx)))
            .map(|d| {
                let text = TextElement { input: cx.entity() };
                if !self.many {
                    return d.child(text);
                }
                d.child(div().id("lines").size_full().overflow_y_scroll().track_scroll(&self.view).children(super::touch::rides("lines")).child(text))
            })
            .children(tools)
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{bring_into_view, scroll_to_cursor, word_in};
    use gpui::px;

    #[test]
    fn long_text_scrolls_just_enough_to_show_the_cursor() {
        let at = |scroll, cursor, text| scroll_to_cursor(px(scroll), px(cursor), px(text), px(100.));
        assert_eq!(at(0., 60., 60.), px(0.), "text that fits stays put");
        assert_eq!(at(0., 250., 250.), px(150.), "typing at the end follows the cursor");
        assert_eq!(at(150., 200., 250.), px(150.), "moving inside the visible part does not scroll");
        assert_eq!(at(150., 40., 250.), px(40.), "moving left of it scrolls back");
        assert_eq!(at(150., 120., 120.), px(20.), "deleting leaves no gap at the end");
    }

    #[test]
    fn a_field_with_many_lines_scrolls_to_its_cursor() {
        let at = |offset, top| bring_into_view(px(offset), (px(top), px(20.)), px(100.));
        assert_eq!(at(0., 40.), px(0.), "it shows already");
        assert_eq!(at(0., 100.), px(-20.), "one row down");
        assert_eq!(at(-60., 80.), px(-60.), "it still shows");
        assert_eq!(at(-60., 20.), px(-20.), "back up");
        assert_eq!(at(-60., 0.), px(0.));
    }

    #[test]
    fn two_clicks_select_the_word_under_them() {
        let text = "Moon river, wider";
        let word = |at| &text[word_in(text, at)];
        assert_eq!([word(0), word(3), word(6), word(text.len())], ["Moon", "Moon", "river", "wider"]);
        assert_eq!(word(4), "Moon", "the space after a word belongs to it");
        assert_eq!(word_in("", 0), 0..0);
        assert_eq!(word_in("  ", 1), 0..2);
    }
}
