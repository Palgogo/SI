//! Host-only integration: no score or engine commands originate here.
use super::{App, Message, host_button, host_panel};
use iced::widget::{Column, button, column, container, text};
use iced::{Color, Element, Length, Task};
use si_engine::QuestionId;
use si_host::buzzer::{Buzzer, BuzzerServer, Snapshot};
use si_host::{
    Command, Host, Screen,
    selection::{DEFAULT_SELECTION_SECONDS, MAX_SELECTION_SECONDS},
};
use std::net::SocketAddr;

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Open(u64),
    Close(u64),
    ToggleInvites,
    Select(usize),
    Copy(usize),
}

pub struct PlayerButtons {
    buttons: Buzzer,
    // Optional only for a server-free source test fixture.
    server: Option<BuzzerServer>,
    invites: Vec<(String, String)>,
    visible: Snapshot,
    invites_open: bool,
    selected: Option<usize>,
}

impl PlayerButtons {
    pub fn start(host: &Host, address: SocketAddr) -> Result<Self, String> {
        let buttons = Buzzer::default();
        let mut slots = Vec::new();
        for (index, name) in host.players().iter().enumerate() {
            let token = buttons
                .register(index as u8, name)
                .map_err(|e| format!("Could not register player: {e:?}"))?;
            slots.push((name.clone(), token));
        }
        let server = BuzzerServer::start(buttons.clone(), address)
            .map_err(|e| format!("Could not open player buttons: {e}"))?;
        let invites = slots
            .into_iter()
            .map(|(name, token)| (name, server.player_url(&token)))
            .collect();
        let visible = buttons.snapshot();
        Ok(Self {
            buttons,
            server: Some(server),
            invites,
            visible,
            invites_open: false,
            selected: None,
        })
    }

    pub fn poll(&mut self) {
        self.visible = self.buttons.snapshot();
    }

    pub fn after_command(
        &mut self,
        old_screen: Screen,
        old_id: Option<QuestionId>,
        host: &Host,
        command: Command,
    ) {
        let screen = host.screen();
        let id = host.current_id();
        if screen == Screen::Finished {
            self.buttons.reset();
            // The ending game has no legitimate new player presses.
            drop(self.server.take());
            self.invites.clear();
            self.invites_open = false;
            self.selected = None;
        } else if matches!(
            screen,
            Screen::Table | Screen::SpecialSetup | Screen::FinalThemes | Screen::FinalWagers
        ) || (screen == Screen::Question && (old_screen != screen || old_id != id))
        {
            self.buttons.reset();
        } else if !host.question_uses_buzzer() || matches!(command, Command::Judge(..)) {
            self.buttons.disarm();
        }
        self.poll();
    }

    pub fn action(&mut self, screen: Screen, action: Action) -> Task<Message> {
        match action {
            Action::Open(epoch) if screen == Screen::Question => {
                self.buttons.arm_if_epoch(epoch);
            }
            Action::Open(_) => {}
            Action::Close(epoch) => {
                self.buttons.disarm_if_epoch(epoch);
            }
            Action::ToggleInvites => {
                self.invites_open = !self.invites_open;
                self.selected = None;
            }
            Action::Select(index) if self.invites_open && index < self.invites.len() => {
                self.selected = Some(index);
            }
            Action::Copy(index) if self.invites_open => {
                if let Some((_, url)) = self.invites.get(index) {
                    return iced::clipboard::write(url.clone());
                }
            }
            Action::Select(_) | Action::Copy(_) => {}
        }
        self.poll();
        Task::none()
    }

    pub fn active(&self) -> bool {
        self.server.is_some()
    }

    pub fn label(&self) -> String {
        if let Some(winner) = &self.visible.winner {
            format!("First buzz: {}", winner.name)
        } else if self.visible.armed {
            "Player buttons OPEN".to_owned()
        } else {
            "Player buttons CLOSED".to_owned()
        }
    }

    pub fn controls<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let action = |command| Message::BuzzerAction(app.revision, command);
        let gray = Color::from_rgb8(48, 48, 48);
        let green = Color::from_rgb8(21, 100, 65);
        let red = Color::from_rgb8(132, 29, 30);
        let invite_label = if self.invites_open {
            "HIDE PLAYER LINKS"
        } else {
            "PLAYER LINKS"
        };
        let mut items = column![
            button(text(invite_label).size(15))
                .width(Length::Fill)
                .height(44)
                .style(host_button(gray))
                .on_press(action(Action::ToggleInvites))
        ]
        .spacing(6);
        if app.host.question_uses_buzzer() {
            let (label, color, command) = if self.visible.armed {
                ("CLOSE BUTTONS", red, Action::Close(self.visible.epoch))
            } else if self.visible.winner.is_some() {
                ("REOPEN BUTTONS", green, Action::Open(self.visible.epoch))
            } else {
                ("OPEN BUTTONS", green, Action::Open(self.visible.epoch))
            };
            items = items.push(
                button(text(label).size(15))
                    .width(Length::Fill)
                    .height(44)
                    .style(host_button(color))
                    .on_press(action(command)),
            );
        }
        if self.invites_open {
            items = items.push(text("Private links – one per player").size(14));
            for (index, (name, _)) in self.invites.iter().enumerate() {
                items = items.push(
                    button(text(name).size(15))
                        .width(Length::Fill)
                        .height(44)
                        .style(host_button(gray))
                        .on_press(action(Action::Select(index))),
                );
            }
            if let Some(index) = self.selected
                && let Some((name, url)) = self.invites.get(index)
            {
                // Short lines fit the compact score panel. Copy uses exact URL.
                let mut link = Column::new().spacing(2).push(text(name).size(15));
                for chunk in url.as_bytes().chunks(24) {
                    link = link.push(text(String::from_utf8_lossy(chunk).into_owned()).size(12));
                }
                items = items
                    .push(
                        container(link)
                            .width(Length::Fill)
                            .padding(5)
                            .style(host_panel(gray)),
                    )
                    .push(
                        button(text("COPY LINK").size(15))
                            .height(44)
                            .width(Length::Fill)
                            .style(host_button(gray))
                            .on_press(action(Action::Copy(index))),
                    );
            }
        }
        items.into()
    }

    #[cfg(test)]
    pub(crate) fn fixture() -> (Self, String) {
        let buttons = Buzzer::default();
        let token = buttons.register(0, "Player 1").unwrap();
        let visible = buttons.snapshot();
        (
            Self {
                buttons,
                server: None,
                invites: vec![],
                visible,
                invites_open: false,
                selected: None,
            },
            token,
        )
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Snapshot {
        self.buttons.snapshot()
    }

    #[cfg(test)]
    pub(crate) fn press(&self, token: &str, epoch: u64) -> si_host::buzzer::Press {
        self.buttons.press(token, epoch)
    }
}

/// Parse opt-in flags before pack/player positional arguments. No implicit
/// bind address, DNS lookup, or listener creation happens here.
pub fn parse_args(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<(Option<SocketAddr>, std::path::PathBuf, Vec<String>, u64), String> {
    const USAGE: &str = "Usage: si-host [--selection-seconds N] [--buzzer | --buzzer-bind PRIVATE_IP:PORT] <pack.siq> [player-name ...] (selection: default 3; 0 manual)";
    let mut address = None;
    let mut selection_seconds = None;
    let mut path = args.next().ok_or(USAGE)?;
    loop {
        if path == "--buzzer" {
            if address.is_some() {
                return Err("Choose one buzzer option".into());
            }
            address = Some(SocketAddr::from(([127, 0, 0, 1], 0)));
        } else if path == "--buzzer-bind" {
            if address.is_some() {
                return Err("Choose one buzzer option".into());
            }
            let value = args.next().ok_or(USAGE)?;
            address = Some(
                value
                    .to_str()
                    .ok_or("Bind address must be UTF-8")?
                    .parse::<SocketAddr>()
                    .map_err(|_| "Use an explicit IP:port (IPv6 requires brackets)")?,
            );
        } else if path == "--selection-seconds" {
            if selection_seconds.is_some() {
                return Err("Provide --selection-seconds only once".into());
            }
            let value = args.next().ok_or(USAGE)?;
            let seconds = value
                .to_str()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|seconds| *seconds <= MAX_SELECTION_SECONDS)
                .ok_or("Selection seconds must be an integer from 0 to 3600 (0 manual)")?;
            selection_seconds = Some(seconds);
        } else if path == "--" {
            path = args.next().ok_or(USAGE)?;
            break;
        } else if path.to_str().is_some_and(|p| p.starts_with("--")) {
            return Err(USAGE.into());
        } else {
            break;
        }
        path = args.next().ok_or(USAGE)?;
    }
    let players = args
        .map(|name| {
            name.into_string()
                .map_err(|_| "player names must be valid UTF-8".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((
        address,
        path.into(),
        players,
        selection_seconds.unwrap_or(DEFAULT_SELECTION_SECONDS),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(items: &[&str]) -> std::vec::IntoIter<std::ffi::OsString> {
        items
            .iter()
            .map(|s| std::ffi::OsString::from(*s))
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn cli_is_opt_in_and_preserves_old_positional_args() {
        let (addr, path, names, selection) =
            parse_args(args(&["pack.siq", "Alice", "Bob"])).unwrap();
        assert_eq!(addr, None);
        assert_eq!(path, std::path::PathBuf::from("pack.siq"));
        assert_eq!(names, vec!["Alice", "Bob"]);
        assert_eq!(selection, DEFAULT_SELECTION_SECONDS);
        assert_eq!(
            parse_args(args(&["--buzzer", "pack.siq"])).unwrap().0,
            Some(SocketAddr::from(([127, 0, 0, 1], 0)))
        );
        assert!(
            parse_args(args(&[
                "--buzzer",
                "--buzzer-bind",
                "127.0.0.1:8088",
                "pack.siq"
            ]))
            .is_err()
        );
    }
    #[test]
    fn selection_seconds_accepts_manual_custom_and_buzzer_flags_in_either_order() {
        assert_eq!(
            parse_args(args(&["--selection-seconds", "0", "pack.siq"]))
                .unwrap()
                .3,
            0
        );
        let (addr, path, names, selection) = parse_args(args(&[
            "--buzzer",
            "--selection-seconds",
            "25",
            "pack.siq",
            "Alice",
        ]))
        .unwrap();
        assert!(addr.is_some());
        assert_eq!(path, std::path::PathBuf::from("pack.siq"));
        assert_eq!(names, ["Alice"]);
        assert_eq!(selection, 25);
        for value in ["-1", "3.5", "bad", "3601"] {
            assert!(parse_args(args(&["--selection-seconds", value, "pack.siq"])).is_err());
        }
        assert!(
            parse_args(args(&[
                "--selection-seconds",
                "0",
                "--selection-seconds",
                "3",
                "pack.siq"
            ]))
            .is_err()
        );
        assert!(parse_args(args(&["--selection-seconds"])).is_err());
    }
}
