mod board;
mod buzzer_ui;
mod media;
mod timer_ui;
mod timers;

use iced::widget::{
    Column, Row, button, column, container, horizontal_space, image, mouse_area, responsive, row,
    scrollable, text,
};
use iced::{
    Border, Color, Element, Event, Font, Length, Size, Subscription, Task, Theme, keyboard, window,
};
use media::{MediaCommand, MediaController};
use si_engine::Verdict;
use si_host::{
    Command, Host, Screen,
    selection::{NextInput, SelectionClock},
};
use std::fs::File;
use std::time::{Duration, Instant};
use timers::{GameTimers, TimerCommand, TimerContext};

struct App {
    host: Host,
    timers: GameTimers,
    selection: SelectionClock,
    next_input: NextInput,
    host_ready: bool,
    media: MediaController,
    player_buttons: Option<buzzer_ui::PlayerButtons>,
    error: Option<String>,
    revision: u64,
    host_window: window::Id,
    board_window: Option<window::Id>,
    board_fullscreen: bool,
}

#[derive(Debug, Clone, Copy)]
enum Message {
    Action(u64, Command),
    KeyNextPressed(window::Id),
    KeyNext(window::Id),
    ClearNextKey(window::Id),
    TimerTick,
    TimerAction(u64, TimerCommand),
    MediaAction(u64, MediaCommand),
    BuzzerAction(u64, buzzer_ui::Action),
    ToggleBoard,
    Fullscreen(window::Id),
    CloseRequested(window::Id),
    Opened(window::Id),
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    update_at(app, message, Instant::now())
}

fn update_at(app: &mut App, message: Message, now: Instant) -> Task<Message> {
    let command = match message {
        Message::Action(revision, command) if revision == app.revision => command,
        Message::Action(..) => return Task::none(),
        Message::KeyNextPressed(id) if id == app.host_window => {
            app.next_input.key_down(app.revision);
            return Task::none();
        }
        Message::KeyNext(id) if id == app.host_window && app.next_input.key_up(app.revision) => {
            Command::Next
        }
        Message::ClearNextKey(id) if id == app.host_window => {
            app.next_input.clear_key();
            return Task::none();
        }
        Message::KeyNextPressed(_) | Message::KeyNext(_) | Message::ClearNextKey(_) => {
            return Task::none();
        }
        Message::TimerTick => {
            app.timers.tick(now);
            if let Some(buttons) = &mut app.player_buttons {
                buttons.poll();
            }
            if app.selection.tick(now) == Some(app.revision)
                && app.host_ready
                && app.host.accepts_random_question()
            {
                // Recheck the live ordinary-table generation before dispatching
                // the same immediate random selection used by the manual NEXT.
                Command::Next
            } else {
                return Task::none();
            }
        }
        Message::TimerAction(revision, command) if revision == app.revision => {
            app.timers.apply(command, now);
            sync_selection(app, now);
            return Task::none();
        }
        Message::TimerAction(..) => return Task::none(),
        Message::MediaAction(revision, command)
            if revision == app.revision && app.host.media_ref().is_some() =>
        {
            app.media.command(command);
            return Task::none();
        }
        Message::MediaAction(..) => return Task::none(),
        Message::BuzzerAction(revision, action) if revision == app.revision => {
            if let Some(buttons) = &mut app.player_buttons {
                return buttons.action(app.host.screen(), action);
            }
            return Task::none();
        }
        Message::BuzzerAction(..) => return Task::none(),
        Message::ToggleBoard => {
            if let Some(id) = app.board_window.take() {
                app.board_fullscreen = false;
                return window::close(id);
            }
            let (id, task) = window::open(window::Settings {
                size: Size::new(1280.0, 720.0),
                // On wide desktops start away from the host, without forcing a
                // physical second-monitor assignment (Wayland may ignore positioning).
                position: window::Position::SpecificWith(|size, monitor| {
                    iced::Point::new((monitor.width - size.width - 30.0).max(0.0), 30.0)
                }),
                min_size: Some(Size::new(480.0, 300.0)),
                exit_on_close_request: false,
                ..window::Settings::default()
            });
            app.board_window = Some(id);
            return task.map(Message::Opened);
        }
        Message::Fullscreen(id) if Some(id) == app.board_window => {
            app.board_fullscreen = !app.board_fullscreen;
            return window::change_mode(
                id,
                if app.board_fullscreen {
                    window::Mode::Fullscreen
                } else {
                    window::Mode::Windowed
                },
            );
        }
        Message::Fullscreen(_) => return Task::none(),
        Message::CloseRequested(id) if id == app.host_window => {
            drop(app.player_buttons.take());
            return iced::exit();
        }
        Message::CloseRequested(id) if Some(id) == app.board_window => {
            app.board_window = None;
            app.board_fullscreen = false;
            return window::close(id);
        }
        Message::CloseRequested(_) => return Task::none(),
        Message::Opened(id) => {
            if id == app.host_window && !app.host_ready {
                // Startup does not spend the host's three seconds before the
                // actual native window has been opened.
                app.host_ready = true;
                sync_selection(app, now);
            }
            return Task::none();
        }
    };
    if command == Command::Next && !app.next_input.allow(now) {
        return Task::none();
    }
    let old_screen = app.host.screen();
    let old_id = app.host.current_id();
    match app.host.apply(command) {
        Ok(()) => {
            if let Some(buttons) = &mut app.player_buttons {
                buttons.after_command(old_screen, old_id, &app.host, command);
            }
            if app.host.screen() == Screen::Finished {
                drop(app.player_buttons.take());
            }
            app.timers.sync(timer_context(&app.host), now);
            app.revision = app.revision.wrapping_add(1);
            app.next_input.transitioned(now);
            sync_selection(app, now);
            app.media.sync(app.revision, app.host.media_ref());
            app.error = None;
        }
        Err(error) => app.error = Some(error),
    }
    Task::none()
}

fn sync_selection(app: &mut App, now: Instant) {
    let turn = (app.host_ready && app.host.accepts_random_question()).then_some(app.revision);
    app.selection.sync(turn, app.timers.snapshot().paused, now);
}

/// Translate only an actual visible transition; answer/round timer actions
/// themselves never advance the game. Ordinary selection expiry is separate.
fn timer_context(host: &Host) -> TimerContext {
    let screen = host.screen();
    let round = if screen == Screen::Finished {
        None
    } else {
        host.current_id()
            .or_else(|| host.available().first().copied())
            .map(|id| id.round)
    };
    let answering = if screen == Screen::Question {
        host.current_id()
    } else {
        None
    };
    TimerContext { round, answering }
}

/// Bound the message queue and release the worker when the subscription drops.
/// Sleeping never occupies Iced's event-loop or executor thread.
fn timer_stream() -> impl iced::futures::Stream<Item = Message> {
    let (mut sender, receiver) = iced::futures::channel::mpsc::channel(1);
    let _ = std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(250));
            if let Err(error) = sender.try_send(Message::TimerTick)
                && error.is_disconnected()
            {
                break;
            }
            // A full queue is harmless: the next delivered tick uses Instant::now.
        }
    });
    receiver
}

fn subscription(app: &App) -> Subscription<Message> {
    let ticker = if app.selection.is_ticking()
        || app.timers.is_ticking()
        || app.media.active()
        || app
            .player_buttons
            .as_ref()
            .is_some_and(buzzer_ui::PlayerButtons::active)
    {
        Subscription::run(timer_stream)
    } else {
        Subscription::none()
    };
    Subscription::batch([
        ticker,
        window::close_requests().map(Message::CloseRequested),
        iced::event::listen_with(|event, _, id| match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if modifiers.is_empty() && key == keyboard::Key::Character("n".into()) =>
            {
                Some(Message::KeyNextPressed(id))
            }
            Event::Keyboard(keyboard::Event::KeyReleased { key, modifiers, .. }) => {
                if key == keyboard::Key::Character("n".into())
                    || key == keyboard::Key::Character("N".into())
                {
                    Some(if modifiers.is_empty() {
                        Message::KeyNext(id)
                    } else {
                        Message::ClearNextKey(id)
                    })
                } else if modifiers.is_empty()
                    && key == keyboard::Key::Named(keyboard::key::Named::F11)
                {
                    Some(Message::Fullscreen(id))
                } else {
                    None
                }
            }
            Event::Window(window::Event::Unfocused) => Some(Message::ClearNextKey(id)),
            _ => None,
        }),
    ])
}

fn title(app: &App, id: window::Id) -> String {
    if Some(id) == app.board_window {
        "SIGame Player Board".into()
    } else {
        "SIGame Native Host".into()
    }
}

fn view(app: &App, id: window::Id) -> Element<'_, Message> {
    if Some(id) == app.board_window {
        responsive(move |size| board::view(&app.host, size, app.revision, app.timers.snapshot()))
            .into()
    } else {
        responsive(move |size| view_host(app, size)).into()
    }
}

fn host_panel(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(color.into()),
        text_color: Some(Color::WHITE),
        ..container::Style::default()
    }
}

fn host_button(color: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: Some(
            if status == button::Status::Pressed {
                Color::from_rgb(color.r * 0.8, color.g * 0.8, color.b * 0.8)
            } else if status == button::Status::Hovered {
                Color::from_rgb(
                    (color.r + 0.12).min(1.0),
                    (color.g + 0.12).min(1.0),
                    (color.b + 0.12).min(1.0),
                )
            } else {
                color
            }
            .into(),
        ),
        text_color: Color::WHITE,
        border: Border {
            radius: 3.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

fn view_host(app: &App, size: Size) -> Element<'_, Message> {
    let host = &app.host;
    let action = |command| Message::Action(app.revision, command);
    let status = match host.screen() {
        Screen::Table => "CHOOSE QUESTION",
        Screen::Question => "QUESTION",
        Screen::Reveal => "ANSWER REVEALED",
        Screen::Finished => "GAME FINISHED",
    };
    let gray = Color::from_rgb8(48, 48, 48);
    let blue = Color::from_rgb8(0, 121, 205);
    let button_color = |label, command| {
        button(text(label).size(20))
            .padding(12)
            .style(host_button(gray))
            .on_press(action(command))
    };
    let mut scores = Column::new().spacing(6);
    if let Some(buttons) = &app.player_buttons {
        scores = scores.push(buttons.controls(app));
    }
    scores = scores.push(text("Players").size(20));
    for (index, name) in host.players().iter().enumerate() {
        let label = format!("{name}: {}", host.score(index).unwrap_or_default());
        if host.players().len() > 4 && host.screen() == Screen::Question {
            scores = scores.push(
                row![
                    container(text(label).size(18))
                        .padding(6)
                        .width(Length::Fill)
                        .height(44)
                        .center_y(44)
                        .style(host_panel(gray)),
                    button(
                        container(text("−").size(23))
                            .center_x(Length::Fill)
                            .center_y(Length::Fill)
                    )
                    .width(44)
                    .height(44)
                    .style(host_button(Color::from_rgb8(132, 29, 30)))
                    .on_press(action(Command::Judge(index, Verdict::Incorrect))),
                    button(
                        container(text("+").size(23))
                            .center_x(Length::Fill)
                            .center_y(Length::Fill)
                    )
                    .width(44)
                    .height(44)
                    .style(host_button(Color::from_rgb8(26, 104, 50)))
                    .on_press(action(Command::Judge(index, Verdict::Correct))),
                ]
                .spacing(5)
                .align_y(iced::Alignment::Center),
            );
        } else {
            scores = scores.push(
                container(text(label).size(20))
                    .padding(6)
                    .width(Length::Fill)
                    .style(host_panel(gray)),
            );
            if host.screen() == Screen::Question {
                scores = scores.push(
                    row![
                        button(text(format!("Correct P{}", index + 1)).size(16))
                            .padding(8)
                            .height(44)
                            .style(host_button(Color::from_rgb8(26, 104, 50)))
                            .on_press(action(Command::Judge(index, Verdict::Correct))),
                        button(text(format!("Incorrect P{}", index + 1)).size(16))
                            .padding(8)
                            .height(44)
                            .style(host_button(Color::from_rgb8(132, 29, 30)))
                            .on_press(action(Command::Judge(index, Verdict::Incorrect))),
                    ]
                    .spacing(6),
                );
            }
        }
    }

    let content: Element<'_, Message> = match host.screen() {
        Screen::Table => {
            let available = host.available();
            let columns = host
                .round()
                .themes
                .iter()
                .map(|t| t.cells.len())
                .max()
                .unwrap_or(1)
                .max(1);
            let height = ((size.height - 330.0) / host.round().themes.len().max(1) as f32)
                .clamp(48.0, 132.0);
            let mut rows = Column::new().spacing(4);
            for theme in &host.round().themes {
                let mut cells = Row::new().spacing(4).height(height).push(
                    container(text(&theme.name).size(20))
                        .center_x(Length::FillPortion(
                            (3 * columns).min(u16::MAX as usize) as u16
                        ))
                        .center_y(Length::Fill),
                );
                for index in 0..columns {
                    if let Some(cell) = theme.cells.get(index) {
                        if available.contains(&cell.id) {
                            cells = cells.push(
                                button(
                                    container(text(cell.price.to_string()).size(24))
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
            column![
                text(instructions).size(18),
                scrollable(rows).height(Length::Fill)
            ]
            .spacing(12)
            .into()
        }
        Screen::Question | Screen::Reveal => {
            let mut question =
                column![text(format!("Value: {}", host.price().unwrap_or_default())).size(20)]
                    .spacing(12);
            let caption = host.caption();
            if let Some((text_value, true)) = caption {
                question = question.push(text(text_value).size(28));
            }
            if let Some(handle) = host.current_image() {
                // Keep the preview in its own scrollable content area.
                // Reserve additional space for either order of the caption,
                // so the pinned grading card does not push the caption below
                // the ordinary host viewport.
                let preview_fraction = if caption.is_some() { 0.30 } else { 0.38 };
                question = question.push(
                    image(handle.clone())
                        .width(Length::Fill)
                        .height((size.height * preview_fraction).clamp(120.0, 360.0))
                        .content_fit(iced::ContentFit::Contain),
                );
            } else if let Some((kind, _)) = host.media_ref() {
                let phase = if host.screen() == Screen::Reveal {
                    "answer"
                } else {
                    "question"
                };
                question = question.push(text(format!("{kind} {phase}")).size(32));
                {
                    let media_action = |command| Message::MediaAction(app.revision, command);
                    question = question.push(
                        row![
                            button(text("−10s")).on_press(media_action(MediaCommand::Back)),
                            button(text("Play")).on_press(media_action(MediaCommand::Play)),
                            button(text("Pause")).on_press(media_action(MediaCommand::Pause)),
                            button(text("Stop")).on_press(media_action(MediaCommand::Stop)),
                            button(text("+10s")).on_press(media_action(MediaCommand::Forward)),
                        ]
                        .spacing(6),
                    );
                    question = question.push(text(app.media.status()).size(16));
                }
            } else if caption.is_none() {
                question = question.push(text(host.prompt().unwrap_or_default()).size(36));
            }
            if let Some((text_value, false)) = caption {
                question = question.push(text(text_value).size(28));
            }
            if host.screen() == Screen::Question {
                question = question.push(text("Judge a player or press NEXT to reveal.").size(18));
            }
            scrollable(question).height(Length::Fill).into()
        }
        Screen::Finished => column![
            text("All questions completed").size(34),
            text("Final scores above.").size(22)
        ]
        .spacing(16)
        .into(),
    };
    let top = row![
        button(
            text(if app.board_window.is_some() {
                "CLOSE BOARD"
            } else {
                "OPEN BOARD"
            })
            .size(18)
        )
        .padding(10)
        .style(host_button(gray))
        .on_press(Message::ToggleBoard),
        text("SIGame / Native host").size(20),
        horizontal_space(),
        text(if size.width < 1000.0 && host.name.chars().count() > 22 {
            host.name
                .chars()
                .take(21)
                .chain(std::iter::once('…'))
                .collect::<String>()
        } else {
            host.name.clone()
        })
        .size(20),
        button(text("EXIT").size(18))
            .padding(10)
            .style(host_button(Color::from_rgb8(132, 29, 30)))
            .on_press(Message::CloseRequested(app.host_window)),
    ]
    .spacing(12)
    .align_y(iced::Alignment::Center);
    let mut center = column![
        text(if host.screen() == Screen::Finished {
            ""
        } else {
            &host.round().name
        })
        .size(20),
        text(status).size(28),
    ]
    .spacing(12);
    if let Some(buttons) = &app.player_buttons {
        center = center.push(text(buttons.label()).size(20));
    }
    // A pinned host-only answer card stays above the independently scrollable
    // question preview, so even a full-height image or long prompt cannot hide
    // the grading answer. Only this native host view uses expected_answer().
    if let Some(answer) = host.expected_answer() {
        let label = if host.screen() == Screen::Question {
            "Expected answer (host only)"
        } else {
            "Correct answer"
        };
        center = center.push(
            container(
                column![
                    text(label).size(18),
                    scrollable(text(answer).size(28).width(Length::Fill)).height(Length::Shrink),
                ]
                .spacing(4),
            )
            .width(Length::Fill)
            .max_height(136)
            .padding([8, 12])
            .style(host_panel(Color::from_rgb8(24, 49, 42))),
        );
    }
    let center = center
        .push(container(content).width(Length::Fill).height(Length::Fill))
        .width(Length::FillPortion(7))
        .height(Length::Fill);
    let main = row![
        center,
        scrollable(scores)
            .width(Length::FillPortion(3))
            .height(Length::Fill),
    ]
    .spacing(12)
    .height(Length::Fill);
    let mut controls = Row::new().spacing(10).align_y(iced::Alignment::Center);
    if host.screen() != Screen::Finished {
        controls = controls.push(timer_ui::controls(app));
    }
    controls = controls.push(horizontal_space());
    if host.screen() == Screen::Reveal {
        controls = controls.push(button_color("TABLE", Command::Table));
    }
    if host.screen() != Screen::Finished {
        // NEXT is a deliberate press-down action, with no release callback.
        // A held pointer therefore cannot fire against the newly rendered
        // question on release, and duplicate presses are revision/time-gated.
        controls = controls.push(
            mouse_area(
                button(container(text("NEXT").size(26)).center_x(Length::Fill))
                    .width((size.width * 0.38).clamp(245.0, 420.0))
                    .padding(14)
                    .style(host_button(blue)),
            )
            .interaction(iced::mouse::Interaction::Pointer)
            .on_press(action(Command::Next)),
        );
    }
    let mut layout = column![top, main, controls].spacing(12).padding(12);
    if let Some(error) = &app.error {
        layout = layout.push(text(error).size(16));
    }
    container(layout)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(host_panel(Color::from_rgb8(0, 0, (app.revision % 2) as u8)))
        .into()
}

fn run() -> Result<(), String> {
    let (buzzer_address, path, players, selection_seconds) =
        buzzer_ui::parse_args(std::env::args_os().skip(1))?;
    let mut file = File::open(&path).map_err(|error| format!("open pack: {error}"))?;
    let package = siq::load(&mut file)?;
    let assets = siq::read_image_assets(file, &package)?;
    let players = if players.is_empty() {
        vec!["Player 1".into(), "Player 2".into()]
    } else {
        players
    };
    let host = Host::with_image_assets(package, players, assets)?;
    let player_buttons = buzzer_address
        .map(|addr| buzzer_ui::PlayerButtons::start(&host, addr))
        .transpose()?;
    iced::daemon(title, update, view)
        .theme(|_, _| Theme::Dark)
        .default_font(Font::with_name("DejaVu Sans"))
        .font(
            include_bytes!("../../../../src/SImulator/SImulator/webtable/e30b805477ba6904b1b0.ttf")
                .as_slice(),
        )
        .subscription(subscription)
        .run_with(move || {
            let now = Instant::now();
            let timers = GameTimers::new(timer_context(&host), now);
            let selection = SelectionClock::new(Duration::from_secs(selection_seconds), now);
            let media = MediaController::new(path, std::env::var_os("SI_MEDIA_PLAYER"));
            let host_size = Size::new(1000.0, 720.0);
            let (host_window, task) = window::open(window::Settings {
                size: host_size,
                min_size: Some(Size::new(780.0, 580.0)),
                exit_on_close_request: false,
                ..window::Settings::default()
            });
            (
                App {
                    host,
                    timers,
                    selection,
                    next_input: NextInput::default(),
                    host_ready: false,
                    media,
                    player_buttons,
                    error: None,
                    revision: 0,
                    host_window,
                    board_window: None,
                    board_fullscreen: false,
                },
                task.map(Message::Opened),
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

    fn timer_app(start: Instant, seconds: u64) -> App {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(include_bytes!("../../../fixtures/host-text/content.xml"))
            .unwrap();
        let host = Host::new(siq::load(zip.finish().unwrap()).unwrap()).unwrap();
        let timers = GameTimers::new(timer_context(&host), start);
        App {
            host,
            timers,
            selection: SelectionClock::new(Duration::from_secs(seconds), start),
            next_input: NextInput::default(),
            host_ready: false,
            media: MediaController::default(),
            player_buttons: None,
            error: None,
            revision: 0,
            host_window: window::Id::unique(),
            board_window: Some(window::Id::unique()),
            board_fullscreen: false,
        }
    }

    #[test]
    fn native_update_starts_countdown_only_on_host_open_and_consumes_it_once() {
        let start = Instant::now();
        let mut app = timer_app(start, 3);
        let board = app.board_window.unwrap();
        let host = app.host_window;
        let _ = update_at(
            &mut app,
            Message::Opened(board),
            start + Duration::from_secs(10),
        );
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_secs(30),
        );
        assert_eq!(app.host.screen(), Screen::Table);
        assert_eq!(app.selection.remaining(), None);
        let available = app.host.available();
        let _ = update_at(
            &mut app,
            Message::Opened(host),
            start + Duration::from_secs(30),
        );
        assert_eq!(app.selection.remaining(), Some(Duration::from_secs(3)));
        let _ = update_at(
            &mut app,
            Message::KeyNextPressed(host),
            start + Duration::from_secs(31),
        );
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_millis(32_999),
        );
        assert_eq!(app.host.screen(), Screen::Table);
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_secs(33),
        );
        let id = app.host.current_id().unwrap();
        assert!(available.contains(&id));
        assert_eq!(app.host.screen(), Screen::Question);
        assert_eq!(app.revision, 1);
        assert_eq!(app.selection.remaining(), None);
        // Both stale generation and a fresh redraw of rapid NEXT cannot reveal.
        let _ = update_at(
            &mut app,
            Message::Action(0, Command::Next),
            start + Duration::from_millis(33_060),
        );
        let _ = update_at(
            &mut app,
            Message::Action(1, Command::Next),
            start + Duration::from_millis(33_100),
        );
        let _ = update_at(
            &mut app,
            Message::KeyNext(host),
            start + Duration::from_secs(34),
        );
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_secs(120),
        );
        assert_eq!(app.host.current_id(), Some(id));
        assert_eq!(app.host.screen(), Screen::Question);
        assert_eq!(app.host.answer(), None);
        // A later deliberate keyboard press works on the current revision.
        let _ = update_at(
            &mut app,
            Message::KeyNextPressed(host),
            start + Duration::from_secs(121),
        );
        let _ = update_at(
            &mut app,
            Message::KeyNext(host),
            start + Duration::from_millis(121_100),
        );
        assert_eq!(app.host.screen(), Screen::Reveal);
        assert_eq!(app.selection.remaining(), None);
        let revision = app.revision;
        let _ = update_at(
            &mut app,
            Message::Action(revision, Command::Next),
            start + Duration::from_secs(122),
        );
        assert_eq!(app.host.screen(), Screen::Question);
        assert_ne!(app.host.current_id(), Some(id));
    }

    #[test]
    fn native_pause_resume_and_manual_choose_cancel_the_current_countdown() {
        let start = Instant::now();
        let mut app = timer_app(start, 3);
        let window = app.host_window;
        let _ = update_at(&mut app, Message::Opened(window), start);
        let _ = update_at(
            &mut app,
            Message::TimerAction(0, TimerCommand::TogglePause),
            start + Duration::from_secs(1),
        );
        assert_eq!(app.selection.remaining(), Some(Duration::from_secs(2)));
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_secs(60),
        );
        assert_eq!(app.host.screen(), Screen::Table);
        assert_eq!(app.selection.remaining(), Some(Duration::from_secs(2)));
        let _ = update_at(
            &mut app,
            Message::TimerAction(0, TimerCommand::TogglePause),
            start + Duration::from_secs(60),
        );
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_millis(61_999),
        );
        assert_eq!(app.host.screen(), Screen::Table);
        let choice = app.host.available()[1];
        let _ = update_at(
            &mut app,
            Message::Action(0, Command::Choose(choice)),
            start + Duration::from_millis(61_999),
        );
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_secs(62),
        );
        assert_eq!(app.host.current_id(), Some(choice));
        assert_eq!(app.host.screen(), Screen::Question);
        // Reveal and return to the table: a new 3-second turn starts now.
        let _ = update_at(
            &mut app,
            Message::Action(1, Command::Next),
            start + Duration::from_secs(63),
        );
        let _ = update_at(
            &mut app,
            Message::Action(2, Command::Table),
            start + Duration::from_secs(64),
        );
        assert_eq!(app.selection.remaining(), Some(Duration::from_secs(3)));
        assert!(!app.host.available().contains(&choice));
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_millis(66_999),
        );
        assert_eq!(app.host.screen(), Screen::Table);
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_secs(67),
        );
        assert_eq!(app.host.screen(), Screen::Question);
        assert_ne!(app.host.current_id(), Some(choice));
    }

    #[test]
    fn zero_seconds_and_pause_do_not_delay_the_explicit_next() {
        let start = Instant::now();
        let mut app = timer_app(start, 0);
        let host = app.host_window;
        let _ = update_at(&mut app, Message::Opened(host), start);
        let _ = update_at(
            &mut app,
            Message::TimerTick,
            start + Duration::from_secs(999),
        );
        assert_eq!(app.host.screen(), Screen::Table);
        assert_eq!(app.selection.remaining(), None);
        let _ = update_at(
            &mut app,
            Message::TimerAction(0, TimerCommand::TogglePause),
            start + Duration::from_secs(999),
        );
        let _ = update_at(
            &mut app,
            Message::Action(0, Command::Next),
            start + Duration::from_secs(999),
        );
        assert_eq!(app.host.screen(), Screen::Question);
        assert!(app.timers.snapshot().paused);
    }

    #[test]
    fn stale_next_click_cannot_reveal_or_skip_the_freshly_opened_question() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(include_bytes!("../../../fixtures/host-text/content.xml"))
            .unwrap();
        let mut pack = zip.finish().unwrap();
        pack.set_position(0);
        let host = Host::new(siq::load(pack).unwrap()).unwrap();
        let timers = GameTimers::new(timer_context(&host), Instant::now());
        let (buttons, token) = buzzer_ui::PlayerButtons::fixture();
        let mut app = App {
            host,
            timers,
            selection: SelectionClock::new(Duration::ZERO, Instant::now()),
            next_input: NextInput::default(),
            host_ready: true,
            media: MediaController::default(),
            player_buttons: Some(buttons),
            error: None,
            revision: 0,
            host_window: window::Id::unique(),
            board_window: Some(window::Id::unique()),
            board_fullscreen: false,
        };
        // A table-screen open is ignored; the source fixture never opens a socket.
        let _ = update(
            &mut app,
            Message::BuzzerAction(0, buzzer_ui::Action::Open(0)),
        );
        assert!(!app.player_buttons.as_ref().unwrap().snapshot().armed);
        let _ = update(&mut app, Message::Action(0, Command::Next));
        let current = app.host.current_id();
        assert_eq!(app.host.screen(), Screen::Question);
        // An event queued by the previous table view is stale.
        let _ = update(&mut app, Message::Action(0, Command::Next));
        assert_eq!(app.host.screen(), Screen::Question);
        assert_eq!(app.host.current_id(), current);
        assert_eq!(app.host.answer(), None);
        let revision = app.revision;
        let epoch = app.player_buttons.as_ref().unwrap().snapshot().epoch;
        let _ = update(
            &mut app,
            Message::BuzzerAction(revision, buzzer_ui::Action::Open(epoch)),
        );
        let opened = app.player_buttons.as_ref().unwrap().snapshot().epoch;
        assert!(app.player_buttons.as_ref().unwrap().snapshot().armed);
        assert_eq!(
            app.player_buttons.as_ref().unwrap().press(&token, opened),
            si_host::buzzer::Press::Accepted
        );
        // A delayed duplicate opening action cannot reopen the won epoch.
        let _ = update(
            &mut app,
            Message::BuzzerAction(revision, buzzer_ui::Action::Open(epoch)),
        );
        let _ = update(&mut app, Message::TimerTick);
        assert_eq!(
            app.player_buttons
                .as_ref()
                .unwrap()
                .snapshot()
                .winner
                .unwrap()
                .slot,
            0
        );
        assert_eq!(app.host.current_id(), current);
        assert_eq!(app.host.screen(), Screen::Question);
        // Add/pause controls and even an elapsed answer timer never apply engine commands.
        let revision = app.revision;
        let _ = update(
            &mut app,
            Message::TimerAction(revision, TimerCommand::TogglePause),
        );
        assert!(app.timers.snapshot().paused);
        let _ = update(
            &mut app,
            Message::TimerAction(revision, TimerCommand::AddAnswerTime),
        );
        assert_eq!(app.host.current_id(), current);
        assert_eq!(app.host.screen(), Screen::Question);
        let _ = update(
            &mut app,
            Message::TimerAction(revision, TimerCommand::TogglePause),
        );
        app.timers.tick(Instant::now() + Duration::from_secs(60));
        assert_eq!(app.timers.snapshot().answer, Some(Duration::ZERO));
        assert_eq!(app.host.screen(), Screen::Question);
        let board_id = app.board_window.unwrap();
        let _ = update(&mut app, Message::KeyNext(board_id));
        assert_eq!(app.host.screen(), Screen::Question);
        let _ = update(&mut app, Message::CloseRequested(board_id));
        assert_eq!(app.host.screen(), Screen::Question);
        assert!(app.board_window.is_none());
        let revision = app.revision;
        let _ = update_at(
            &mut app,
            Message::Action(revision, Command::Next),
            Instant::now() + Duration::from_secs(1),
        );
        assert_eq!(app.host.screen(), Screen::Reveal);
        let state = app.player_buttons.as_ref().unwrap().snapshot();
        assert!(!state.armed);
        assert_eq!(state.winner.unwrap().slot, 0);
        let revision = app.revision;
        let _ = update(
            &mut app,
            Message::BuzzerAction(revision, buzzer_ui::Action::Open(state.epoch)),
        );
        assert!(!app.player_buttons.as_ref().unwrap().snapshot().armed);
    }

    #[test]
    fn native_update_starts_answer_clip_only_on_reveal_and_clears_on_exit() {
        let xml = include_str!("../../../fixtures/minimal-text/content.xml")
            .replace("</params>", r#"<param name="answer" type="content"><item waitForFinish="false">Answer caption</item><item type="video" isRef="true">answer.mp4</item></param></params>"#);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
        zip.start_file("Video/answer.mp4", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"reference-only fixture; helper test uses real video")
            .unwrap();
        let mut file = zip.finish().unwrap();
        file.set_position(0);
        let host = Host::new(siq::load(file).unwrap()).unwrap();
        let timers = GameTimers::new(timer_context(&host), Instant::now());
        let mut app = App {
            host,
            timers,
            selection: SelectionClock::new(Duration::ZERO, Instant::now()),
            next_input: NextInput::default(),
            host_ready: true,
            media: MediaController::default(),
            player_buttons: None,
            error: None,
            revision: 0,
            host_window: window::Id::unique(),
            board_window: None,
            board_fullscreen: false,
        };
        let _ = update(&mut app, Message::Action(0, Command::Next));
        assert_eq!(app.host.screen(), Screen::Question);
        assert!(!app.media.active());
        let _ = update(&mut app, Message::Action(0, Command::Next));
        assert_eq!(app.host.screen(), Screen::Question);
        assert!(!app.media.active());
        let revision = app.revision;
        let _ = update_at(
            &mut app,
            Message::Action(revision, Command::Next),
            Instant::now() + Duration::from_secs(1),
        );
        assert_eq!(app.host.screen(), Screen::Reveal);
        assert!(app.media.active());
        assert_eq!(app.host.media_ref(), Some(("video", "answer.mp4")));
        assert_eq!(app.host.caption(), Some(("Answer caption", true)));
        // Stale double click cannot skip the answer playback or change phase.
        let _ = update(&mut app, Message::Action(revision, Command::Next));
        assert!(app.media.active());
        assert_eq!(app.host.screen(), Screen::Reveal);
        let revision = app.revision;
        let _ = update_at(
            &mut app,
            Message::Action(revision, Command::Next),
            Instant::now() + Duration::from_secs(2),
        );
        assert_eq!(app.host.screen(), Screen::Finished);
        assert!(!app.media.active());
    }
}
