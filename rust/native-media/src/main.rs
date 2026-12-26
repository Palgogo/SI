use si_media::{MediaAsset, MediaKind, Playback, PlaybackEvent};
use std::{
    env,
    io::{self, BufRead},
    sync::mpsc,
    thread,
    time::Duration,
};

fn usage() -> String {
    "usage: si-media-play file <audio|video> <local-file>\n       si-media-play siq <audio|video> <package.siq> <decoded-asset-name>".into()
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mode = args.first().and_then(|arg| arg.to_str()).ok_or_else(usage)?;
    let kind = match args.get(1).and_then(|arg| arg.to_str()) {
        Some("audio") => MediaKind::Audio,
        Some("video") => MediaKind::Video,
        _ => return Err(usage()),
    };
    let path = args.get(2).ok_or_else(usage)?;
    let asset = match mode {
        "file" if args.len() == 3 => MediaAsset::from_local(path, kind)?,
        "siq" if args.len() == 4 => {
            let reference = args[3].to_str().ok_or("SIQ reference must be UTF-8")?;
            MediaAsset::from_siq_file(path, kind, reference)?
        }
        _ => return Err(usage()),
    };
    let playback = Playback::open(asset)?;
    playback.play()?;
    println!("SI_MEDIA_STATUS Playing");
    println!("Playing. Commands: play, pause, seek <ms>, volume <0..1>, status, stop, quit");

    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });

    loop {
        for event in playback.poll_events() {
            match event {
                PlaybackEvent::Error(message) => {
                    let _ = playback.stop();
                    return Err(message);
                }
                PlaybackEvent::EndOfStream => {
                    println!("SI_MEDIA_STATUS End of clip; press Play to replay");
                    println!("End of clip; stopped. Use play to replay or quit.");
                    playback.stop()?;
                }
                other => println!("{other:?}"),
            }
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => {
                let words: Vec<_> = line.split_whitespace().collect();
                let result = match words.as_slice() {
                    ["play"] => playback.play(),
                    ["pause"] => playback.pause(),
                    ["stop"] => playback.stop(),
                    ["seek", value] => value
                        .parse::<u64>()
                        .map_err(|_| "seek requires milliseconds".into())
                        .and_then(|milliseconds| playback.seek_ms(milliseconds)),
                    ["seek-relative", value] => value
                        .parse::<i64>()
                        .map_err(|_| "seek-relative requires signed milliseconds".into())
                        .and_then(|offset| {
                            let current = playback.position_ms().ok_or("media position is not available")?;
                            let target = if offset >= 0 { current.saturating_add(offset as u64) } else { current.saturating_sub(offset.unsigned_abs()) };
                            let target = playback.duration_ms().map_or(target, |duration| target.min(duration));
                            playback.seek_ms(target)
                        }),
                    ["volume", value] => value
                        .parse::<f64>()
                        .map_err(|_| "volume requires a number".into())
                        .and_then(|volume| playback.set_volume(volume)),
                    ["status"] => {
                        println!(
                            "position_ms={:?}, duration_ms={:?}",
                            playback.position_ms(),
                            playback.duration_ms()
                        );
                        Ok(())
                    }
                    ["quit"] => return playback.stop(),
                    [] => Ok(()),
                    _ => Err("unknown command".into()),
                };
                if let Err(message) = result {
                    println!("SI_MEDIA_ERROR {message}");
                    eprintln!("{message}");
                } else if let Some(command) = words.first() {
                    println!("SI_MEDIA_STATUS Command accepted: {command}");
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return playback.stop(),
        }
    }
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            println!("SI_MEDIA_ERROR {message}");
            eprintln!("{message}");
            std::process::ExitCode::FAILURE
        }
    }
}
