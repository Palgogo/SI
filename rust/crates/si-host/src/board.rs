//! Read-only audience rendering, derived from exactly the same host state.
//! Palette/geometry based on docs/linux/screenshots/board-table.png and board-video.png:
//! navy backdrop, cards across the top, 40/60 theme/value grid, white type.
use crate::Message;
use crate::timers::{TimerSnapshot, countdown_label};
use iced::widget::{Column, Row, column, container, image, row, text};
use iced::{Border, Color, Element, Font, Length, Size, Theme, alignment, font};
use si_host::{AudienceContent, Host, OptionCard, OptionState, Screen, ScreenVisual};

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
            topic: (78.0 * scale).min(row_height * 0.42).max(12.0),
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

/// Estimate wrapped lines conservatively for mixed Cyrillic and Latin.
fn wrapped_lines(value: &str, line_units: f32) -> usize {
    fn units(word: &str) -> f32 {
        word.chars()
            .map(|c| match c {
                'M' | 'W' | 'М' | 'Ш' | 'Щ' | 'Ж' | 'Ю' | 'Ы' | 'Ф' | 'ш' | 'щ' | 'ж' | 'ы' => {
                    1.0
                }
                '.' | ',' | ':' | '!' | 'i' | 'l' => 0.40,
                _ => 0.70,
            })
            .sum()
    }
    let mut total = 0usize;
    for paragraph in value.split('\n') {
        let mut lines = 1usize;
        let mut used = 0.0;
        for word in paragraph.split_whitespace() {
            let width = units(word);
            if used > 0.0 && used + 0.40 + width > line_units {
                lines += 1;
                used = 0.0;
            }
            if width > line_units {
                // Very long words can break at glyph boundaries.
                let extra = (width / line_units).ceil() as usize - 1;
                lines += extra;
                used = width - extra as f32 * line_units;
            } else {
                used += if used > 0.0 { 0.40 + width } else { width };
            }
        }
        total += lines;
    }
    total.max(1)
}

/// Fit whole wrapped lines within the available region, not just character count.
fn wrapped_font(value: &str, width: f32, height: f32, preferred: f32) -> (f32, usize) {
    let mut font = preferred;
    while font > 10.0 {
        let lines = wrapped_lines(value, (width / font).max(1.0));
        if font * 1.35 * lines as f32 <= height {
            return (font, lines);
        }
        font *= 0.95;
    }
    (10.0, wrapped_lines(value, (width / 10.0).max(1.0)))
}

fn mixed_caption(value: &str, stage: Size, preferred: f32) -> (f32, f32) {
    let (font, lines) = wrapped_font(value, stage.width * 0.95, stage.height * 0.38, preferred);
    let height = (font * 1.35 * lines as f32 + 16.0).min(stage.height * 0.42);
    (font, height)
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
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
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
    // The original round table uses a small empty banner; active stages
    // reserve a taller label so it is readable from the back of a room.
    let banner_height = if host.screen() == Screen::Table {
        metrics.banner
    } else {
        size.height * 0.061
    };
    let available_height = (size.height - metrics.cards - banner_height).max(1.0);
    let options = host.answer_options();
    let options_height = options.as_ref().map_or(0.0, |options| {
        let fraction = if options.len() <= 2 { 0.25 } else { 0.39 };
        (available_height * fraction).max(1.0)
    });
    let replic = host.replic_overlay();
    let replic_height = replic.map_or(0.0, |_| (available_height * 0.14).max(1.0));
    let stage_size = Size::new(
        size.width,
        (available_height - options_height - replic_height).max(1.0),
    );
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
                        wrapped_font(
                            &theme.name,
                            size.width * 0.40 - 20.0,
                            stage_size.height / themes.len().max(1) as f32 - 12.0,
                            metrics.topic,
                        )
                        .0,
                    ))
                    .center_x(Length::FillPortion(
                        (2 * columns).min(u16::MAX as usize) as u16
                    ))
                    .center_y(Length::Fill)
                    .padding(metrics.gap + 3.0)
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
        AudienceContent::SpecialSetup { title, text } => (
            title.to_owned(),
            stage_frame(
                centered(text, metrics.large).into(),
                stage_size,
                repaint_back,
                false,
            ),
        ),
        AudienceContent::FinalThemes { round, remaining } => {
            let mut rows = Column::new()
                .spacing(metrics.gap)
                .height(Length::Fill)
                .padding(metrics.gap);
            for (index, theme) in round.themes.iter().enumerate() {
                if theme.name.is_empty() || theme.cells.is_empty() {
                    continue;
                }
                let active = remaining.iter().any(|id| id.theme == index);
                let label = if active { theme.name.as_str() } else { "" };
                rows = rows.push(
                    container(centered(
                        label,
                        wrapped_font(
                            label,
                            size.width * 0.94,
                            stage_size.height / round.themes.len().max(1) as f32 - 12.0,
                            metrics.large,
                        )
                        .0,
                    ))
                    .center_x(Length::Fill)
                    .center_y(Length::FillPortion(1))
                    .padding(metrics.gap + 3.0)
                    .style(panel(
                        if active { VALUE } else { BACK },
                        if active { OUTLINE } else { BACK },
                        4.0,
                        1.5,
                    )),
                );
            }
            ("Final themes".into(), rows.into())
        }
        AudienceContent::FinalWagers { theme } => (
            format!("Final • {theme}"),
            content(
                "Place your wagers",
                stage_size,
                metrics.large,
                repaint_back,
                false,
            ),
        ),
        AudienceContent::Question { theme, price, text } => (
            public_stage_heading(host, theme, price, false),
            content(text, stage_size, metrics.large, repaint_back, false),
        ),
        AudienceContent::ImageQuestion { theme, price, .. }
        | AudienceContent::ImageAnswer { theme, price, .. } => {
            let revealed = host.screen() == Screen::Reveal;
            (
                public_stage_heading(host, theme, price, revealed),
                stage_frame(picture(host), stage_size, repaint_back, revealed),
            )
        }
        AudienceContent::CaptionImage {
            theme,
            price,
            caption,
            caption_first,
            revealed,
            ..
        } => {
            let caption = caption_region(caption, stage_size, metrics.large);
            let picture = picture(host);
            let body = if caption_first {
                column![caption, picture]
            } else {
                column![picture, caption]
            };
            (
                public_stage_heading(host, theme, price, revealed),
                stage_frame(
                    body.height(Length::Fill).width(Length::Fill).into(),
                    stage_size,
                    repaint_back,
                    revealed,
                ),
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
            let caption = caption_region(caption, stage_size, metrics.large);
            let status = if kind == "audio" {
                "Audio • native playback"
            } else {
                "Video • separate playback window"
            };
            let status = container(centered(status, metrics.large * 0.42))
                .center_x(Length::Fill)
                .center_y(Length::Fill);
            let body = if caption_first {
                column![caption, status]
            } else {
                column![status, caption]
            };
            (
                public_stage_heading(host, theme, price, revealed),
                stage_frame(
                    body.height(Length::Fill).width(Length::Fill).into(),
                    stage_size,
                    repaint_back,
                    revealed,
                ),
            )
        }
        AudienceContent::ImageGroup {
            theme,
            price,
            items,
            background_audio,
            revealed,
        } => (
            public_stage_heading(host, theme, price, revealed),
            stage_frame(
                picture_group(host, items, stage_size, metrics.large, background_audio),
                stage_size,
                repaint_back,
                revealed,
            ),
        ),
        AudienceContent::MediaQuestion { theme, price, kind } => (
            public_stage_heading(host, theme, price, false),
            content(
                if kind == "audio" {
                    "Audio question"
                } else {
                    "Video question • separate playback window"
                },
                stage_size,
                metrics.large,
                repaint_back,
                false,
            ),
        ),
        AudienceContent::MediaAnswer { theme, price, kind } => (
            public_stage_heading(host, theme, price, true),
            content(
                if kind == "audio" {
                    "Audio answer"
                } else {
                    "Video answer • separate playback window"
                },
                stage_size,
                metrics.large,
                repaint_back,
                true,
            ),
        ),
        AudienceContent::Answer { theme, price, text } => (
            public_stage_heading(host, theme, price, true),
            content(text, stage_size, metrics.large, repaint_back, true),
        ),
        AudienceContent::ShowmanReplic {
            theme,
            price,
            text,
            revealed,
        } => (
            public_stage_heading(host, theme, price, revealed),
            stage_frame(
                column![
                    centered("Showman", metrics.large * 0.45),
                    centered(
                        text,
                        wrapped_font(
                            text,
                            stage_size.width * 0.94,
                            stage_size.height * 0.7,
                            metrics.large
                        )
                        .0
                    ),
                ]
                .spacing(10)
                .into(),
                stage_size,
                repaint_back,
                revealed,
            ),
        ),
        AudienceContent::UnsupportedHtml {
            theme,
            price,
            revealed,
        } => (
            public_stage_heading(host, theme, price, revealed),
            content(
                "Embedded HTML is unavailable in this native preview",
                stage_size,
                metrics.large,
                repaint_back,
                revealed,
            ),
        ),
        AudienceContent::Finished => (
            "Game finished".into(),
            content(
                "Final scores",
                stage_size,
                metrics.large,
                repaint_back,
                true,
            ),
        ),
    };
    let heading =
        if host.is_final_round() && matches!(host.screen(), Screen::Question | Screen::Reveal) {
            let theme = &host.round().themes[host.current_id().expect("final selected").theme].name;
            if host.screen() == Screen::Reveal {
                format!("Right answer • {theme}")
            } else {
                format!("Final • {theme}")
            }
        } else {
            heading
        };
    let caption_size = (banner_height * 0.61).max(12.0);
    // Keep the content/title centered. The answer countdown is a read-only
    // chip in the existing banner and never consumes space from the question.
    let caption: Element<'_, Message> = if let Some(remaining) = clocks.answer.or(clocks.content) {
        let content_clock = clocks.answer.is_none();
        let side = (size.width * 0.25).clamp(116.0, 240.0);
        let heading_width = (size.width - 2.0 * side).max(96.0);
        let heading = short_label(&heading, heading_width);
        let label = if remaining.is_zero() {
            if content_clock {
                "HOLD DONE"
            } else {
                "TIME UP"
            }
            .to_owned()
        } else {
            format!(
                "{} {}",
                if clocks.paused {
                    "PAUSED"
                } else if content_clock {
                    "HOLD"
                } else {
                    "TIME"
                },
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
        .height(banner_height)
        .width(Length::Fill)
        .into()
    } else {
        container(centered(heading, caption_size))
            .center_x(Length::Fill)
            .center_y(banner_height)
            .into()
    };
    let banner = container(caption)
        .width(Length::Fill)
        .height(banner_height)
        .style(panel(BANNER, BANNER, 0.0, 0.0));
    let mut layout = column![scores, banner];
    if let Some(replic) = replic {
        layout = layout.push(
            container(centered(
                format!("Showman • {replic}"),
                wrapped_font(
                    replic,
                    size.width * 0.94,
                    replic_height * 0.82,
                    metrics.large * 0.6,
                )
                .0,
            ))
            .center_x(Length::Fill)
            .center_y(replic_height)
            .style(panel(CARD, OUTLINE, 3.0, 1.0)),
        );
    }
    layout = layout.push(body);
    if let Some(options) = options {
        layout = layout.push(answer_options(
            host,
            options,
            Size::new(size.width, options_height),
            metrics.large,
        ));
    }
    container(layout.height(Length::Fill).width(Length::Fill))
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

fn public_stage_heading(host: &Host, theme: &str, price: i32, revealed: bool) -> String {
    if host.is_final_round() {
        if revealed {
            format!("Final • {theme} • Right answer")
        } else {
            format!("Final • {theme}")
        }
    } else if host
        .special_session()
        .is_some_and(|session| session.hidden_stakes())
    {
        if revealed {
            format!("{theme} • Right answer")
        } else {
            format!("{theme} • Hidden stakes")
        }
    } else {
        stage_heading(theme, price, revealed)
    }
}

fn stage_heading(theme: &str, price: i32, revealed: bool) -> String {
    if revealed {
        format!("{theme}, {price} • Right answer")
    } else {
        format!("{theme}, {price}")
    }
}

/// One common stage for text and media. A question has a single white
/// outline, like the original. A reveal has a distinct banner and no outline.
fn stage_frame<'a>(
    body: Element<'a, Message>,
    size: Size,
    background: Color,
    revealed: bool,
) -> Element<'a, Message> {
    let border = if revealed {
        0.0
    } else {
        (size.width / 160.0).clamp(3.0, 10.0)
    };
    container(body)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding((size.width / 100.0).clamp(8.0, 20.0))
        .style(panel(background, WHITE, 3.0, border))
        .into()
}

fn picture(host: &Host) -> Element<'_, Message> {
    picture_handle(
        host.point_reveal_image()
            .or_else(|| host.current_image())
            .expect("validated image"),
    )
}

fn answer_options<'a>(
    host: &'a Host,
    options: Vec<OptionCard<'a>>,
    size: Size,
    preferred: f32,
) -> Element<'a, Message> {
    let rows = options.len().div_ceil(2).max(1);
    let mut grid = Column::new().spacing(5).padding(5).height(size.height);
    for pair in options.chunks(2) {
        let mut line = Row::new().spacing(5).height(Length::FillPortion(1));
        for option in pair {
            let color = match option.state {
                OptionState::Normal => VALUE,
                OptionState::Active => Color::from_rgb8(135, 92, 0),
                OptionState::Wrong => Color::from_rgb8(122, 34, 39),
                OptionState::Correct => Color::from_rgb8(24, 107, 48),
            };
            let state_label = match option.state {
                OptionState::Normal => "",
                OptionState::Active => " • Selected",
                OptionState::Wrong => " • Incorrect",
                OptionState::Correct => " • Correct",
            };
            let label = format!("{}{}", option.label, state_label);
            let card: Element<'a, Message> = match option.content {
                ScreenVisual::Text(value) => {
                    let text = format!("{label}. {value}");
                    let font = wrapped_font(
                        &text,
                        size.width * 0.45,
                        size.height / rows as f32 * 0.8,
                        preferred * 0.65,
                    )
                    .0;
                    container(centered(text, font))
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .into()
                }
                ScreenVisual::Image(reference) => column![
                    centered(label, (preferred * 0.45).max(11.0)),
                    picture_handle(
                        host.image_handle(reference)
                            .expect("validated option image")
                    ),
                ]
                .height(Length::Fill)
                .width(Length::Fill)
                .into(),
            };
            line = line.push(
                container(card)
                    .width(Length::FillPortion(1))
                    .height(Length::Fill)
                    .padding(4)
                    .style(panel(color, OUTLINE, 4.0, 1.0)),
            );
        }
        if pair.len() == 1 {
            line = line.push(container(text("")).width(Length::FillPortion(1)));
        }
        grid = grid.push(line);
    }
    grid.into()
}

fn picture_handle(handle: &iced::widget::image::Handle) -> Element<'_, Message> {
    container(
        image(handle.clone())
            .width(Length::Fill)
            .height(Length::Fill)
            // Preserve natural resolution, centered within the remaining
            // stage. Never crop, stretch or upscale an authored photograph.
            .content_fit(iced::ContentFit::ScaleDown),
    )
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .into()
}

/// Match the original webtable's ordered text groups and contiguous visual
/// groups. With two images, a wide stage uses two columns; a tall stage uses
/// two rows. A caption explicitly between the images remains between them.
fn picture_group<'a>(
    host: &'a Host,
    items: Vec<ScreenVisual<'a>>,
    size: Size,
    preferred: f32,
    background_audio: bool,
) -> Element<'a, Message> {
    let mut body = Column::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .spacing(8);
    let image_count = items
        .iter()
        .filter(|item| matches!(item, ScreenVisual::Image(_)))
        .count();
    let pair_images = image_count > 2 || size.width >= size.height;
    let mut items = items.into_iter().peekable();
    while let Some(item) = items.next() {
        match item {
            ScreenVisual::Text(value) => {
                body = body.push(caption_region(value, size, preferred));
            }
            ScreenVisual::Image(reference) => {
                let first = picture_handle(host.image_handle(reference).expect("validated image"));
                if pair_images && let Some(ScreenVisual::Image(second)) = items.peek().copied() {
                    items.next();
                    let second =
                        picture_handle(host.image_handle(second).expect("validated image"));
                    body = body.push(
                        row![first, second]
                            .spacing(8)
                            .width(Length::Fill)
                            .height(Length::Fill),
                    );
                } else {
                    body = body.push(first);
                }
            }
        }
    }
    if background_audio {
        body = body.push(
            container(centered(
                "Audio • native playback",
                (preferred * 0.32).clamp(12.0, 30.0),
            ))
            .center_x(Length::Fill)
            .height((size.height * 0.07).clamp(20.0, 42.0)),
        );
    }
    body.into()
}

fn caption_region(value: &str, size: Size, preferred: f32) -> Element<'_, Message> {
    let (font, height) = mixed_caption(value, size, preferred);
    container(centered(value, font))
        .center_x(Length::Fill)
        .center_y(height)
        .padding([0.0, 8.0])
        .into()
}

fn content(
    value: &str,
    size: Size,
    preferred: f32,
    background: Color,
    revealed: bool,
) -> Element<'_, Message> {
    let (fit, _) = wrapped_font(value, size.width * 0.90, size.height * 0.90, preferred);
    stage_frame(centered(value, fit).into(), size, background, revealed)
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
    fn wrapped_theme_keeps_room_for_readable_two_lines() {
        let title = "Литература и кино";
        let size = Size::new(1280.0, 720.0);
        let m = Metrics::new(size, 2, 3, 5);
        let row_height = (size.height - m.cards - m.banner) / 3.0 - 12.0;
        let (font, lines) = wrapped_font(title, size.width * 0.4 - 20.0, row_height, m.topic);
        assert!(font > fit_label(title, m.topic, size.width * 0.38));
        assert!(font >= 48.0 && lines <= 2);
    }

    #[test]
    fn mixed_caption_uses_full_size_and_leaves_image_area() {
        let question = "Какая планета на этом снимке?";
        for size in [
            Size::new(1920.0, 1080.0),
            Size::new(1280.0, 720.0),
            Size::new(820.0, 640.0),
        ] {
            let m = Metrics::new(size, 2, 3, 5);
            let stage = Size::new(
                size.width - 24.0,
                size.height - m.cards - size.height * 0.061 - 24.0,
            );
            let (font, height) = mixed_caption(question, stage, m.large);
            assert!(font >= m.large * 0.90);
            assert!(height <= stage.height * 0.42);
            assert!(height >= font * 1.35);
            let longer = question.repeat(7);
            let (smaller, wrapped_height) = mixed_caption(&longer, stage, m.large);
            assert!(smaller < font && wrapped_height <= stage.height * 0.42);
        }
    }

    #[test]
    fn reveal_heading_keeps_context_and_distinct_answer_label() {
        assert_eq!(stage_heading("Космос", 300, false), "Космос, 300");
        assert_eq!(
            stage_heading("Космос", 300, true),
            "Космос, 300 • Right answer"
        );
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
