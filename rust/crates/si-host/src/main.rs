use iced::widget::{Column, Row, button, column, container, row, scrollable, text};
use iced::{Element, Font, Length, Subscription, Task, Theme, keyboard};
use si_engine::Verdict;
use si_host::{Command, Host, Screen};
use std::fs::File;

struct App {
    host: Host,
    error: Option<String>,
    revision: u64,
}

#[derive(Debug, Clone, Copy)]
enum Message {
    Action(u64, Command),
    KeyNext,
}

fn update(app: &mut App, message: Message) {
    let command = match message {
        Message::Action(revision, command) if revision == app.revision => command,
        Message::Action(..) => return,
        Message::KeyNext => Command::Next,
    };
    match app.host.apply(command) {
        Ok(()) => {
            app.revision = app.revision.wrapping_add(1);
            app.error = None;
        }
        Err(error) => app.error = Some(error),
    }
}

fn subscription(_: &App) -> Subscription<Message> {
    keyboard::on_key_release(|key, modifiers| {
        if key == keyboard::Key::Character("n".into()) && modifiers.is_empty() {
            Some(Message::KeyNext)
        } else {
            None
        }
    })
}

fn view(app: &App) -> Element<'_, Message> {
    let host = &app.host;
    let action = |command| Message::Action(app.revision, command);
    let status = match host.screen() {
        Screen::Table => "CHOOSE QUESTION",
        Screen::Question => "QUESTION",
        Screen::Reveal => "ANSWER REVEALED",
        Screen::Finished => "GAME FINISHED",
    };
    let scores = row![
        container(text(format!("Player 1: {}", host.score(0).unwrap_or_default())).size(26))
            .padding(12)
            .width(Length::Fill),
        container(text(format!("Player 2: {}", host.score(1).unwrap_or_default())).size(26))
            .padding(12)
            .width(Length::Fill),
    ]
    .spacing(12);
    let content: Element<'_, Message> = match host.screen() {
        Screen::Table => {
            let available = host.available();
            let mut rows = Column::new().spacing(12);
            for theme in &host.round().themes {
                let mut cells = Row::new()
                    .spacing(8)
                    .push(container(text(&theme.name).size(24)).width(170).padding(10));
                for cell in &theme.cells {
                    if available.contains(&cell.id) {
                        cells = cells.push(
                            button(text(cell.price.to_string()).size(24))
                                .width(105)
                                .padding(12)
                                .on_press(action(Command::Choose(cell.id))),
                        );
                    } else {
                        // A played cell is visually legible but is no longer a button.
                        cells = cells.push(
                            container(text("Played").size(24))
                                .width(105)
                                .padding(12)
                                .style(container::rounded_box),
                        );
                    }
                }
                rows = rows.push(
                    scrollable(cells).direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::default(),
                    )),
                );
            }
            column![
                text("Select a value or press NEXT for a random question.").size(18),
                rows
            ]
            .spacing(18)
            .into()
        }
        Screen::Question | Screen::Reveal => {
            let mut question = column![
                text(format!("Value: {}", host.price().unwrap_or_default())).size(20),
                text(host.prompt().unwrap_or_default()).size(36),
            ]
            .spacing(20);
            if let Some(answer) = host.answer() {
                question = question.push(
                    container(
                        column![text("Correct answer").size(20), text(answer).size(38)].spacing(8),
                    )
                    .padding(16)
                    .style(container::rounded_box),
                );
            } else {
                question = question.push(text("Judge a player or press NEXT to reveal.").size(18));
                for player in 0..2 {
                    question = question.push(
                        row![
                            button(text(format!("Correct P{}", player + 1)).size(20))
                                .padding(10)
                                .style(button::success)
                                .on_press(action(Command::Judge(player, Verdict::Correct))),
                            button(text(format!("Incorrect P{}", player + 1)).size(20))
                                .padding(10)
                                .style(button::danger)
                                .on_press(action(Command::Judge(player, Verdict::Incorrect))),
                        ]
                        .spacing(12),
                    );
                }
            }
            question.into()
        }
        Screen::Finished => column![
            text("All questions completed").size(36),
            text("Final scores above.").size(22)
        ]
        .spacing(16)
        .into(),
    };
    let mut controls = Row::new().spacing(12);
    if host.screen() == Screen::Reveal {
        controls = controls.push(
            button(text("TABLE").size(22))
                .padding(14)
                .style(button::secondary)
                .on_press(action(Command::Table)),
        );
    }
    if host.screen() != Screen::Finished {
        controls = controls.push(
            button(text("NEXT").size(26))
                .padding(14)
                .on_press(action(Command::Next)),
        );
    }
    let mut layout = column![
        text("SIGame / Native host").size(20),
        text(&host.name).size(28),
        scores,
        text(if host.screen() == Screen::Finished {
            ""
        } else {
            &host.round().name
        })
        .size(22),
        text(status).size(30),
        scrollable(container(content).padding(8))
            .width(Length::Fill)
            .height(Length::Fill),
        controls,
    ]
    .spacing(12)
    .padding(24);
    if let Some(error) = &app.error {
        layout = layout.push(text(error).size(16));
    }
    container(layout)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [path] = args.as_slice() else {
        return Err("Usage: si-host <text-only.siq>".into());
    };
    let file = File::open(path).map_err(|error| format!("open pack: {error}"))?;
    let host = Host::new(siq::load(file)?)?;
    iced::application("SIGame Native Host", update, view)
        .theme(|_| Theme::Dark)
        .default_font(Font::with_name("DejaVu Sans"))
        .window_size((1000.0, 720.0))
        .subscription(subscription)
        .run_with(move || {
            (
                App {
                    host,
                    error: None,
                    revision: 0,
                },
                Task::none(),
            )
        })
        .map_err(|error| error.to_string())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn stale_next_click_cannot_reveal_or_skip_the_freshly_opened_question() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(include_bytes!("../../../fixtures/host-text/content.xml"))
            .unwrap();
        let mut pack = zip.finish().unwrap();
        pack.set_position(0);
        let mut app = App {
            host: Host::new(siq::load(pack).unwrap()).unwrap(),
            error: None,
            revision: 0,
        };
        update(&mut app, Message::Action(0, Command::Next));
        let current = app.host.current_id();
        assert_eq!(app.host.screen(), Screen::Question);
        // An event queued by the previous table view is stale.
        update(&mut app, Message::Action(0, Command::Next));
        assert_eq!(app.host.screen(), Screen::Question);
        assert_eq!(app.host.current_id(), current);
        assert_eq!(app.host.answer(), None);
        let revision = app.revision;
        update(&mut app, Message::Action(revision, Command::Next));
        assert_eq!(app.host.screen(), Screen::Reveal);
    }
}
