//! Segmented spectrum bars.

use gpui::{
    Bounds, IntoElement, Pixels, Point, Styled, Window, canvas, fill, point, px, rgb, size,
};

use super::theme::{Theme, blend};

pub const BANDS: usize = 24;
const GAP: f32 = 2.0;

/// `segments` is the number of rows, fewer for small views.
pub fn spectrum(levels: Vec<f32>, segments: usize, theme: &Theme) -> impl IntoElement + use<> {
    // Rows from here upwards use the high colour.
    let top = segments * 13 / 16;
    let (low, high, off) = (theme.accent, theme.spectrum_high, theme.surface);
    let (dots, gradient) = (theme.dots, theme.gradient);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            if dots {
                paint_dots(
                    &levels,
                    gradient,
                    low,
                    (width, height),
                    bounds.origin,
                    window,
                );
                return;
            }
            let bar = (width - GAP * (levels.len() - 1) as f32) / levels.len() as f32;
            let segment = (height - GAP * (segments - 1) as f32) / segments as f32;
            for (i, level) in levels.iter().enumerate() {
                let lit = (level * segments as f32).round() as usize;
                for row in 0..segments {
                    let origin = bounds.origin
                        + point(
                            px(i as f32 * (bar + GAP)),
                            px(height - segment - row as f32 * (segment + GAP)),
                        );
                    let color = match row {
                        _ if row >= lit => off,
                        _ if gradient.is_some() => {
                            blend(gradient.unwrap_or_default(), row as f32 / segments as f32)
                        }
                        _ if row >= top => high,
                        _ => low,
                    };
                    window.paint_quad(fill(
                        Bounds::new(origin, size(px(bar), px(segment))),
                        rgb(color),
                    ));
                }
            }
        },
    )
    .size_full()
}

/// Columns of small dots, as of braille characters in a terminal. The bands
/// are filled up with values in between.
fn paint_dots(
    levels: &[f32],
    gradient: Option<[u32; 3]>,
    color: u32,
    (width, height): (f32, f32),
    origin: Point<Pixels>,
    window: &mut Window,
) {
    const DOT: f32 = 3.0;
    const PITCH: f32 = 4.5;
    let columns = (width / PITCH) as usize;
    let rows = (height / PITCH) as usize;
    if columns < 2 || levels.is_empty() {
        return;
    }
    for column in 0..columns {
        let at = column as f32 / (columns - 1) as f32 * (levels.len() - 1) as f32;
        let left = levels[at as usize];
        let right = levels[(at as usize + 1).min(levels.len() - 1)];
        let level = left + (right - left) * at.fract();
        // The bottom row stays, as a base line.
        let lit = ((level * rows as f32).round() as usize).max(1);
        for row in 0..lit.min(rows) {
            let color = gradient.map_or(color, |g| blend(g, row as f32 / rows as f32));
            let corner = origin
                + point(
                    px(column as f32 * PITCH),
                    px(height - DOT - row as f32 * PITCH),
                );
            window.paint_quad(
                fill(Bounds::new(corner, size(px(DOT), px(DOT))), rgb(color))
                    .corner_radii(px(DOT / 2.0)),
            );
        }
    }
}
