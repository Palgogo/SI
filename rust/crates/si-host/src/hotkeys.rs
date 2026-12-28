//! Keyboard shortcuts for every host control that is visible right now.
//!
//! Iced buttons cannot take keyboard focus, so each control that is drawn in the
//! host window also registers its key here while the view is built. A key press
//! then sends exactly the message of the control on screen: a key never does what
//! the host cannot see, and the hint on the button always matches the key.
use super::Message;
use iced::keyboard::{Key, Modifiers, key::Named};
use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotkey {
    /// A printable key, case-sensitive: 't' and 'T' (Shift+T) are different keys.
    Char(char),
    Space,
    Left,
    Right,
    Home,
    End,
    Escape,
    Enter,
}

impl Hotkey {
    /// The key as printed on a button.
    pub fn hint(self) -> String {
        match self {
            Hotkey::Char(c) if c.is_ascii_uppercase() => format!("Shift+{c}"),
            Hotkey::Char(c) => c.to_ascii_uppercase().to_string(),
            Hotkey::Space => "Space".into(),
            Hotkey::Left => "Left".into(),
            Hotkey::Right => "Right".into(),
            Hotkey::Home => "Home".into(),
            Hotkey::End => "End".into(),
            Hotkey::Escape => "Esc".into(),
            Hotkey::Enter => "Enter".into(),
        }
    }

    /// The shortcut for a key event; Ctrl, Alt and Super combinations are left to the system.
    pub fn from_event(key: &Key, modifiers: Modifiers) -> Option<Self> {
        if modifiers.control() || modifiers.alt() || modifiers.logo() {
            return None;
        }
        match key {
            Key::Named(Named::Space) => Some(Hotkey::Space),
            Key::Named(Named::ArrowLeft) => Some(Hotkey::Left),
            Key::Named(Named::ArrowRight) => Some(Hotkey::Right),
            Key::Named(Named::Home) => Some(Hotkey::Home),
            Key::Named(Named::End) => Some(Hotkey::End),
            Key::Named(Named::Escape) => Some(Hotkey::Escape),
            Key::Named(Named::Enter) => Some(Hotkey::Enter),
            Key::Character(text) => {
                let mut chars = text.chars();
                let c = chars.next()?;
                if chars.next().is_some() {
                    return None;
                }
                // NEXT keeps its own press/release guard in the subscription
                if c == 'n' || c == 'N' {
                    return None;
                }
                Some(Hotkey::Char(match c {
                    '=' => '+',
                    '_' => '-',
                    c => c,
                }))
            }
            _ => None,
        }
    }
}

thread_local! {
    static VISIBLE: RefCell<Vec<(Hotkey, Message)>> = const { RefCell::new(Vec::new()) };
}

/// Starts a new host view: the controls of the previous frame no longer exist.
pub fn begin_frame() {
    VISIBLE.with(|visible| visible.borrow_mut().clear());
}

/// Registers the key of a control drawn in this frame and returns its label with the key hint.
pub fn bind(label: impl AsRef<str>, key: Hotkey, message: Message) -> String {
    VISIBLE.with(|visible| visible.borrow_mut().push((key, message)));
    format!("{} [{}]", label.as_ref(), key.hint())
}

/// The message of the visible control with this key; the first registered control wins.
pub fn message_for(key: Hotkey) -> Option<Message> {
    VISIBLE.with(|visible| {
        visible
            .borrow()
            .iter()
            .find(|(bound, _)| *bound == key)
            .map(|(_, message)| message.clone())
    })
}

/// The digit key of the n-th player, theme or recipient (1-9).
pub fn digit(index: usize) -> Option<Hotkey> {
    (index < 9).then(|| Hotkey::Char(char::from(b'1' + index as u8)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_from_events() {
        let none = Modifiers::empty();
        assert_eq!(
            Hotkey::from_event(&Key::Character("t".into()), none),
            Some(Hotkey::Char('t'))
        );
        assert_eq!(
            Hotkey::from_event(&Key::Character("T".into()), Modifiers::SHIFT),
            Some(Hotkey::Char('T'))
        );
        assert_eq!(
            Hotkey::from_event(&Key::Character("=".into()), none),
            Some(Hotkey::Char('+'))
        );
        assert_eq!(
            Hotkey::from_event(&Key::Character("n".into()), none),
            None,
            "NEXT has its own guard"
        );
        assert_eq!(
            Hotkey::from_event(&Key::Character("q".into()), Modifiers::CTRL),
            None
        );
        assert_eq!(
            Hotkey::from_event(&Key::Named(Named::Space), none),
            Some(Hotkey::Space)
        );
    }

    #[test]
    fn only_visible_controls_answer() {
        begin_frame();
        let label = bind("OPEN BOARD", Hotkey::Char('b'), Message::ToggleBoard);
        assert_eq!(label, "OPEN BOARD [B]");
        assert!(matches!(
            message_for(Hotkey::Char('b')),
            Some(Message::ToggleBoard)
        ));
        begin_frame();
        assert!(
            message_for(Hotkey::Char('b')).is_none(),
            "a control of the previous frame"
        );
    }

    #[test]
    fn hints() {
        assert_eq!(Hotkey::Char('T').hint(), "Shift+T");
        assert_eq!(digit(0), Some(Hotkey::Char('1')));
        assert_eq!(digit(9), None);
    }
}
