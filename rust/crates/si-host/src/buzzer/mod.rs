//! First-press-wins player buttons. The host owns all game decisions.
mod http;
pub use http::BuzzerServer;

use std::sync::{Arc, Mutex};

const MAX_PLAYERS: usize = 32;

/// A slot is stable for the lifetime of a buzzer session.
pub type PlayerSlot = u8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Winner {
    pub slot: PlayerSlot,
    pub name: String,
    pub epoch: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub epoch: u64,
    pub armed: bool,
    pub winner: Option<Winner>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Press {
    Accepted,
    AlreadyWon,
    Closed,
    Stale,
    Unauthorized,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistrationError {
    InvalidSlot,
    InvalidName,
    SlotOccupied,
}

/// Share this handle with the HTTP server and host UI. All transitions are
/// serialized by the same mutex, so precisely one press can win an epoch.
#[derive(Clone, Default)]
pub struct Buzzer {
    inner: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    epoch: u64,
    armed: bool,
    winner: Option<Winner>,
    players: Vec<Player>,
}

#[derive(Clone)]
struct Player {
    slot: PlayerSlot,
    name: String,
    token: String,
}

impl Buzzer {
    /// Register a host-assigned slot, returning its private 256-bit capability.
    /// A slot cannot be silently replaced: revoke first, then register.
    pub fn register(&self, slot: PlayerSlot, name: &str) -> Result<String, RegistrationError> {
        if usize::from(slot) >= MAX_PLAYERS {
            return Err(RegistrationError::InvalidSlot);
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
            return Err(RegistrationError::InvalidName);
        }
        let mut state = self.inner.lock().expect("buzzer state poisoned");
        if state.players.iter().any(|p| p.slot == slot) {
            return Err(RegistrationError::SlotOccupied);
        }
        let mut token = String::with_capacity(64);
        use std::fmt::Write as _;
        for byte in rand::random::<[u8; 32]>() {
            write!(&mut token, "{byte:02x}").expect("writing to String cannot fail");
        }
        state.players.push(Player {
            slot,
            name: name.to_owned(),
            token: token.clone(),
        });
        Ok(token)
    }

    /// Revoke a player's access. A recorded winner remains for this epoch.
    pub fn revoke(&self, slot: PlayerSlot) {
        self.inner
            .lock()
            .expect("buzzer state poisoned")
            .players
            .retain(|p| p.slot != slot);
    }

    /// Explicitly open a fresh answer opportunity, clearing any previous winner.
    /// Call only once per host transition to accepting answers.
    pub fn arm(&self) -> u64 {
        let mut state = self.inner.lock().expect("buzzer state poisoned");
        state.next_epoch();
        state.winner = None;
        state.armed = true;
        state.epoch
    }

    /// Atomically guard a queued host-open event against a changed epoch.
    pub fn arm_if_epoch(&self, expected: u64) -> bool {
        let mut state = self.inner.lock().expect("buzzer state poisoned");
        if state.epoch != expected || state.armed {
            return false;
        }
        state.next_epoch();
        state.winner = None;
        state.armed = true;
        true
    }

    /// Stop accepting presses while retaining the winner for host review.
    pub fn disarm(&self) {
        self.inner.lock().expect("buzzer state poisoned").armed = false;
    }

    /// Atomically guard a queued host-close event against a later opportunity.
    pub fn disarm_if_epoch(&self, expected: u64) -> bool {
        let mut state = self.inner.lock().expect("buzzer state poisoned");
        if state.epoch != expected {
            return false;
        }
        state.armed = false;
        true
    }

    /// Invalidate outstanding browser presses and clear the winner.
    /// Registrations survive a reset between questions.
    pub fn reset(&self) {
        let mut state = self.inner.lock().expect("buzzer state poisoned");
        state.next_epoch();
        state.armed = false;
        state.winner = None;
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.lock().expect("buzzer state poisoned").snapshot()
    }

    /// Server receipt order (mutex acquisition), never a client timestamp.
    pub fn press(&self, token: &str, epoch: u64) -> Press {
        let mut state = self.inner.lock().expect("buzzer state poisoned");
        let Some(player) = state.authenticate(token).cloned() else {
            return Press::Unauthorized;
        };
        if state.epoch != epoch {
            return Press::Stale;
        }
        if state.winner.is_some() {
            return Press::AlreadyWon;
        }
        if !state.armed {
            return Press::Closed;
        }
        state.winner = Some(Winner {
            slot: player.slot,
            name: player.name,
            epoch,
        });
        state.armed = false;
        Press::Accepted
    }

    fn player_snapshot(&self, token: &str) -> Option<(Player, Snapshot)> {
        let state = self.inner.lock().expect("buzzer state poisoned");
        Some((state.authenticate(token)?.clone(), state.snapshot()))
    }
}

impl State {
    fn next_epoch(&mut self) {
        self.epoch = self.epoch.checked_add(1).expect("buzzer epoch exhausted");
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            epoch: self.epoch,
            armed: self.armed,
            winner: self.winner.clone(),
        }
    }

    fn authenticate(&self, token: &str) -> Option<&Player> {
        if token.len() != 64 {
            return None;
        }
        self.players.iter().find(|p| {
            // Fixed-size comparison avoids early exit on a matching prefix.
            p.token
                .bytes()
                .zip(token.bytes())
                .fold(0u8, |diff, (a, b)| diff | (a ^ b))
                == 0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Barrier, thread};

    #[test]
    fn rejects_closed_stale_duplicate_and_revoked_presses() {
        let buzzer = Buzzer::default();
        let a = buzzer.register(0, "Alice").unwrap();
        let b = buzzer.register(1, "Bob").unwrap();
        assert_eq!(buzzer.press(&a, 0), Press::Closed);
        let epoch = buzzer.arm();
        assert_eq!(buzzer.press(&a, epoch - 1), Press::Stale);
        assert_eq!(buzzer.press(&a, epoch), Press::Accepted);
        assert_eq!(buzzer.press(&a, epoch), Press::AlreadyWon);
        assert_eq!(buzzer.press(&b, epoch), Press::AlreadyWon);
        assert_eq!(buzzer.snapshot().winner.unwrap().name, "Alice");
        buzzer.disarm();
        assert!(buzzer.snapshot().winner.is_some());
        buzzer.reset();
        assert!(buzzer.snapshot().winner.is_none());
        assert_eq!(buzzer.press(&a, epoch), Press::Stale);
        let epoch = buzzer.arm();
        buzzer.revoke(1);
        assert_eq!(buzzer.press(&b, epoch), Press::Unauthorized);
        assert_eq!(buzzer.press(&a, epoch), Press::Accepted);
    }

    #[test]
    fn only_one_concurrent_press_can_win() {
        let buzzer = Buzzer::default();
        let a = buzzer.register(0, "A").unwrap();
        let b = buzzer.register(1, "B").unwrap();
        let epoch = buzzer.arm();
        let gate = Arc::new(Barrier::new(3));
        let workers: Vec<_> = [a, b]
            .into_iter()
            .map(|token| {
                let buzzer = buzzer.clone();
                let gate = gate.clone();
                thread::spawn(move || {
                    gate.wait();
                    buzzer.press(&token, epoch)
                })
            })
            .collect();
        gate.wait();
        let results: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|&&r| r == Press::Accepted).count(), 1);
        assert_eq!(
            results.iter().filter(|&&r| r == Press::AlreadyWon).count(),
            1
        );
    }

    #[test]
    fn registrations_are_bounded_by_unique_slots() {
        let buzzer = Buzzer::default();
        assert_eq!(
            buzzer.register(32, "A"),
            Err(RegistrationError::InvalidSlot)
        );
        assert_eq!(
            buzzer.register(0, "A\nB"),
            Err(RegistrationError::InvalidName)
        );
        let a = buzzer.register(0, "A").unwrap();
        assert_eq!(
            buzzer.register(0, "B"),
            Err(RegistrationError::SlotOccupied)
        );
        buzzer.revoke(0);
        let b = buzzer.register(0, "B").unwrap();
        assert_ne!(a, b);
    }
}
