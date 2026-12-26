//! Own a single native media helper. The worker, not Iced, owns child I/O.
use std::{
    collections::VecDeque,
    ffi::OsString,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy)]
pub enum MediaCommand {
    Play,
    Pause,
    Stop,
    Back,
    Forward,
}

impl MediaCommand {
    fn line(self) -> &'static str {
        match self {
            Self::Play => "play\n",
            Self::Pause => "pause\n",
            Self::Stop => "stop\n",
            Self::Back => "seek-relative -10000\n",
            Self::Forward => "seek-relative 10000\n",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Selection {
    revision: u64,
    kind: String,
    reference: String,
}

#[derive(Default)]
struct State {
    selection: Option<Selection>,
    commands: VecDeque<MediaCommand>,
    status: String,
    shutdown: bool,
}

#[derive(Default)]
pub struct MediaController {
    state: Arc<Mutex<State>>,
    worker: Option<JoinHandle<()>>,
}

impl MediaController {
    pub fn new(pack: PathBuf, helper: Option<OsString>) -> Self {
        let mut controller = Self::default();
        if let Some(helper) = helper {
            let state = Arc::clone(&controller.state);
            controller.worker = Some(thread::spawn(move || worker(state, pack, helper)));
        }
        controller
    }

    pub fn sync(&self, revision: u64, reference: Option<(&str, &str)>) {
        let mut state = self.state.lock().unwrap();
        state.selection = reference.map(|(kind, reference)| Selection {
            revision,
            kind: kind.into(),
            reference: reference.into(),
        });
        state.commands.clear();
        state.status = if state.selection.is_none() {
            String::new()
        } else if self.worker.is_some() {
            "Starting native playback…".into()
        } else {
            "Native playback disabled. Set SI_MEDIA_PLAYER to the helper executable.".into()
        };
    }

    pub fn command(&self, command: MediaCommand) {
        let mut state = self.state.lock().unwrap();
        if state.selection.is_some() && self.worker.is_some() && state.commands.len() < 16 {
            state.commands.push_back(command);
        }
    }

    pub fn status(&self) -> String {
        self.state.lock().unwrap().status.clone()
    }
    pub fn active(&self) -> bool {
        self.state.lock().unwrap().selection.is_some()
    }
}

impl Drop for MediaController {
    fn drop(&mut self) {
        self.state.lock().unwrap().shutdown = true;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn report(shared: &Mutex<State>, selection: &Option<Selection>, status: String) {
    let mut state = shared.lock().unwrap();
    if &state.selection == selection {
        state.status = status;
    }
}

fn retire(child: &mut Option<Child>) {
    if let Some(mut process) = child.take() {
        // EOF asks the helper to stop and clean up its private extracted asset.
        drop(process.stdin.take());
        let deadline = Instant::now() + Duration::from_millis(750);
        loop {
            match process.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
                _ => {
                    let _ = process.kill();
                    let _ = process.wait();
                    return;
                }
            }
        }
    }
}

fn worker(shared: Arc<Mutex<State>>, pack: PathBuf, helper: OsString) {
    let mut selection = None;
    let mut child: Option<Child> = None;
    let mut events = None;
    loop {
        let (wanted, commands, shutdown) = {
            let mut state = shared.lock().unwrap();
            (
                state.selection.clone(),
                std::mem::take(&mut state.commands),
                state.shutdown,
            )
        };
        if shutdown {
            retire(&mut child);
            return;
        }
        if wanted != selection {
            retire(&mut child);
            events = None;
            selection = wanted;
            if let Some(item) = &selection {
                // A newer selection may have arrived while stopping the old clip.
                if shared.lock().unwrap().selection != selection {
                    continue;
                }
                match Command::new(&helper)
                    .arg("siq")
                    .arg(&item.kind)
                    .arg(&pack)
                    .arg(&item.reference)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::inherit())
                    .spawn()
                {
                    Ok(mut process) => {
                        if let Some(stdout) = process.stdout.take() {
                            let (tx, rx) = mpsc::sync_channel::<String>(8);
                            events = Some(rx);
                            thread::spawn(move || {
                                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                                    if let Some(message) = line
                                        .strip_prefix("SI_MEDIA_STATUS ")
                                        .or_else(|| line.strip_prefix("SI_MEDIA_ERROR "))
                                    {
                                        let _ = tx.try_send(message.chars().take(400).collect());
                                    }
                                }
                            });
                        }
                        child = Some(process);
                        report(
                            &shared,
                            &selection,
                            "Native playback started (decoder loading)".into(),
                        );
                    }
                    Err(error) => report(
                        &shared,
                        &selection,
                        format!("Could not start native media helper: {error}"),
                    ),
                }
            }
        }
        let mut failure = None;
        if let Some(process) = child.as_mut() {
            match process.try_wait() {
                Ok(Some(status)) => {
                    failure = Some(format!(
                        "Media helper exited ({status}); see terminal for details"
                    ))
                }
                Err(error) => failure = Some(format!("Media helper status failed: {error}")),
                Ok(None) => {
                    for command in commands {
                        if let Some(stdin) = process.stdin.as_mut()
                            && let Err(error) = stdin.write_all(command.line().as_bytes())
                        {
                            failure = Some(format!("Media command failed: {error}"));
                            break;
                        }
                    }
                }
            }
        }
        if let Some(receiver) = &events {
            for message in receiver.try_iter() {
                report(&shared, &selection, message);
            }
        }
        if let Some(error) = failure {
            retire(&mut child);
            report(&shared, &selection, error);
            events = None;
        }
        thread::sleep(Duration::from_millis(50));
    }
}
