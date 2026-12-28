//! Moderators retain the same cells and values at compact window widths.
use super::{App, Message, host_button, host_panel, timers};
use iced::widget::{Column, Row, button, column, container, responsive, scrollable, text};
use iced::{Color, Element, Length};
use si_host::Command;

/// The table dedicates 30% of each row to the theme, and 70% to its cells.
/// Budget for the actual price digits and the cell's padding. Balance wrap
/// bands rather than leaving a single price on a nearly empty last row.
fn columns_per_band(panel_width: f32, columns: usize, max_digits: usize) -> usize {
    let columns = columns.max(1);
    let cell_width = (max_digits as f32 * 15.0 + 20.0).max(60.0);
    let capacity = ((panel_width * 0.7 - 12.0) / (cell_width + 4.0))
        .floor()
        .max(1.0) as usize;
    let bands = columns.div_ceil(capacity);
    columns.div_ceil(bands)
}

/// Largest theme font (20 px down to 11 px) whose wrapped lines fit the
/// theme cell. The board shows the full name to the players; the host only
/// needs to recognise it, so a long name shrinks instead of overlapping.
fn theme_font_size(name: &str, width: f32, height: f32) -> u16 {
    let chars = name.chars().count().max(1) as f32;
    for size in (11..=20).rev() {
        let size_f = size as f32;
        // DejaVu Sans averages about 0.55 em per character in mixed text.
        let per_line = ((width - 8.0) / (size_f * 0.58)).floor().max(1.0);
        let lines = (chars / per_line).ceil();
        if lines * size_f * 1.3 <= height - 6.0 {
            return size;
        }
    }
    11
}

pub fn view(app: &App, window_height: f32) -> Element<'_, Message> {
    responsive(move |panel| {
        let host = &app.host;
        let round = host.round();
        let available = host.available();
        let columns = round
            .themes
            .iter()
            .map(|t| t.cells.len())
            .max()
            .unwrap_or(1);
        let max_digits = round
            .themes
            .iter()
            .flat_map(|t| &t.cells)
            .map(|cell| cell.price.to_string().len())
            .max()
            .unwrap_or(3);
        let band = columns_per_band(panel.width, columns, max_digits);
        let bands: usize = round
            .themes
            .iter()
            .map(|t| t.cells.len().max(1).div_ceil(band))
            .sum();
        let height = ((window_height - 330.0) / bands.max(1) as f32)
            .clamp(if band < columns { 72.0 } else { 48.0 }, 132.0);
        let gray = Color::from_rgb8(48, 48, 48);
        let action = |command| Message::Action(app.revision, command);

        let mut rows = Column::new().spacing(4);
        for theme in &round.themes {
            let theme_bands = theme.cells.len().max(1).div_ceil(band);
            for group in 0..theme_bands {
                let start = group * band;
                let end = (start + band).min(theme.cells.len());
                let title_width = panel.width * 0.3;
                let title_height = if theme_bands > 1 {
                    height - 18.0
                } else {
                    height
                };
                let size = theme_font_size(&theme.name, title_width, title_height);
                let name = text(&theme.name)
                    .size(size)
                    .align_x(iced::alignment::Horizontal::Center);
                let title = if theme_bands > 1 {
                    column![
                        name,
                        text(format!("{}–{} / {}", start + 1, end, theme.cells.len())).size(14)
                    ]
                    .spacing(2)
                    .align_x(iced::alignment::Horizontal::Center)
                } else {
                    column![name].align_x(iced::alignment::Horizontal::Center)
                };
                let mut cells = Row::new().spacing(4).height(height).push(
                    container(title)
                        .center_x(Length::FillPortion((3 * band).min(u16::MAX as usize) as u16))
                        .center_y(Length::Fill)
                        .padding([0, 4])
                        .clip(true),
                );
                for index in start..start + band {
                    if let Some(cell) = theme.cells.get(index) {
                        if available.contains(&cell.id) {
                            cells = cells.push(
                                button(
                                    container(
                                        text(cell.price.to_string())
                                            .size(24)
                                            .wrapping(iced::widget::text::Wrapping::None),
                                    )
                                    .center_x(Length::Fill)
                                    .center_y(Length::Fill),
                                )
                                .width(Length::FillPortion(7))
                                .height(Length::Fill)
                                .style(host_button(gray))
                                .on_press(action(Command::Choose(cell.id))),
                            );
                        } else {
                            cells = cells.push(
                                container(text("Played").size(18))
                                    .center_x(Length::FillPortion(7))
                                    .center_y(Length::Fill)
                                    .style(host_panel(Color::from_rgb8(30, 30, 30))),
                            );
                        }
                    } else {
                        cells = cells.push(
                            container(text(""))
                                .width(Length::FillPortion(7))
                                .height(Length::Fill),
                        );
                    }
                }
                rows = rows.push(cells);
            }
        }
        let instructions = match app.selection.remaining() {
            Some(left) if app.timers.snapshot().paused => format!(
                "Select a value or NEXT. Random paused ({}s).",
                timers::visible_seconds(left)
            ),
            Some(left) => format!(
                "Select a value or NEXT. Random in {}s.",
                timers::visible_seconds(left)
            ),
            None => "Select a value or press NEXT for a random question.".to_owned(),
        };
        let mut view = column![text(instructions).size(18)];
        if band < columns {
            view = view.push(text("Long themes continue on the next row.").size(15));
        }
        view.push(scrollable(rows).height(Length::Fill))
            .spacing(12)
            .into()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_wide_themes_wrap_without_splitting_prices_and_normal_tables_fit() {
        assert_eq!(columns_per_band(548.0, 5, 3), 5);
        assert_eq!(columns_per_band(745.0, 5, 4), 5);
        assert_eq!(columns_per_band(548.0, 5, 4), 3);
        assert_eq!(columns_per_band(548.0, 9, 4), 3);
        assert_eq!(columns_per_band(548.0, 8, 3), 4);
        assert_eq!(columns_per_band(745.0, 8, 3), 4);
        assert_eq!(columns_per_band(745.0, 9, 3), 5);
        assert_eq!(columns_per_band(1318.0, 8, 4), 8);
        assert_eq!(columns_per_band(548.0, 5, 10), 2);
        assert_eq!(columns_per_band(100.0, 0, 3), 1);
    }

    #[test]
    fn long_theme_names_shrink_to_fit_their_cell() {
        assert_eq!(theme_font_size("Аниме", 300.0, 60.0), 20);
        let long =
            "Ахуеть только 2 раунд? Как же мы запарились, ПОЁМ ВСЕ ВМЕСТЕ, МАХНУВ РУКОЙ ВПЕРЁД";
        let size = theme_font_size(long, 300.0, 60.0);
        assert!(size < 20, "{size}");
        let per_line = ((300.0 - 8.0) / (size as f32 * 0.58)).floor();
        let lines = (long.chars().count() as f32 / per_line).ceil();
        assert!(lines * size as f32 * 1.3 <= 54.0 || size == 11);
    }
}
