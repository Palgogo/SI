//! Read-only audience rendering, derived from exactly the same host state.
//! Palette/geometry based on docs/linux/screenshots/board-table.png and board-video.png:
//! navy backdrop, cards across the top, 40/60 theme/value grid, white type.
use crate::Message;
use crate::timers::{TimerSnapshot, countdown_label};
use iced::widget::{Column, Row, column, container, image, row, text};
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
    card_rows: usize,
    players_per_row: usize,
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
        let card_rows = if w < 1100.0 && players > 5 { 2 } else { 1 };
        let players_per_row = players.max(1).div_ceil(card_rows);
        let player_width = w / players_per_row as f32;
        let cards = h * if card_rows == 1 { 0.122 } else { 0.224 };
        let banner = h * 0.043;
        let row_height = (h - cards - banner) / themes.max(1) as f32;
        let card_height = cards / card_rows as f32;
        let cell_width = w * 0.60 / columns.max(1) as f32;
        Self {
            cards,
            card_rows,
            players_per_row,
            banner,
            gap: (4.0 * scale).clamp(2.0, 6.0),
            name: (44.0 * scale)
                .min(player_width * 0.29)
                .min(card_height * 0.40)
                .max(12.0),
            score: (44.0 * scale)
                .min(player_width * 0.28)
                .min(card_height * 0.38)
                .max(12.0),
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

fn short_label(label: &str, width: f32) -> String {
    let count = (width / 8.0).floor().max(2.0) as usize;
    if label.chars().count() > count {
        label
            .chars()
            .take(count.saturating_sub(1))
            .chain(std::iter::once('…'))
            .collect()
    } else {
        label.to_owned()
    }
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

pub fn view(host: &Host, size: Size, revision: u64, clocks: TimerSnapshot) -> Element<'_, Message> {
    // Tiny-skia's incremental damage can leave pixels from a long question
    // when the next value is shorter. Changing the opaque full-size background
    // by one blue-channel unit invalidates the entire board on a game action.
    let repaint_back = repaint_background(revision);
    let themes = &host.round().themes;
    let columns = themes
        .iter()
        .map(|theme| theme.cells.len())
        .max()
        .unwrap_or(1)
        .max(1);
    let metrics = Metrics::new(size, host.players().len(), themes.len(), columns);
    let mut scores = Column::new()
        .spacing(if metrics.card_rows > 1 {
            metrics.gap
        } else {
            0.0
        })
        .padding(metrics.gap)
        .height(metrics.cards);
    let player_width = size.width / metrics.players_per_row as f32;
    for (row_index, names) in host.players().chunks(metrics.players_per_row).enumerate() {
        let mut line = Row::new()
            .spacing(metrics.gap)
            .height(Length::FillPortion(1));
        for (index, name) in names.iter().enumerate() {
            let index = row_index * metrics.players_per_row + index;
            let score = host.score(index).unwrap_or_default().to_string();
            let shown = short_label(name, player_width - 12.0);
            let card = column![
                container(centered(
                    &shown,
                    fit_label(&shown, metrics.name, player_width - 12.0)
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
            line = line.push(
                container(card)
                    .width(Length::FillPortion(1))
                    .height(Length::Fill)
                    .padding(metrics.gap)
                    .style(panel(CARD, OUTLINE, 7.0, 1.0)),
            );
        }
        // Keep equal column widths with odd player counts in the wrapping layout.
        for _ in names.len()..metrics.players_per_row {
            line = line.push(
                container(text(""))
                    .width(Length::FillPortion(1))
                    .height(Length::Fill),
            );
        }
        scores = scores.push(line);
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
            content(text, size, metrics.large, repaint_back),
        ),
        AudienceContent::ImageQuestion { theme, price, .. }
        | AudienceContent::ImageAnswer { theme, price, .. } => (
            if host.screen() == si_host::Screen::Reveal {
                format!("{theme}, {price} • Answer")
            } else {
                format!("{theme}, {price}")
            },
            container(
                image(host.current_image().expect("validated image").clone())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(iced::ContentFit::Contain),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .padding((size.width * 0.025).max(8.0))
            .style(panel(
                repaint_back,
                WHITE,
                3.0,
                (size.width / 240.0).clamp(3.0, 8.0),
            ))
            .into(),
        ),
        AudienceContent::CaptionImage {
            theme,
            price,
            caption,
            caption_first,
            revealed,
            ..
        } => {
            let caption: Element<'_, Message> = container(content(
                caption,
                Size::new(size.width, size.height * 0.30),
                metrics.large * 0.55,
                repaint_back,
            ))
            .height(Length::FillPortion(3))
            .width(Length::Fill)
            .into();
            let picture: Element<'_, Message> = container(
                image(host.current_image().expect("validated image").clone())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(iced::ContentFit::Contain),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .padding(metrics.gap)
            .height(Length::FillPortion(7))
            .width(Length::Fill)
            .style(panel(repaint_back, WHITE, 3.0, 3.0))
            .into();
            let body = if caption_first {
                column![caption, picture]
            } else {
                column![picture, caption]
            };
            (
                if revealed {
                    format!("{theme}, {price} • Answer")
                } else {
                    format!("{theme}, {price}")
                },
                body.height(Length::Fill)
                    .width(Length::Fill)
                    .spacing(metrics.gap)
                    .into(),
            )
        }
        AudienceContent::CaptionMedia {
            theme,
            price,
            caption,
            kind,
            caption_first,
            revealed,
        } => {
            let caption: Element<'_, Message> = container(content(
                caption,
                Size::new(size.width, size.height * 0.55),
                metrics.large * 0.72,
                repaint_back,
            ))
            .height(Length::FillPortion(7))
            .width(Length::Fill)
            .into();
            let status = if kind == "audio" {
                "Audio • native playback"
            } else {
                "Video • separate playback window"
            };
            let status: Element<'_, Message> = container(content(
                status,
                Size::new(size.width, size.height * 0.20),
                metrics.large * 0.35,
                repaint_back,
            ))
            .height(Length::FillPortion(3))
            .width(Length::Fill)
            .into();
            let body = if caption_first {
                column![caption, status]
            } else {
                column![status, caption]
            };
            (
                if revealed {
                    format!("{theme}, {price} • Answer")
                } else {
                    format!("{theme}, {price}")
                },
                body.height(Length::Fill)
                    .width(Length::Fill)
                    .spacing(metrics.gap)
                    .into(),
            )
        }
        AudienceContent::MediaQuestion { theme, price, kind } => (
            format!("{theme}, {price}"),
            content(
                if kind == "audio" {
                    "Audio question"
                } else {
                    "Video question • separate playback window"
                },
                size,
                metrics.large,
                repaint_back,
            ),
        ),
        AudienceContent::MediaAnswer { theme, price, kind } => (
            format!("{theme}, {price} • Answer"),
            content(
                if kind == "audio" {
                    "Audio answer"
                } else {
                    "Video answer • separate playback window"
                },
                size,
                metrics.large,
                repaint_back,
            ),
        ),
        AudienceContent::Answer { theme, price, text } => (
            format!("{theme}, {price} • Answer"),
            content(text, size, metrics.large, repaint_back),
        ),
        AudienceContent::Finished => (
            "Game finished".into(),
            content("Final scores", size, metrics.large, repaint_back),
        ),
    };
    let caption_size = (metrics.banner * 0.61).max(12.0);
    // Keep the content/title centered. The answer countdown is a read-only
    // chip in the existing banner and never consumes space from the question.
    let caption: Element<'_, Message> = if let Some(remaining) = clocks.answer {
        let side = (size.width * 0.25).clamp(116.0, 240.0);
        let heading_width = (size.width - 2.0 * side).max(96.0);
        let heading = short_label(&heading, heading_width);
        let label = if remaining.is_zero() {
            "TIME UP".to_owned()
        } else {
            format!(
                "{} {}",
                if clocks.paused { "PAUSED" } else { "TIME" },
                countdown_label(Some(remaining)),
            )
        };
        let accent = if clocks.paused || remaining.is_zero() {
            Color::from_rgb8(255, 181, 82)
        } else {
            WHITE
        };
        // Refresh the small opaque chip when its digits change, not the board body.
        let chip = Color::from_rgb8(7, 10, 34 + (clocks.paint_epoch % 2) as u8);
        row![
            container(text("")).width(side),
            container(centered(
                &heading,
                fit_label(&heading, caption_size, heading_width),
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
            container(centered(&label, fit_label(&label, caption_size, side - 6.0)).color(accent),)
                .width(side)
                .center_x(side)
                .center_y(Length::Fill)
                .style(panel(chip, chip, 0.0, 0.0)),
        ]
        .height(metrics.banner)
        .width(Length::Fill)
        .into()
    } else {
        container(centered(heading, caption_size))
            .center_x(Length::Fill)
            .center_y(metrics.banner)
            .into()
    };
    let banner = container(caption)
        .width(Length::Fill)
        .height(metrics.banner)
        .style(panel(BANNER, BANNER, 0.0, 0.0));
    container(
        column![scores, banner, body]
            .height(Length::Fill)
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(panel(repaint_back, repaint_back, 0.0, 0.0))
    .into()
}

fn repaint_background(revision: u64) -> Color {
    if revision.is_multiple_of(2) {
        BACK
    } else {
        Color::from_rgb8(10, 14, 49)
    }
}

fn content(value: &str, size: Size, preferred: f32, background: Color) -> Element<'_, Message> {
    let usable_w = size.width * 0.90;
    let usable_h = size.height * if size.width < 1100.0 { 0.65 } else { 0.75 };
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
            background,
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
        assert_eq!(big.card_rows, 1);
        assert_eq!(small.card_rows, 2);
        assert_eq!(small.players_per_row, 5);
        assert!(fit_label("A very long player name", small.name, 70.0) < small.name);
        assert!(short_label("A very long player name", 70.0).ends_with('…'));
        assert_eq!(short_label("Борис", 70.0), "Борис");
    }
    #[test]
    fn standard_widescreen_and_compact_board_values_fit_with_margin() {
        for size in [
            Size::new(1920.0, 1080.0),
            Size::new(1280.0, 720.0),
            Size::new(820.0, 640.0),
            Size::new(480.0, 300.0),
        ] {
            let m = Metrics::new(size, 10, 5, 5);
            let width = size.width * 0.60 / 5.0 - 10.0;
            let glyphs = fit_label("500", m.value, width);
            assert!(glyphs * 3.0 * 0.7 <= width + 0.01);
            assert!(m.cards + m.banner < size.height * 0.35);
        }
    }
    #[test]
    fn each_game_revision_invalidates_opaque_board_background() {
        let first = repaint_background(0);
        let second = repaint_background(1);
        assert_ne!(first, second);
        assert_eq!(first, repaint_background(2));
        assert_eq!(first.a, 1.0);
        assert!((first.b - second.b).abs() < 0.004);
    }
    #[test]
    fn audience_text_has_strong_contrast_on_original_palette() {
        fn luminance(c: Color) -> f32 {
            let transfer = |x: f32| {
                if x <= 0.04045 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * transfer(c.r) + 0.7152 * transfer(c.g) + 0.0722 * transfer(c.b)
        }
        for background in [BACK, BANNER, CARD, SCORE, TOPIC, VALUE] {
            assert!(1.05 / (luminance(background) + 0.05) > 7.0);
        }
    }
}
