//! A single line text field: cursor, selection, clipboard and input methods.
//!
//! GPUI has no such widget. This follows `examples/input.rs` of GPUI
//! (Apache-2.0, Copyright Zed Industries), reduced and adapted.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, GlobalElementId,
    InspectorElementId, IntoElement, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, PaintQuad, Pixels, Point, Render, ShapedLine, SharedString, Style, TextAlign,
    TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px,
    relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Paste,
        Cut,
        Copy,
    ]
);

const CONTEXT: &str = "TextInput";

pub fn bind_keys(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectHome, context),
        KeyBinding::new("shift-end", SelectEnd, context),
        KeyBinding::new("ctrl-a", SelectAll, context),
        KeyBinding::new("ctrl-c", Copy, context),
        KeyBinding::new("ctrl-x", Cut, context),
        KeyBinding::new("ctrl-v", Paste, context),
        KeyBinding::new("shift-insert", Paste, context),
    ]);
}

pub struct TextInput {
    focus: FocusHandle,
    content: String,
    placeholder: SharedString,
    /// Byte range of the selection, empty if there is only a cursor.
    selected: Range<usize>,
    /// The cursor is at the start of the selection.
    reversed: bool,
    /// Text an input method is still composing.
    marked: Option<Range<usize>>,
    line: Option<ShapedLine>,
    /// Where the text starts on screen, left of the field if scrolled.
    origin: Point<Pixels>,
    selecting: bool,
}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            selected: 0..0,
            reversed: false,
            marked: None,
            line: None,
            origin: Point::default(),
            selecting: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.content.clear();
        self.marked = None;
        self.move_to(0, cx);
    }

    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        cx.notify();
    }

    fn before(&self, offset: usize) -> usize {
        self.content[..offset]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn after(&self, offset: usize) -> usize {
        self.content[offset..]
            .graphemes(true)
            .next()
            .map_or(offset, |grapheme| offset + grapheme.len())
    }

    /// Replaces the selection.
    fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.before(self.cursor()), cx);
        }
        self.insert("", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.after(self.cursor()), cx);
        }
        self.insert("", window, cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected.is_empty() {
            self.before(self.cursor())
        } else {
            self.selected.start
        };
        self.move_to(to, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected.is_empty() {
            self.after(self.cursor())
        } else {
            self.selected.end
        };
        self.move_to(to, cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            let text = self.content[self.selected.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            self.copy(&Copy, window, cx);
            self.insert("", window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.trim().replace(['\r', '\n'], " ");
            self.insert(&text, window, cx);
        }
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        match &self.line {
            Some(line) if !self.content.is_empty() => {
                line.closest_index_for_x(position.x - self.origin.x)
            }
            _ => 0,
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.selecting = true;
        let index = self.index_at(event.position);
        if event.click_count > 1 {
            self.move_to(0, cx);
            self.select_to(self.content.len(), cx);
        } else if event.modifiers.shift {
            self.select_to(index, cx);
        } else {
            self.move_to(index, cx);
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.select_to(self.index_at(event.position), cx);
        }
    }

    // Input methods count in UTF-16.

    fn utf8_offset(&self, offset: usize) -> usize {
        let mut units = 0;
        for (index, c) in self.content.char_indices() {
            if units >= offset {
                return index;
            }
            units += c.len_utf16();
        }
        self.content.len()
    }

    fn utf16_offset(&self, offset: usize) -> usize {
        self.content[..offset].encode_utf16().count()
    }

    fn utf8_range(&self, range: &Range<usize>) -> Range<usize> {
        self.utf8_offset(range.start)..self.utf8_offset(range.end)
    }

    fn utf16_range(&self, range: &Range<usize>) -> Range<usize> {
        self.utf16_offset(range.start)..self.utf16_offset(range.end)
    }

    /// The range an input method edit applies to.
    fn target(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .map(|range| self.utf8_range(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.clone())
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.utf8_range(&range);
        actual.replace(self.utf16_range(&range));
        Some(self.content[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16_range(&self.selected),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.utf16_range(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.target(range);
        self.content.replace_range(range.clone(), text);
        self.marked = None;
        self.move_to(range.start + text.len(), cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.target(range);
        self.content.replace_range(range.clone(), text);
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        // The new selection is relative to the inserted text.
        let base = self.utf16_offset(range.start);
        let length = text.encode_utf16().count();
        self.selected = match selected {
            Some(s) => self.utf8_range(&(base + s.start.min(length)..base + s.end.min(length))),
            None => range.start + text.len()..range.start + text.len(),
        };
        self.reversed = false;
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.line.as_ref()?;
        let range = self.utf8_range(&range);
        Some(Bounds::from_corners(
            point(self.origin.x + line.x_for_index(range.start), bounds.top()),
            point(self.origin.x + line.x_for_index(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.utf16_offset(self.index_at(point)))
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .w_full()
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                this.select_to(this.before(this.cursor()), cx);
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                this.select_to(this.after(this.cursor()), cx);
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.move_to(0, cx);
                this.select_to(this.content.len(), cx);
            }))
            .on_action(cx.listener(|this, _: &Home, _, cx| this.move_to(0, cx)))
            .on_action(cx.listener(|this, _: &End, _, cx| this.move_to(this.content.len(), cx)))
            .on_action(cx.listener(|this, _: &SelectHome, _, cx| this.select_to(0, cx)))
            .on_action(
                cx.listener(|this, _: &SelectEnd, _, cx| this.select_to(this.content.len(), cx)),
            )
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.selecting = false),
            )
            .on_mouse_move(cx.listener(Self::mouse_move))
            .child(Line(cx.entity()))
    }
}

/// Paints the text, selection and cursor, scrolled to keep the cursor visible.
struct Line(Entity<TextInput>);

struct Prepared {
    line: ShapedLine,
    origin: Point<Pixels>,
    selection: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Option<Prepared>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Prepared> {
        let input = self.0.read(cx);
        let style = window.text_style();
        let mut faded = style.color;
        faded.a *= 0.4;
        let (text, color) = if input.content.is_empty() {
            (input.placeholder.clone(), faded)
        } else {
            (input.content.clone().into(), style.color)
        };

        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // Composed text is underlined.
        let runs = match &input.marked {
            Some(marked) => [
                (marked.start, None),
                (
                    marked.len(),
                    Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                ),
                (text.len() - marked.end, None),
            ]
            .into_iter()
            .filter(|(len, _)| *len > 0)
            .map(|(len, underline)| TextRun {
                len,
                underline,
                ..run.clone()
            })
            .collect(),
            None => vec![run],
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let cursor_x = line.x_for_index(input.cursor());
        let scroll = (cursor_x - bounds.size.width + px(2.)).max(px(0.));
        let origin = point(bounds.left() - scroll, bounds.top());
        let height = bounds.size.height;

        let (selection, cursor) = if input.selected.is_empty() {
            let cursor = fill(
                Bounds::new(point(origin.x + cursor_x, origin.y), size(px(1.5), height)),
                style.color,
            );
            (None, Some(cursor))
        } else {
            let mut tint = style.color;
            tint.a *= 0.25;
            let selection = fill(
                Bounds::from_corners(
                    point(origin.x + line.x_for_index(input.selected.start), origin.y),
                    point(
                        origin.x + line.x_for_index(input.selected.end),
                        origin.y + height,
                    ),
                ),
                tint,
            );
            (Some(selection), None)
        };
        Some(Prepared {
            line,
            origin,
            selection,
            cursor,
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Option<Prepared>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(prepared) = prepared.take() else {
            return;
        };
        let focus = self.0.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepared.selection {
                window.paint_quad(selection);
            }
            let painted = prepared.line.paint(
                prepared.origin,
                window.line_height(),
                TextAlign::Left,
                None,
                window,
                cx,
            );
            if let Err(error) = painted {
                eprintln!("Failed to paint text: {error:#}");
            }
            if focus.is_focused(window)
                && let Some(cursor) = prepared.cursor
            {
                window.paint_quad(cursor);
            }
        });
        self.0.update(cx, |input, _| {
            input.line = Some(prepared.line);
            input.origin = prepared.origin;
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    fn edits_text(cx: &mut TestAppContext) {
        cx.update(bind_keys);
        let (input, cx) = cx.add_window_view(|_, cx| TextInput::new("Search", cx));
        cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));
        let text =
            |cx: &mut gpui::VisualTestContext| input.read_with(cx, |i, _| i.text().to_owned());

        cx.simulate_input("Köln");
        assert_eq!(text(cx), "Köln");
        cx.simulate_keystrokes("left left backspace");
        assert_eq!(text(cx), "Kln");
        cx.simulate_input("ö");
        cx.simulate_keystrokes("home delete end backspace");
        assert_eq!(text(cx), "öl");

        cx.simulate_keystrokes("ctrl-a ctrl-c end ctrl-v");
        assert_eq!(text(cx), "ölöl");
        cx.simulate_keystrokes("shift-left shift-left ctrl-x");
        assert_eq!(text(cx), "öl");
        cx.simulate_keystrokes("shift-home");
        cx.simulate_input("a");
        assert_eq!(text(cx), "a");
    }

    #[gpui::test]
    fn composes_text_counting_in_utf16(cx: &mut TestAppContext) {
        let (input, cx) = cx.add_window_view(|_, cx| TextInput::new("Search", cx));
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                input.replace_text_in_range(None, "🎵a", window, cx);
                input.replace_and_mark_text_in_range(None, "´", None, window, cx);
                assert_eq!(input.marked_text_range(window, cx), Some(3..4));
                input.replace_text_in_range(None, "é", window, cx);
                assert_eq!(input.text(), "🎵aé");
                input.replace_text_in_range(Some(0..2), "", window, cx);
                assert_eq!(input.text(), "aé");
            });
        });
    }
}
