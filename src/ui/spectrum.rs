//! Segmented spectrum bars.

use gpui::{Bounds, IntoElement, Styled, canvas, fill, point, px, rgb, size};

use super::theme::Theme;

pub const BANDS: usize = 24;
const GAP: f32 = 2.0;

/// `segments` is the number of rows, fewer for small views.
pub fn spectrum(levels: Vec<f32>, segments: usize, theme: &Theme) -> impl IntoElement + use<> {
    // Rows from here upwards use the high colour.
    let top = segments * 13 / 16;
    let (low, high, off) = (theme.accent, theme.spectrum_high, theme.surface);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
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
