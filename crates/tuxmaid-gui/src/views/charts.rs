//! Monochrome history charts and usage bars in the Pure palette.
//!
//! Charts draw only the points they are given: an empty history shows a quiet placeholder surface,
//! never a synthetic line.

use crate::theme::{text, ThemeMode};
use eframe::egui::{self, pos2, Color32, Rect, RichText, Sense, Stroke, Vec2};

/// One series of a chart.
pub struct Series<'a> {
    pub values: Vec<f32>,
    pub color: Color32,
    pub label: &'a str,
}

/// A line chart over a fixed capacity, newest point on the right. `max` fixes the scale (e.g.
/// 100 for percentages); `None` scales to the largest visible value.
pub fn line_chart(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    series: &[Series<'_>],
    capacity: usize,
    max: Option<f32>,
    height: f32,
) -> Rect {
    let width = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    paint_line_chart(ui.painter(), theme, rect, series, capacity, max);
    rect
}

pub fn paint_line_chart(
    painter: &egui::Painter,
    theme: &ThemeMode,
    rect: Rect,
    series: &[Series<'_>],
    capacity: usize,
    max: Option<f32>,
) {
    painter.rect_filled(rect, theme.corner_radius_sm(), theme.subtle_surface());
    let hairline = Stroke::new(1.0_f32, theme.separator_color());
    for fraction in [0.25_f32, 0.5, 0.75] {
        let y = rect.bottom() - rect.height() * fraction;
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], hairline);
    }
    let scale = max
        .or_else(|| {
            series
                .iter()
                .flat_map(|s| s.values.iter().copied())
                .reduce(f32::max)
        })
        .filter(|m| *m > 0.0)
        .unwrap_or(1.0);
    let capacity = capacity.max(2);
    let step = rect.width() / (capacity - 1) as f32;
    for s in series {
        if s.values.len() < 2 {
            continue;
        }
        let offset = capacity.saturating_sub(s.values.len());
        let points: Vec<egui::Pos2> = s
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let fraction = (v / scale).clamp(0.0, 1.0);
                pos2(
                    rect.left() + step * (offset + i) as f32,
                    rect.bottom() - 2.0 - fraction * (rect.height() - 4.0),
                )
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.5_f32, s.color)));
    }
}

/// A compact legend: colored dash and label for each series.
pub fn legend(ui: &mut egui::Ui, theme: &ThemeMode, series: &[(Color32, String)]) {
    ui.horizontal_wrapped(|ui| {
        for (color, label) in series {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(12.0, 10.0), Sense::hover());
            ui.painter().line_segment(
                [
                    pos2(rect.left(), rect.center().y),
                    pos2(rect.right(), rect.center().y),
                ],
                Stroke::new(2.0_f32, *color),
            );
            ui.label(
                RichText::new(label)
                    .size(text::META)
                    .color(theme.text_secondary()),
            );
            ui.add_space(8.0);
        }
    });
}

/// A horizontal usage bar. `fraction` outside `0..=1` is clamped; `None` draws an empty track.
pub fn usage_bar(ui: &mut egui::Ui, theme: &ThemeMode, fraction: Option<f32>, warn_at: f32) {
    let width = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, theme.corner_radius_sm(), theme.subtle_surface());
    if let Some(fraction) = fraction {
        let fraction = fraction.clamp(0.0, 1.0);
        let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
        let color = if fraction >= warn_at {
            theme.warning()
        } else {
            theme.accent()
        };
        ui.painter()
            .rect_filled(fill, theme.corner_radius_sm(), color);
    }
}

/// A row of thin vertical bars, one per CPU core, labelled with the core index below.
pub fn core_bars(ui: &mut egui::Ui, theme: &ThemeMode, values: &[Option<f32>], height: f32) {
    if values.is_empty() {
        return;
    }
    let width = ui.available_width().max(80.0);
    let gap = 4.0;
    let bar_width = ((width - gap * (values.len() as f32 - 1.0)) / values.len() as f32).max(3.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let mut hovered = None;
    for (index, value) in values.iter().enumerate() {
        let x = rect.left() + index as f32 * (bar_width + gap);
        let track = Rect::from_min_size(pos2(x, rect.top()), Vec2::new(bar_width, height));
        painter.rect_filled(track, theme.corner_radius_sm(), theme.subtle_surface());
        if let Some(v) = value {
            let fraction = v.clamp(0.0, 1.0);
            let fill = Rect::from_min_max(
                pos2(x, track.bottom() - track.height() * fraction),
                track.max,
            );
            painter.rect_filled(fill, theme.corner_radius_sm(), theme.accent());
        }
        if response
            .hover_pos()
            .is_some_and(|pos| track.expand2(Vec2::new(gap / 2.0, 0.0)).contains(pos))
        {
            hovered = Some((index, *value));
        }
    }
    if let Some((index, value)) = hovered {
        let text = match value {
            Some(v) => format!("CPU {index}: {:.0}%", v * 100.0),
            None => format!("CPU {index}: —"),
        };
        response.on_hover_text(text);
    }
}
