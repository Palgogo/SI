//! Private moderator view for special-question preparation.
use super::{App, Message, host_button};
use iced::widget::{Column, Row, button, container, scrollable, text};
use iced::{Color, Element, Length};
use si_host::Command;

pub fn setup(app: &App) -> Element<'_, Message> {
    let host = &app.host;
    let session = host
        .special_session()
        .expect("special setup requires a session");
    let action = |command| Message::Action(app.revision, command);
    let gray = Color::from_rgb8(48, 48, 48);
    let control = |title: &'static str, command| {
        button(text(title).size(18))
            .padding(10)
            .style(host_button(gray))
            .on_press(action(command))
    };
    let mut body = Column::new()
        .spacing(18)
        .push(text(session.title()).size(36))
        .push(text(session.setup_text(host.players())).size(24));
    if let Some(input) = session.stake_input() {
        body = body
            .push(
                text(format!(
                    "{} • {} to {}",
                    host.players()[input.player],
                    input.minimum,
                    input.maximum
                ))
                .size(20),
            )
            .push(text(format!("Wager: {}", input.value)).size(28))
            .push(
                Row::new()
                    .spacing(8)
                    .push(control("-100", Command::SpecialAdjust(-100)))
                    .push(control("+100", Command::SpecialAdjust(100)))
                    .push(control("MIN", Command::SpecialMinimum))
                    .push(control("MAX", Command::SpecialMaximum)),
            );
        if input.hidden {
            body = body.push(
                Row::new()
                    .spacing(8)
                    .push(control("-10", Command::SpecialAdjust(-10)))
                    .push(control("+10", Command::SpecialAdjust(10)))
                    .push(control("-1", Command::SpecialAdjust(-1)))
                    .push(control("+1", Command::SpecialAdjust(1))),
            );
        }
        let mut decisions = Row::new()
            .spacing(8)
            .push(control("CONFIRM STAKE", Command::SpecialConfirm));
        if input.can_pass {
            decisions = decisions.push(control("PASS STAKE", Command::SpecialPass));
        }
        body = body
            .push(decisions)
            .push(text("Finish the stake decision before NEXT.").size(18));
    } else {
        if session.hidden_stakes() {
            for (i, name) in host.players().iter().enumerate() {
                if let Some(wager) = session.private_wager(i) {
                    body = body.push(text(format!("{name}: {wager} (private)")).size(18));
                }
            }
        }
        body = body.push(text("Press NEXT to show the question.").size(18));
    }
    container(scrollable(body))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}
