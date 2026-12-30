//! The window without the title bar of the system: a slim bar of its own to
//! move, minimize and close it, and edges to resize it.

use gpui::{
    Context, CursorStyle, Decorations, Div, MouseButton, ResizeEdge, Stateful, TitlebarOptions,
    Window, WindowBounds, WindowControlArea, WindowDecorations, WindowOptions, div, prelude::*, px,
    rgb,
};

use subraum::session::ViewSize;

use super::theme::Layout;
use super::view::PlayerView;

/// Height of the bar.
pub const BAR: f32 = 20.0;
/// Width of the resize handles.
const EDGE: f32 = 4.0;
const CORNER: f32 = 10.0;

fn decorations(frameless: bool) -> WindowDecorations {
    if frameless {
        WindowDecorations::Client
    } else {
        WindowDecorations::Server
    }
}

/// How the player window is opened.
pub fn window_options(frameless: bool, bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some("Subraum".into()),
            // Removes the title bar on Windows.
            appears_transparent: frameless,
            ..Default::default()
        }),
        app_id: Some("subraum".into()),
        window_decorations: Some(decorations(frameless)),
        ..Default::default()
    }
}

/// Lets the window be moved by dragging this element.
pub fn drag_handle(element: Div) -> Div {
    element
        // Windows moves the window itself, Linux has to be asked.
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
}

impl PlayerView {
    pub(super) fn toggle_frame(&mut self, cx: &mut Context<Self>) {
        self.frameless = !self.frameless;
        // Windows only decides this when a window is created.
        if cfg!(windows) {
            self.reopen_window(cx);
        } else {
            self.frame_requested = true;
        }
        cx.notify();
    }

    /// Moves the player into a new window at the same place, which has the
    /// title bar as wanted now.
    fn reopen_window(&mut self, cx: &mut Context<Self>) {
        let view = cx.entity();
        let old = self.window;
        let frameless = self.frameless;
        // The window cannot be replaced while it handles this event.
        cx.defer(move |cx| {
            let Ok(bounds) = old.update(cx, |_, window, _| window.window_bounds()) else {
                return;
            };
            let shown = view.clone();
            let opened = cx.open_window(window_options(frameless, bounds), |window, cx| {
                shown.update(cx, |this, cx| this.attach(window, cx));
                shown
            });
            cx.spawn(async move |cx| match opened.await {
                // Only now, closing the last window would quit.
                Ok(_) => {
                    old.update(cx, |_, window, _| window.remove_window()).ok();
                }
                Err(error) => {
                    view.update(cx, |this, cx| {
                        this.notice = format!("Could not reopen the window: {error:#}");
                        cx.notify();
                    });
                }
            })
            .detach();
        });
    }

    /// Whether the player has to provide the window controls itself.
    pub(super) fn own_frame(&mut self, window: &mut Window) -> bool {
        if cfg!(windows) {
            return self.window_frameless;
        }
        if std::mem::take(&mut self.frame_requested) {
            window.request_decorations(decorations(self.frameless));
        }
        // The desktop has the last word: some never draw a title bar, and
        // some insist on theirs.
        matches!(window.window_decorations(), Decorations::Client { .. })
    }

    /// What belongs into the top right corner of every view: the view size
    /// button and, without the system title bar, the window controls.
    pub(super) fn corner_buttons(&self, own_frame: bool, cx: &mut Context<Self>) -> Div {
        let color = rgb(self.theme().muted);
        let mut buttons = vec![self.size_button(cx)];
        if own_frame {
            buttons.extend(self.control_buttons(cx));
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .text_sm()
            .text_color(color)
            .children(
                buttons
                    .into_iter()
                    .map(|button| button.px_1p5().font_family("DejaVu Sans Mono")),
            )
    }

    /// Switches to the next view size. Without a style, like the next ones.
    pub(super) fn size_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        // Not "size", the text mode key bar has that one.
        self.button("size-corner", "↕", cx, Self::next_size)
    }

    /// Get the title bar back, minimize and close.
    pub(super) fn control_buttons(&self, cx: &mut Context<Self>) -> [Stateful<Div>; 3] {
        [
            self.button("frame", "▔", cx, Self::toggle_frame),
            self.button("minimize", "_", cx, |this, cx| {
                this.with_window(cx, |window| window.minimize_window());
            }),
            self.button("close", "×", cx, |this, cx| {
                this.with_window(cx, Window::remove_window);
            }),
        ]
    }

    /// The window cannot be changed while this view handles its event.
    fn with_window(&self, cx: &mut Context<Self>, action: fn(&mut Window)) {
        let handle = self.window;
        cx.defer(move |cx| {
            handle.update(cx, |_, window, _| action(window)).ok();
        });
    }

    /// Only some views need the bar, the others have a place for the controls.
    pub(super) fn wants_title_bar(&self) -> bool {
        match self.size {
            ViewSize::Full => self.theme().layout == Layout::Modern,
            ViewSize::Mini => true,
            ViewSize::Strip => false,
        }
    }

    /// The bar above the full and mini views.
    pub(super) fn title_bar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .h(px(BAR))
            .flex_none()
            .flex()
            .child(drag_handle(
                div()
                    .flex_1()
                    .h_full()
                    .px_2()
                    .flex()
                    .items_center()
                    .text_xs()
                    .text_color(rgb(self.theme().muted))
                    .child("Subraum"),
            ))
            .child(self.corner_buttons(true, cx))
    }
}

/// Invisible handles along the edges, which Windows provides itself.
pub fn resize_handles(root: gpui::Div) -> gpui::Div {
    use CursorStyle::{
        ResizeLeftRight as Horizontal, ResizeUpDown as Vertical, ResizeUpLeftDownRight as Falling,
        ResizeUpRightDownLeft as Rising,
    };
    let handle = |edge, cursor| {
        div()
            .absolute()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    };
    let (edge, corner) = (px(EDGE), px(CORNER));
    root.child(
        handle(ResizeEdge::Top, Vertical)
            .top_0()
            .left_0()
            .right_0()
            .h(edge),
    )
    .child(
        handle(ResizeEdge::Bottom, Vertical)
            .bottom_0()
            .left_0()
            .right_0()
            .h(edge),
    )
    .child(
        handle(ResizeEdge::Left, Horizontal)
            .top_0()
            .bottom_0()
            .left_0()
            .w(edge),
    )
    .child(
        handle(ResizeEdge::Right, Horizontal)
            .top_0()
            .bottom_0()
            .right_0()
            .w(edge),
    )
    // Later handles lie on top.
    .child(
        handle(ResizeEdge::TopLeft, Falling)
            .top_0()
            .left_0()
            .size(corner),
    )
    .child(
        handle(ResizeEdge::TopRight, Rising)
            .top_0()
            .right_0()
            .size(edge),
    )
    .child(
        handle(ResizeEdge::BottomLeft, Rising)
            .bottom_0()
            .left_0()
            .size(corner),
    )
    .child(
        handle(ResizeEdge::BottomRight, Falling)
            .bottom_0()
            .right_0()
            .size(corner),
    )
}
