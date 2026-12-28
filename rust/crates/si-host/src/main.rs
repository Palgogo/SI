mod board;
mod buzzer_ui;
mod host_table;
mod hotkeys;
mod media;
mod special_ui;
mod timer_ui;
mod timers;

use iced::widget::{
    Column, Row, button, column, container, horizontal_space, image, mouse_area, responsive, row,
    scrollable, text, text_input,
};
use iced::{
    Border, Color, Element, Event, Font, Length, Size, Subscription, Task, Theme, keyboard, window,
};
use media::{MediaCommand, MediaController};
use si_engine::Verdict;
use si_host::{
    Command, Host, OptionState, Screen, ScreenVisual,
    selection::{NextInput, SelectionClock},
};
use std::fs::File;
use std::time::{Duration, Instant};
use timers::{ContentTiming, GameTimers, TimerCommand, TimerContext};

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
    /// The player picked with a digit key for the next + / - verdict, valid for one game revision.
    armed_player: Option<(u64, usize)>,
}

#[derive(Debug, Clone)]
enum Message {
    Action(u64, Command),
    FinalWagerInput(u64, usize, String),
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
    Shortcut(window::Id, hotkeys::Hotkey),
    ArmPlayer(u64, usize),
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    let task = update_at(app, message, Instant::now());
    app.host.release_images();
    task
}

fn update_at(app: &mut App, message: Message, now: Instant) -> Task<Message> {
    let command = match message {
        Message::Action(revision, command) if revision == app.revision => command,
        Message::Action(..) => return Task::none(),
        Message::FinalWagerInput(revision, player, value) if revision == app.revision => {
            // Editing a private wager is not a game transition. Keeping this
            // revision stable allows multiple rapid keystrokes to be accepted;
            // the actual NEXT transition invalidates queued edits.
            let parsed = if value.is_empty() {
                Ok(0)
            } else {
                value.parse::<i64>()
            };
            app.error = parsed
                .map_err(|_| "Enter a whole-number final wager".to_owned())
                .and_then(|wager| app.host.apply(Command::FinalWager(player, wager)))
                .err();
            return Task::none();
        }
        Message::FinalWagerInput(..) => return Task::none(),
        Message::Shortcut(id, key)
            if id == app.host_window && app.host.screen() != Screen::FinalWagers =>
        {
            // The wagers screen types digits into its fields, so shortcuts stay off there
            return match hotkeys::message_for(key) {
                Some(message) => update_at(app, message, now),
                None => Task::none(),
            };
        }
        Message::Shortcut(..) => return Task::none(),
        Message::ArmPlayer(revision, player) if revision == app.revision => {
            app.armed_player = Some((revision, player));
            return Task::none();
        }
        Message::ArmPlayer(..) => return Task::none(),
        Message::KeyNextPressed(id)
            if id == app.host_window && app.host.screen() != Screen::FinalWagers =>
        {
            app.next_input.key_down(app.revision);
            return Task::none();
        }
        Message::KeyNext(id)
            if id == app.host_window
                && app.host.screen() != Screen::FinalWagers
                && app.next_input.key_up(app.revision) =>
        {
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
            if matches!(action, buzzer_ui::Action::Open(..)) && !app.host.question_uses_buzzer() {
                return Task::none();
            }
            if let Some(buttons) = &mut app.player_buttons {
                return buttons.action(
                    if app.host.question_uses_buzzer() {
                        app.host.screen()
                    } else {
                        Screen::Table
                    },
                    action,
                );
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
    let old_batch = app.host.batch_position();
    let old_media = app
        .host
        .media_ref()
        .map(|(kind, name)| (kind.to_owned(), name.to_owned()));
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
            let media_changed = old_id != app.host.current_id()
                || old_screen != app.host.screen()
                || old_batch != app.host.batch_position()
                || old_media
                    .as_ref()
                    .map(|(kind, name)| (kind.as_str(), name.as_str()))
                    != app.host.media_ref();
            if media_changed {
                app.media.sync(app.revision, app.host.media_ref());
            }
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
    let round = if screen == Screen::Finished || host.is_final_round() {
        None
    } else {
        host.current_id()
            .or_else(|| host.available().first().copied())
            .map(|id| id.round)
    };
    let answering = if host.answering() && !host.question_contains_html() {
        host.current_id()
    } else {
        None
    };
    let content = match (
        host.current_id(),
        host.batch_position(),
        host.authored_content_duration(),
    ) {
        (Some(question), Some((batch, _)), Some(duration)) => Some(ContentTiming {
            question,
            revealed: screen == Screen::Reveal,
            batch,
            duration,
        }),
        _ => None,
    };
    TimerContext {
        round,
        answering,
        answer_duration: host.authored_answer_duration(),
        content,
    }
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
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                hotkeys::Hotkey::from_event(&key, modifiers)
                    .map(|hotkey| Message::Shortcut(id, hotkey))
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

/// Independent moderator thumbnail group. It stays scrollable under the
/// pinned answer card but reserves a compact total height for audio controls.
fn host_image_group<'a>(
    host: &'a Host,
    items: Vec<ScreenVisual<'a>>,
    size: Size,
    audio: bool,
) -> Element<'a, Message> {
    let images = items
        .iter()
        .filter(|item| matches!(item, ScreenVisual::Image(_)))
        .count();
    let horizontal = images > 2 || size.width * 0.68 >= size.height * 0.45;
    // Count the actual visual rows, not just whether any pair was adjacent.
    // Text between pictures keeps its authored position.
    let mut rows = 0;
    let mut previous_image = false;
    for item in &items {
        match item {
            ScreenVisual::Image(_) if horizontal && previous_image => previous_image = false,
            ScreenVisual::Image(_) => {
                rows += 1;
                previous_image = true;
            }
            ScreenVisual::Text(_) => previous_image = false,
        }
    }
    let total_height = (size.height * if audio { 0.26 } else { 0.36 }).clamp(100.0, 360.0);
    let image_height = total_height / rows.max(1) as f32;
    let picture = |reference| {
        image(
            host.image_handle(reference)
                .expect("validated image")
                .clone(),
        )
        .width(Length::Fill)
        .height(image_height)
        .content_fit(iced::ContentFit::Contain)
    };
    let mut body = Column::new().width(Length::Fill).spacing(6);
    let mut items = items.into_iter().peekable();
    while let Some(item) = items.next() {
        match item {
            ScreenVisual::Text(value) => body = body.push(text(value).size(24)),
            ScreenVisual::Image(reference) => {
                if horizontal && let Some(ScreenVisual::Image(second)) = items.peek().copied() {
                    items.next();
                    body = body.push(row![picture(reference), picture(second)].spacing(8));
                } else {
                    body = body.push(picture(reference));
                }
            }
        }
    }
    body.into()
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
    hotkeys::begin_frame();
    let host = &app.host;
    let action = |command| Message::Action(app.revision, command);
    let status = match host.screen() {
        Screen::Table => "CHOOSE QUESTION",
        Screen::SpecialSetup => "SPECIAL QUESTION",
        Screen::FinalThemes => "FINAL THEME ELIMINATION",
        Screen::FinalWagers => "FINAL WAGERS",
        Screen::Question if host.is_final_round() => "FINAL QUESTION",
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
    if host.screen() == Screen::Table {
        scores = scores.push(text(format!("Chooser: {}", host.players()[host.chooser()])).size(16));
    }
    let armed = app
        .armed_player
        .filter(|(revision, _)| *revision == app.revision)
        .map(|(_, player)| player);
    for (index, name) in host.players().iter().enumerate() {
        let mut label = format!("{name}: {}", host.score(index).unwrap_or_default());
        // A digit picks the player, then + / - gives the verdict (any number of players, no clashes)
        let judgeable = (host.is_final_round()
            && host.answering()
            && !host.question_contains_html()
            && host.final_player(index).is_some())
            || host.can_judge(index);
        if judgeable {
            if let Some(key) = hotkeys::digit(index) {
                label = hotkeys::bind(label, key, Message::ArmPlayer(app.revision, index));
            }
            if armed == Some(index) {
                label = format!("▶ {label}");
            }
        }
        let verdict_key = |verdict: Verdict| {
            (armed == Some(index)).then_some(match verdict {
                Verdict::Correct => hotkeys::Hotkey::Char('+'),
                Verdict::Incorrect => hotkeys::Hotkey::Char('-'),
            })
        };
        let keyed = |label: String, verdict: Verdict, command: Command| match verdict_key(verdict) {
            Some(key) => hotkeys::bind(label, key, action(command)),
            None => label,
        };
        if let Some(wager) = host
            .special_session()
            .and_then(|session| session.private_wager(index))
        {
            label.push_str(&format!(" • Stake {wager}"));
        }
        if host.is_final_round() && host.answering() && !host.question_contains_html() {
            scores = scores.push(
                container(text(label).size(20))
                    .padding(6)
                    .width(Length::Fill)
                    .style(host_panel(gray)),
            );
            if let Some(player) = host.final_player(index) {
                scores = scores.push(text(format!("Wager: {}", player.wager)).size(16));
                for (verdict, caption, color) in [
                    (Verdict::Correct, "Correct", Color::from_rgb8(26, 104, 50)),
                    (
                        Verdict::Incorrect,
                        "Incorrect",
                        Color::from_rgb8(132, 29, 30),
                    ),
                ] {
                    let label = keyed(
                        format!(
                            "{} P{}{}",
                            caption,
                            index + 1,
                            if player.verdict == Some(verdict) {
                                " SET"
                            } else {
                                ""
                            }
                        ),
                        verdict,
                        Command::FinalJudge(index, verdict),
                    );
                    scores = scores.push(
                        button(text(label).size(16))
                            .padding(8)
                            .height(44)
                            .width(Length::Fill)
                            .style(host_button(color))
                            .on_press(action(Command::FinalJudge(index, verdict))),
                    );
                }
            } else {
                scores = scores.push(text("Not eligible").size(15));
            }
        } else if host.players().len() > 4 && host.can_judge(index) {
            scores = scores.push(
                row![
                    container(text(label).size(18))
                        .padding(6)
                        .width(Length::Fill)
                        .height(44)
                        .center_y(44)
                        .style(host_panel(gray)),
                    button(
                        container(
                            text(keyed(
                                "−".into(),
                                Verdict::Incorrect,
                                Command::Judge(index, Verdict::Incorrect)
                            ))
                            .size(23)
                        )
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                    )
                    .width(if armed == Some(index) { 74 } else { 44 })
                    .height(44)
                    .style(host_button(Color::from_rgb8(132, 29, 30)))
                    .on_press(action(Command::Judge(index, Verdict::Incorrect))),
                    button(
                        container(
                            text(keyed(
                                "+".into(),
                                Verdict::Correct,
                                Command::Judge(index, Verdict::Correct)
                            ))
                            .size(23)
                        )
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                    )
                    .width(if armed == Some(index) { 74 } else { 44 })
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
            if host.screen() == Screen::Table && host.chooser() != index {
                scores = scores.push(
                    button(
                        text(match hotkeys::digit(index) {
                            Some(key) => hotkeys::bind(
                                format!("Set P{}", index + 1),
                                key,
                                action(Command::SetChooser(index)),
                            ),
                            None => format!("Set P{}", index + 1),
                        })
                        .size(16),
                    )
                    .padding(6)
                    .style(host_button(gray))
                    .on_press(action(Command::SetChooser(index))),
                );
            }
            if host.can_judge(index) {
                scores = scores.push(
                    row![
                        button(
                            text(keyed(
                                format!("Correct P{}", index + 1),
                                Verdict::Correct,
                                Command::Judge(index, Verdict::Correct)
                            ))
                            .size(16)
                        )
                        .padding(8)
                        .height(44)
                        .style(host_button(Color::from_rgb8(26, 104, 50)))
                        .on_press(action(Command::Judge(index, Verdict::Correct))),
                        button(
                            text(keyed(
                                format!("Incorrect P{}", index + 1),
                                Verdict::Incorrect,
                                Command::Judge(index, Verdict::Incorrect)
                            ))
                            .size(16)
                        )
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
        Screen::Table => host_table::view(app, size.height),
        Screen::FinalThemes => {
            let remaining = host.available();
            let mut rows = Column::new().spacing(8);
            for (index, theme) in host.round().themes.iter().enumerate() {
                if theme.name.is_empty() || theme.cells.is_empty() {
                    continue;
                }
                let active = remaining.iter().any(|id| id.theme == index);
                let mut label = format!(
                    "{} {}",
                    if active { "REMOVE" } else { "REMOVED" },
                    theme.name
                );
                if let (true, Some(key)) = (active, hotkeys::digit(index)) {
                    label = hotkeys::bind(label, key, action(Command::DeleteFinalTheme(index)));
                }
                rows = rows.push(
                    button(text(label).size(22))
                        .width(Length::Fill)
                        .padding(12)
                        .style(host_button(gray))
                        .on_press_maybe(active.then(|| action(Command::DeleteFinalTheme(index)))),
                );
            }
            column![
                text("Remove a theme or press NEXT to remove one randomly.").size(18),
                scrollable(rows).height(Length::Fill)
            ]
            .spacing(12)
            .into()
        }
        Screen::FinalWagers => {
            let theme = &host.round().themes[host.current_id().expect("final selected").theme];
            let mut rows = Column::new().spacing(10);
            for (index, name) in host.players().iter().enumerate() {
                if let Some(player) = host.final_player(index) {
                    let value = player.wager.to_string();
                    rows = rows.push(text(format!("{name} (maximum {})", player.maximum)).size(20));
                    rows = rows.push(
                        row![
                            text_input("0", &value)
                                .on_input(move |value| Message::FinalWagerInput(
                                    app.revision,
                                    index,
                                    value
                                ))
                                .size(20)
                                .padding(8)
                                .width(Length::Fill),
                            button(text("ZERO"))
                                .on_press(action(Command::FinalWager(index, 0)))
                                .padding(8),
                            button(text(format!("ALL IN P{}", index + 1)))
                                .on_press(action(Command::FinalWager(index, player.maximum)))
                                .padding(8),
                        ]
                        .spacing(8),
                    );
                } else {
                    rows = rows.push(text(format!("{name}: not eligible")).size(18));
                }
            }
            column![
                text(&theme.name).size(32),
                text("Enter hidden wagers. NEXT locks them and opens the question.").size(18),
                scrollable(rows).height(Length::Fill)
            ]
            .spacing(12)
            .into()
        }
        Screen::SpecialSetup => special_ui::setup(app),
        Screen::Question | Screen::Reveal => {
            let value_label = if host.is_final_round() {
                "Final • individual wagers".to_owned()
            } else if host
                .special_session()
                .is_some_and(|session| session.hidden_stakes())
            {
                "Private individual stakes".to_owned()
            } else {
                format!("Value: {}", host.price().unwrap_or_default())
            };
            let mut question = column![text(value_label).size(20)].spacing(12);
            let sequence = host.batch_position().filter(|(_, total)| *total > 1);
            if let Some((number, total)) = sequence {
                question = question.push(text(format!("Content {number} of {total}")).size(18));
            }
            if let Some(remaining) = app.timers.snapshot().content {
                let label = if remaining.is_zero() {
                    "Authored hold completed • NEXT is available".to_owned()
                } else {
                    format!(
                        "Authored hold {} • NEXT can advance now",
                        timers::countdown_label(Some(remaining))
                    )
                };
                question = question.push(text(label).size(18));
            }
            let media_controls = |kind: &str, compact: bool| {
                let phase = if host.screen() == Screen::Reveal {
                    "answer"
                } else {
                    "question"
                };
                let media_action = |command| Message::MediaAction(app.revision, command);
                column![
                    text(format!("{kind} {phase}")).size(if compact { 24 } else { 32 }),
                    row![
                        button(text(hotkeys::bind(
                            "−10s",
                            hotkeys::Hotkey::Left,
                            media_action(MediaCommand::Back)
                        )))
                        .on_press(media_action(MediaCommand::Back)),
                        button(text(hotkeys::bind(
                            "Play",
                            hotkeys::Hotkey::Char('p'),
                            media_action(MediaCommand::Play)
                        )))
                        .on_press(media_action(MediaCommand::Play)),
                        button(text(hotkeys::bind(
                            "Pause",
                            hotkeys::Hotkey::Space,
                            media_action(MediaCommand::Pause)
                        )))
                        .on_press(media_action(MediaCommand::Pause)),
                        button(text(hotkeys::bind(
                            "Stop",
                            hotkeys::Hotkey::Char('s'),
                            media_action(MediaCommand::Stop)
                        )))
                        .on_press(media_action(MediaCommand::Stop)),
                        button(text(hotkeys::bind(
                            "+10s",
                            hotkeys::Hotkey::Right,
                            media_action(MediaCommand::Forward)
                        )))
                        .on_press(media_action(MediaCommand::Forward)),
                    ]
                    .spacing(6),
                    text(app.media.status()).size(16),
                ]
                .spacing(if compact { 4 } else { 12 })
            };
            if let Some(replic) = host.replic_text() {
                question = question.push(
                    container(text(format!("Showman • {replic}")).size(24))
                        .padding(10)
                        .width(Length::Fill)
                        .style(host_panel(Color::from_rgb8(56, 49, 28))),
                );
            }
            if host.current_html_placeholder() {
                question = question.push(
                    text("Embedded HTML is disabled in this native preview. NEXT skips this content.")
                        .size(24),
                );
            } else if host.replic_text().is_some() && host.replic_overlay().is_none() {
                // A standalone showman line has no other screen content.
            } else if let Some(group) = host.current_image_group() {
                let audio = host.media_ref().map(|(kind, _)| kind);
                question = question.push(host_image_group(host, group, size, audio.is_some()));
                if let Some(kind) = audio {
                    question = question.push(media_controls(kind, true));
                }
            } else {
                let caption = host.caption();
                if let Some((text_value, true)) = caption {
                    question = question.push(text(text_value).size(28));
                }
                if let Some(handle) = host
                    .moderator_point_target()
                    .or_else(|| host.current_image())
                {
                    // Reserve space for captions so the pinned grading card
                    // does not push the caption below ordinary host viewports.
                    let preview_fraction = match (caption.is_some(), sequence.is_some()) {
                        (true, true) => 0.26,
                        (true, false) => 0.30,
                        (false, true) => 0.34,
                        (false, false) => 0.38,
                    };
                    question = question.push(
                        image(handle.clone())
                            .width(Length::Fill)
                            .height((size.height * preview_fraction).clamp(120.0, 360.0))
                            .content_fit(iced::ContentFit::Contain),
                    );
                } else if let Some((kind, _)) = host.media_ref() {
                    question = question.push(media_controls(kind, false));
                } else if caption.is_none() {
                    question = question.push(text(host.prompt().unwrap_or_default()).size(36));
                }
                if let Some((text_value, false)) = caption {
                    question = question.push(text(text_value).size(28));
                }
            }
            if let Some(options) = host.answer_options() {
                let selectable = host.can_select_option();
                let mut grid = Column::new().spacing(6);
                for (row_index, pair) in options.chunks(2).enumerate() {
                    let mut line = Row::new().spacing(6);
                    for (column_index, option) in pair.iter().enumerate() {
                        let index = row_index * 2 + column_index;
                        let color = match option.state {
                            OptionState::Normal => gray,
                            OptionState::Active => Color::from_rgb8(135, 92, 0),
                            OptionState::Wrong => Color::from_rgb8(122, 34, 39),
                            OptionState::Correct => Color::from_rgb8(24, 107, 48),
                        };
                        let state = match option.state {
                            OptionState::Normal => "",
                            OptionState::Active => " • Selected",
                            OptionState::Wrong => " • Incorrect",
                            OptionState::Correct => " • Correct",
                        };
                        let label = format!("{}{}", option.label, state);
                        let card: Element<'_, Message> = match option.content {
                            ScreenVisual::Text(value) => {
                                text(format!("{label}. {value}")).size(20).into()
                            }
                            ScreenVisual::Image(reference) => column![
                                text(label).size(18),
                                image(
                                    host.image_handle(reference)
                                        .expect("validated option")
                                        .clone()
                                )
                                .width(Length::Fill)
                                .height(100)
                                .content_fit(iced::ContentFit::Contain),
                            ]
                            .into(),
                        };
                        line = line.push(
                            button(card)
                                .width(Length::FillPortion(1))
                                .padding(8)
                                .style(host_button(color))
                                .on_press_maybe(
                                    (selectable && option.state != OptionState::Wrong)
                                        .then(|| action(Command::SelectOption(index))),
                                ),
                        );
                    }
                    if pair.len() == 1 {
                        line = line.push(container(text("")).width(Length::FillPortion(1)));
                    }
                    grid = grid.push(line);
                }
                let caption = if selectable {
                    "Select the option named by the player, then judge manually."
                } else if host.screen() == Screen::Reveal {
                    "Correct answer option"
                } else {
                    "Collect the selected options privately; judge each player manually."
                };
                question = question.push(text(caption).size(18)).push(grid);
            }
            if host.answering() && host.is_point_question() {
                question = question.push(
                    text("Host-only target marker. Ask the player to indicate the location, then judge manually.")
                        .size(18),
                );
            }
            if host.answering() && host.question_contains_html() {
                question = question.push(
                    text("HTML question cannot be graded. NEXT skips without scoring.").size(18),
                );
            } else if host.answering() {
                question = question.push(text(if host.is_final_round() { "Collect final answers privately. Mark every eligible player's verdict, then NEXT reveals and settles scores." } else { "Judge a player or press NEXT to reveal." }).size(18));
            } else if host.screen() == Screen::Question || !host.can_return_to_table() {
                question = question.push(text("Press NEXT for the next content batch.").size(18));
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
            text(hotkeys::bind(
                if app.board_window.is_some() {
                    "CLOSE BOARD"
                } else {
                    "OPEN BOARD"
                },
                hotkeys::Hotkey::Char('b'),
                Message::ToggleBoard,
            ))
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
    if host.can_return_to_table() && !host.is_final_round() {
        controls = controls.push(button_color(
            hotkeys::bind("TABLE", hotkeys::Hotkey::Escape, action(Command::Table)),
            Command::Table,
        ));
    }
    if host.screen() != Screen::Finished {
        // NEXT is a deliberate press-down action, with no release callback.
        // A held pointer therefore cannot fire against the newly rendered
        // question on release, and duplicate presses are revision/time-gated.
        controls = controls.push({
            let allowed = host.screen() != Screen::Question
                || !host.is_final_round()
                || !host.answering()
                || host.question_contains_html()
                || host.final_ready();
            let next = button(container(text("NEXT [N]").size(26)).center_x(Length::Fill))
                .width((size.width * 0.38).clamp(245.0, 420.0))
                .padding(14)
                .style(host_button(if allowed { blue } else { gray }));
            let next: Element<'_, Message> = if allowed {
                mouse_area(next)
                    .interaction(iced::mouse::Interaction::Pointer)
                    .on_press(action(Command::Next))
                    .into()
            } else {
                Element::from(next)
            };
            next
        });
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
                    armed_player: None,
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
            armed_player: None,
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
    fn final_wager_text_accepts_rapid_edits_but_stale_edits_cannot_change_locked_wager() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(include_bytes!("../../../fixtures/final-round/content.xml"))
            .unwrap();
        let mut pack = zip.finish().unwrap();
        pack.set_position(0);
        let mut host = Host::new(siq::load(pack).unwrap()).unwrap();
        for question in 0..3 {
            host.apply(Command::Choose(si_engine::QuestionId {
                round: 0,
                theme: 0,
                question,
            }))
            .unwrap();
            host.apply(Command::Judge(0, Verdict::Correct)).unwrap();
            host.apply(Command::Table).unwrap();
        }
        host.apply(Command::DeleteFinalTheme(0)).unwrap();
        host.apply(Command::DeleteFinalTheme(1)).unwrap();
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
            revision: 50,
            host_window: window::Id::unique(),
            board_window: None,
            board_fullscreen: false,
            armed_player: None,
        };
        for value in ["1", "12", "125"] {
            let _ = update(&mut app, Message::FinalWagerInput(50, 0, value.into()));
        }
        assert_eq!(app.host.final_player(0).unwrap().wager, 125);
        assert_eq!(app.revision, 50);
        let _ = update(&mut app, Message::Action(50, Command::Next));
        assert_eq!(app.host.screen(), Screen::Question);
        assert_eq!(app.revision, 51);
        let _ = update(&mut app, Message::FinalWagerInput(50, 0, "600".into()));
        assert_eq!(app.host.final_player(0).unwrap().wager, 125);
        assert!(app.error.is_none());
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
            armed_player: None,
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
            armed_player: None,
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
