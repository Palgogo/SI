//! Read-only audience rendering, derived from exactly the same host state.
//! Palette/geometry based on docs/linux/screenshots/board-table.png and board-video.png:
//! navy backdrop, cards across the top, 40/60 theme/value grid, white type.
use crate::Message;
use iced::widget::{Column, Row, column, container, text};
use iced::{Border, Color, Element, Font, Length, Size, Theme, alignment, font};
use si_host::{AudienceContent, Host};

const BACK: Color = Color::from_rgb(10.0 / 255.0, 14.0 / 255.0, 48.0 / 255.0);
const BANNER: Color = Color::from_rgb(7.0 / 255.0, 10.0 / 255.0, 34.0 / 255.0);
const CARD: Color = Color::from_rgb(14.0 / 255.0, 18.0 / 255.0, 53.0 / 255.0);
const SCORE: Color = Color::from_rgb(5.0 / 255.0, 6.0 / 255.0, 31.0 / 255.0);
const TOPIC: Color = Color::from_rgb(22.0 / 255.0, 26.0 / 255.0, 59.0 / 255.0);
const VALUE: Color = Color::from_rgb(47.0 / 255.0, 50.0 / 255.0, 79.0 / 255.0);
const OUTLINE: Color = Color::from_rgb(65.0 / 255.0, 69.0 / 255.0, 97.0 / 255.0);
const WHITE: Color = Color::WHITE;
const TYPE: Font = Font {
    family: font::Family::Name("Geologica Roman"),
    weight: font::Weight::Bold,
    ..Font::DEFAULT
};

#[derive(Debug)]
struct Metrics {
    cards: f32,
    banner: f32,
    gap: f32,
    name: f32,
    score: f32,
    topic: f32,
    value: f32,
    large: f32,
}

impl Metrics {
    fn new(size: Size, players: usize, themes: usize, columns: usize) -> Self {
        let w = size.width.max(480.0);
        let h = size.height.max(300.0);
        let scale = (w / 1920.0).min(h / 1080.0);
        let player_width = w / players.max(1) as f32;
        let row_height = h * 0.83 / themes.max(1) as f32;
        let cell_width = w * 0.60 / columns.max(1) as f32;
        Self {
            cards: h * 0.122,
            banner: h * 0.043,
            gap: (4.0 * scale).clamp(2.0, 6.0),
            name: (44.0 * scale).min(player_width * 0.29).max(12.0),
            score: (44.0 * scale).min(player_width * 0.28).max(12.0),
            topic: (58.0 * scale).min(row_height * 0.42).max(12.0),
            value: (100.0 * scale)
                .min(row_height * 0.58)
                .min(cell_width * 0.43)
                .max(12.0),
            large: (78.0 * scale).max(18.0),
        }
    }
}

fn fit_label(label: &str, max_size: f32, width: f32) -> f32 {
    // Conservative glyph-width bound for mixed Cyrillic and Latin.
    max_size
        .min(width / (label.chars().count().max(1) as f32 * 0.70))
        .max(10.0)
}

fn panel(
    background: Color,
    border_color: Color,
    radius: f32,
    width: f32,
) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(background.into()),
        text_color: Some(WHITE),
        border: Border {
            color: border_color,
            width,
            radius: radius.into(),
        },
        ..container::Style::default()
    }
}

fn centered<'a>(label: impl Into<String>, size: f32) -> iced::widget::Text<'a> {
    text(label.into())
        .font(TYPE)
        .size(size)
        .color(WHITE)
        .width(Length::Fill)
        .align_x(alignment::Horizontal::Center)
}

pub fn view(host: &Host, size: Size) -> Element<'_, Message> {
    let themes = &host.round().themes;
    let columns = themes
        .iter()
        .map(|theme| theme.cells.len())
        .max()
        .unwrap_or(1)
        .max(1);
    let metrics = Metrics::new(size, host.players().len(), themes.len(), columns);
    let mut scores = Row::new()
        .spacing(metrics.gap)
        .padding(metrics.gap)
        .height(metrics.cards);
    let player_width = size.width / host.players().len() as f32;
    for (index, name) in host.players().iter().enumerate() {
        let score = host.score(index).unwrap_or_default().to_string();
        let card = column![
            container(centered(
                name,
                fit_label(name, metrics.name, player_width - 12.0)
            ))
            .center_x(Length::Fill)
            .center_y(Length::FillPortion(5)),
            container(centered(
                &score,
                fit_label(&score, metrics.score, player_width - 12.0)
            ))
            .center_x(Length::Fill)
            .center_y(Length::FillPortion(4))
            .style(panel(SCORE, CARD, 4.0, 1.0))
        ]
        .height(Length::Fill)
        .spacing(2);
        scores = scores.push(
            container(card)
                .width(Length::FillPortion(1))
                .height(Length::Fill)
                .padding(metrics.gap)
                .style(panel(CARD, OUTLINE, 7.0, 1.0)),
        );
    }

    let (heading, body): (String, Element<'_, Message>) = match host.audience() {
        AudienceContent::Table { round, available } => {
            let mut rows = Column::new()
                .spacing(metrics.gap)
                .height(Length::Fill)
                .padding(metrics.gap);
            for theme in &round.themes {
                let mut row = Row::new()
                    .spacing(metrics.gap)
                    .height(Length::FillPortion(1));
                row = row.push(
                    container(centered(
                        &theme.name,
                        fit_label(&theme.name, metrics.topic, size.width * 0.38),
                    ))
                    .center_x(Length::FillPortion(
                        (2 * columns).min(u16::MAX as usize) as u16
                    ))
                    .center_y(Length::Fill)
                    .style(panel(TOPIC, OUTLINE, 3.0, 1.5)),
                );
                for idx in 0..columns {
                    let cell = theme.cells.get(idx);
                    let is_live = cell.is_some_and(|c| available.contains(&c.id));
                    let value = cell
                        .filter(|_| is_live)
                        .map(|c| c.price.to_string())
                        .unwrap_or_default();
                    row = row.push(
                        container(centered(
                            &value,
                            fit_label(
                                &value,
                                metrics.value,
                                size.width * 0.60 / columns as f32 - 10.0,
                            ),
                        ))
                        .center_x(Length::FillPortion(3))
                        .center_y(Length::Fill)
                        .style(panel(
                            if is_live { VALUE } else { TOPIC },
                            OUTLINE,
                            3.0,
                            1.5,
                        )),
                    );
                }
                rows = rows.push(row);
            }
            (String::new(), rows.into())
        }
        AudienceContent::Question { theme, price, text } => (
            format!("{theme}, {price}"),
            content(text, size, metrics.large),
        ),
        AudienceContent::Answer { theme, price, text } => (
            format!("{theme}, {price} • Answer"),
            content(text, size, metrics.large),
        ),
        AudienceContent::Finished => (
            "Game finished".into(),
            content("Final scores", size, metrics.large),
        ),
    };
    let banner = container(centered(heading, (metrics.banner * 0.61).max(12.0)))
        .center_x(Length::Fill)
        .center_y(metrics.banner)
        .style(panel(BANNER, BANNER, 0.0, 0.0));
    container(
        column![scores, banner, body]
            .height(Length::Fill)
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(panel(BACK, BACK, 0.0, 0.0))
    .into()
}

fn content(value: &str, size: Size, preferred: f32) -> Element<'_, Message> {
    let usable_w = size.width * 0.90;
    let usable_h = size.height * 0.75;
    let chars = value.chars().count().max(1) as f32;
    let fit = (usable_w * usable_h / (chars * 0.9))
        .sqrt()
        .min(preferred)
        .max(15.0);
    container(centered(value, fit))
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding((size.width * 0.025).max(8.0))
        .style(panel(
            BACK,
            WHITE,
            3.0,
            (size.width / 240.0).clamp(3.0, 8.0),
        ))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proportional_grid_keeps_original_sizes_on_full_hd() {
        let m = Metrics::new(Size::new(1920.0, 1080.0), 10, 5, 5);
        assert!((m.cards - 132.0).abs() < 1.0);
        assert!((m.banner - 46.0).abs() < 1.0);
        assert!(m.value > 90.0 && m.value <= 100.0);
        assert!(m.topic > 50.0);
    }
    #[test]
    fn smaller_window_reduces_glyphs_and_long_names_fit() {
        let big = Metrics::new(Size::new(1920.0, 1080.0), 10, 5, 5);
        let small = Metrics::new(Size::new(820.0, 640.0), 10, 5, 5);
        assert!(small.value < big.value);
        assert!(small.cards < big.cards);
        assert!(fit_label("A very long player name", small.name, 70.0) < small.name);
    }
}
