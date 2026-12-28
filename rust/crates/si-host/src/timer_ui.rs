//! Host-only clock controls. The player board receives only TimerSnapshot.
use crate::timers::{TimerCommand, countdown_label};
use crate::{
    App, Message, host_button, host_panel,
    hotkeys::{self, Hotkey},
};
use iced::widget::{button, column, container, row, text};
use iced::{Color, Element, Length};

pub fn controls(app: &App) -> Element<'_, Message> {
    let clocks = app.timers.snapshot();
    let action = |command| Message::TimerAction(app.revision, command);
    let gray = Color::from_rgb8(48, 48, 48);
    let label = |title: &str, remaining: Option<std::time::Duration>| {
        let color = if remaining.is_some_and(|duration: std::time::Duration| duration.is_zero()) {
            Color::from_rgb8(255, 181, 82)
        } else {
            Color::WHITE
        };
        container(
            text(format!("{title} {}", countdown_label(remaining)))
                .size(16)
                .color(color),
        )
        .width(143)
        .center_y(44)
        .style(host_panel(Color::from_rgb8(
            18,
            18,
            19 + (clocks.paint_epoch % 2) as u8,
        )))
    };
    let extension = |caption: &'static str, key: Hotkey, command, enabled: bool| {
        let caption = if enabled {
            hotkeys::bind(caption, key, action(command))
        } else {
            caption.to_owned()
        };
        button(container(text(caption).size(16)).center_x(Length::Fill))
            .width(92)
            .height(44)
            .style(host_button(if enabled {
                gray
            } else {
                Color::from_rgb8(27, 27, 27)
            }))
            .on_press_maybe(enabled.then(|| action(command)))
    };
    let pause = button(
        container(
            text({
                let caption = if clocks.paused {
                    "Resume clocks"
                } else {
                    "Pause clocks"
                };
                if clocks.round.is_some() || clocks.answer.is_some() || clocks.content.is_some() {
                    hotkeys::bind(
                        caption,
                        Hotkey::Char('c'),
                        action(TimerCommand::TogglePause),
                    )
                } else {
                    caption.to_owned()
                }
            })
            .size(14),
        )
        .center_x(Length::Fill),
    )
    .width(150)
    .height(44)
    .style(host_button(Color::from_rgb8(82, 71, 34)))
    .on_press_maybe(
        (clocks.round.is_some() || clocks.answer.is_some() || clocks.content.is_some())
            .then(|| action(TimerCommand::TogglePause)),
    );

    container(
        column![
            row![
                label("Round", clocks.round),
                extension(
                    "+60s",
                    Hotkey::Char('r'),
                    TimerCommand::AddRoundTime,
                    clocks.round.is_some()
                ),
                pause,
            ]
            .spacing(4)
            .align_y(iced::Alignment::Center),
            row![
                label("Answer", clocks.answer),
                extension(
                    "+10s",
                    Hotkey::Char('t'),
                    TimerCommand::AddAnswerTime,
                    clocks.answer.is_some()
                ),
                text(if clocks.paused { "PAUSED" } else { "" }).size(16),
            ]
            .spacing(4)
            .align_y(iced::Alignment::Center),
        ]
        .spacing(3),
    )
    .padding(3)
    .style(host_panel(Color::from_rgb8(18, 18, 19)))
    .into()
}
