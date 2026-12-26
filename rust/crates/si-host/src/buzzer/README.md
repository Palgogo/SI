# Native LAN player buttons (experimental foundation)

This slice adds `si_host::buzzer`, a native first-press-wins state machine and
an embedded, phone-friendly browser button. No game rules are changed. There
is no network listener until the host explicitly starts one. The existing
host launcher is not yet wired to these APIs.

## Host API

```rust
use si_host::buzzer::{Buzzer, BuzzerServer};
use std::net::SocketAddr;

let buttons = Buzzer::default();
let server = BuzzerServer::loopback(buttons.clone(), 0)?;
// For trusted LAN play, explicitly select the host's private interface:
// let server = BuzzerServer::start(buttons.clone(), "192.168.1.23:8088".parse::<SocketAddr>()?)?;
let token = buttons.register(0, "Player 1").expect("valid slot");
let invite = server.player_url(&token); // Give only to Player 1; never log/publicly display.
let epoch = buttons.arm(); // Host has decided it is now accepting answers.
let state = buttons.snapshot(); // Poll from host UI; state.winner has slot/name/epoch.
buttons.disarm(); // Close upon reveal or judgement; retain current winner for review.
buttons.reset(); // Turn off and invalidate old presses when leaving the question.
// server.shutdown(); // Or let server drop with the application.
```

Registration is host-assigned, limited to 32 unique slots (the host currently
supports 1–10); each link grants only its player's button. Revoke a lost link
with `buttons.revoke(slot)`, then register that slot again. No browser can
change scores, answer, select questions, arm, reset, register or advance a game.
`arm()` opens a **new** epoch and clears the previous winner. `disarm()` is
idempotent and preserves the winner. `reset()` increments the epoch, closes
the button and clears the winner while preserving registrations. Do not call
`arm()` for every UI event or tick. For a wrong answer that permits another
player to respond, the host can explicitly arm a new epoch.

## Host wiring recipe

The following is intentionally a small integration recipe, not a second
implementation of the main host UI. Adapt it to the merged native host.

1. Parse optional flags **before** the existing pack/player positional arguments:
   `--buzzer` enables loopback with OS-selected port; `--buzzer-bind 192.168.1.23:8088`
   explicitly enables LAN. Neither flag is present by default. Reject conflicting
   flags and invalid addresses (report a normal setup error). Never infer a
   public address or bind to all interfaces.
2. Before `iced::daemon(...).run_with(...)`, with the existing `host` already
   constructed, create an optional session. Use the actual host roster,
   matching the slot index used by `Command::Judge`:

   ```rust
   use si_host::buzzer::{Buzzer, BuzzerServer, Snapshot};
   struct PlayerButtons {
       buttons: Buzzer,
       // Ownership keeps listener alive. Drop/shutdown stops it.
       server: BuzzerServer,
       invites: Vec<(String, String)>,
       visible: Snapshot,
   }

   fn start_buttons(host: &si_host::Host, addr: std::net::SocketAddr)
       -> Result<PlayerButtons, String>
   {
       let buttons = Buzzer::default();
       let mut slots = Vec::new();
       for (index, name) in host.players().iter().enumerate() {
           let token = buttons.register(index as u8, name)
               .map_err(|e| format!("Could not register player: {e:?}"))?;
           slots.push((name.clone(), token));
       }
       let server = BuzzerServer::start(buttons.clone(), addr)
           .map_err(|e| format!("Could not open player buttons: {e}"))?;
       let invites = slots.into_iter()
           .map(|(name, token)| (name, server.player_url(&token)))
           .collect();
       let visible = buttons.snapshot();
       Ok(PlayerButtons { buttons, server, invites, visible })
   }
   ```

   Add `player_buttons: Option<PlayerButtons>` to `App`; store the session in
   `run_with` and initialize existing test App literals with `None`. Present
   invites privately in a host-only setup/control UI (individual copy); do not
   show them on the audience screen, log them, or copy all links to a shared
   chat. For the first rehearsal, select one player at a time and send their
   individual link privately, using the existing host controls independently.

3. Add `Message::PollButtons` and reuse the merged host's nonblocking bounded
   tick pattern (e.g. 100–250ms). Subscribe only while a session is enabled;
   **do not** tie this subscription to a running timer (buttons can work when
   clocks are paused). On the message:

   ```rust
   if let Some(session) = &mut app.player_buttons {
       session.visible = session.buttons.snapshot();
   }
   return Task::none();
   ```

   In the host view, render `session.visible.winner.as_ref().map(|w| &w.name)`
   as “First: {name}” and show whether buttons are open. This is observation
   only. Do not call `Host::apply`, change game revision, or issue a command
   merely because a player won. Keep manual judgement available.

4. On successful game transitions, reset/disarm in a host-controlled manner:
   capture `old_screen = app.host.screen()` and `old_id = app.host.current_id()`
   before `Host::apply(command)`; after success, compare new screen/id. When
   leaving a question for reveal, call `disarm()` to retain the winner. When
   entering a new question, returning to the table, or finishing, call
   `reset()`. A judgement must close the current opportunity even when the
   question remains active. Add a revision-guarded host-only “OPEN BUTTONS”
   action allowed only for a question the host is accepting answers on
   (including after a media clip is ready if applicable). Call `arm()` once
   when the host presses it; disable that action if already armed. A host-only
   “CLOSE BUTTONS” action calls `disarm()`. Refresh the visible snapshot after
   commands. Never arm on reveal or silently allow presses during media setup.
   Reopening after a winner is an explicit new opportunity, not a retry
   generated by a client or timer.

5. When ending the game, disarm/reset and drop the optional server session.
   Closing only the audience window does not stop the host listener. The
   listener uses a nonblocking accept loop, at most 16 concurrent connections,
   capped request headers (4 KiB), absolute two-second request deadlines and
   short socket I/O timeouts. Its drop sets cancellation, joins the threads
   and resets buttons. No background service starts on application launch.

## Browser behavior and security boundary

The phone receives one plain HTTP page with no external assets, no third-party
services, and no question/answer/score access. A large touch target opens only
for an armed epoch. The page polls every 350 ms (after the previous request
completes); a press posts that exact epoch. The local server serializes accepted
presses under one mutex; it trusts receipt order, not handset timestamps or
client latency claims. It reports the first player's name to other registered
players. Disconnected clients show reconnecting and disable the button, and
must obtain the current epoch before pressing. Multiple taps are harmless.

Use only a **trusted private LAN**. The bind IP must be a specific loopback,
RFC1918/link-local IPv4 or unique-local IPv6 address; port 0 or an unprivileged
port is required. Wildcard/public binds are rejected. The server requires the
literal bound IP/port in Host (or localhost for loopback), rejects mismatched
Origin, does not enable CORS, and requires a per-player random 256-bit bearer
capability for state/press. The invite's fragment is not transmitted with the
page request; the browser saves it in tab session storage, removes it from the
address bar, and sends it only in Authorization headers. The server does not
log requests or tokens. The browser has a restrictive content security policy,
no-store caching, and no external links.

Plain HTTP is **not encrypted**: other devices on an untrusted or hostile
network may intercept a capability; do not expose this port via forwarding,
a public tunnel, or public Wi-Fi. This is not a hardened internet service,
not a public game server, and has no authentication beyond host-distributed
capabilities. Network latency means the first request observed by the server
wins; it does not guarantee simultaneous taps are ordered by physical time.
Background tabs may throttle browser polling. HTTPS, discovery/QR UX, richer
localization, and actual host UI/packaging glue are later integration work.

## Verification to run after parallel development

Source tests cover registration, stale/duplicate presses, concurrent
first-winner, reset/disarm/revocation, and HTTP address/header validation.
No build, tests, live server, physical phone checks or CI results were run
for this independent draft. After integration, rehearse two devices on a
trusted LAN, inspect that only one wins, reveal/transition then replay a stale
epoch, disconnect/reconnect, revoke/reissue a player link, and confirm the
listener shuts down. Verify host manual NEXT and scoring still work.
