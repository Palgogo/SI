//! Private moderator view for special-question preparation.
use super::{
    App, Message, host_button,
    hotkeys::{self, Hotkey},
};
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
    // Every control may carry a key; the label then shows it
    let control = |title: String, command| {
        button(text(title).size(18))
            .padding(10)
            .style(host_button(gray))
            .on_press(action(command))
    };
    let keyed = |title: String, key: Hotkey, command| {
        control(hotkeys::bind(title, key, action(command)), command)
    };
    let mut body = Column::new()
        .spacing(18)
        .push(text(session.title()).size(36))
        .push(text(session.setup_text(host.players())).size(24));
    if !session.eligible_recipients().is_empty() {
        for &player in session.eligible_recipients() {
            let title = format!("SELECT P{} • {}", player + 1, host.players()[player]);
            let title = match hotkeys::digit(player) {
                Some(key) => hotkeys::bind(title, key, action(Command::SpecialChoose(player))),
                None => title,
            };
            body = body.push(control(title, Command::SpecialChoose(player)));
        }
        body = body.push(text("Select an eligible recipient before NEXT.").size(18));
    } else if let Some(input) = session.stake_input() {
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
                    .push(keyed(
                        format!("-{}", if input.hidden { 100 } else { input.step }),
                        Hotkey::Char('-'),
                        Command::SpecialAdjust(if input.hidden { -100 } else { -input.step }),
                    ))
                    .push(keyed(
                        format!("+{}", if input.hidden { 100 } else { input.step }),
                        Hotkey::Char('+'),
                        Command::SpecialAdjust(if input.hidden { 100 } else { input.step }),
                    ))
                    .push(keyed("MIN".into(), Hotkey::Home, Command::SpecialMinimum))
                    .push(keyed("MAX".into(), Hotkey::End, Command::SpecialMaximum)),
            );
        if input.hidden {
            body = body.push(
                Row::new()
                    .spacing(8)
                    .push(keyed(
                        "-10".into(),
                        Hotkey::Char('['),
                        Command::SpecialAdjust(-10),
                    ))
                    .push(keyed(
                        "+10".into(),
                        Hotkey::Char(']'),
                        Command::SpecialAdjust(10),
                    ))
                    .push(keyed(
                        "-1".into(),
                        Hotkey::Char(','),
                        Command::SpecialAdjust(-1),
                    ))
                    .push(keyed(
                        "+1".into(),
                        Hotkey::Char('.'),
                        Command::SpecialAdjust(1),
                    )),
            );
        }
        let mut decisions = Row::new().spacing(8).push(keyed(
            "CONFIRM STAKE".into(),
            Hotkey::Enter,
            Command::SpecialConfirm,
        ));
        if input.can_pass {
            decisions = decisions.push(keyed(
                "PASS STAKE".into(),
                Hotkey::Char('x'),
                Command::SpecialPass,
            ));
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
