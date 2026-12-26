use gst::prelude::*;
use gstreamer as gst;
use si_media::{MediaAsset, MediaKind, Playback, PlaybackEvent};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::{
    env,
    io::{self, BufRead},
    sync::mpsc,
    thread,
    time::Duration,
};

/// Opt-in headless test sink: receives real decoded raw buffers from playbin,
/// preserving clock timing. Never selected by default in production.
#[derive(Default)]
struct DecodeCounter {
    buffers: AtomicU64,
    bytes: AtomicU64,
    raw_buffers: AtomicU64,
}
fn counting_sink(media: &'static str, counter: Arc<DecodeCounter>) -> Result<gst::Element, String> {
    let sink = gst::ElementFactory::make("fakesink")
        .property("sync", true)
        .property("signal-handoffs", true)
        .build()
        .map_err(|error| format!("test sink: {error}"))?;
    sink.connect("handoff", false, move |values| {
        if let (Ok(buffer), Ok(pad)) = (values[1].get::<gst::Buffer>(), values[2].get::<gst::Pad>())
        {
            counter.buffers.fetch_add(1, Ordering::Relaxed);
            counter
                .bytes
                .fetch_add(buffer.size() as u64, Ordering::Relaxed);
            if pad
                .current_caps()
                .and_then(|caps| caps.structure(0).map(|s| s.name().to_string()))
                .is_some_and(|name| name == media)
            {
                counter.raw_buffers.fetch_add(1, Ordering::Relaxed);
            }
        }
        None
    });
    Ok(sink)
}

fn usage() -> String {
    "usage: si-media-play file <audio|video> <local-file>\n       si-media-play siq <audio|video> <package.siq> <decoded-asset-name>".into()
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mode = args
        .first()
        .and_then(|arg| arg.to_str())
        .ok_or_else(usage)?;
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
    let headless = env::var_os("SI_MEDIA_TEST_SINKS").is_some_and(|s| s == "1");
    let ximage = env::var_os("SI_MEDIA_TEST_XIMAGE").is_some_and(|s| s == "1");
    let audio_counter = Arc::new(DecodeCounter::default());
    let video_counter = Arc::new(DecodeCounter::default());
    let playback = if headless {
        gst::init().map_err(|e| format!("initialize GStreamer: {e}"))?;
        Playback::open_with_sinks(
            asset,
            Some(counting_sink("audio/x-raw", audio_counter.clone())?),
            Some(counting_sink("video/x-raw", video_counter.clone())?),
        )?
    } else if ximage {
        // Xvfb visual E2E: real native X11 video window (not an offscreen
        // sink), with synchronized decoded audio to avoid requiring speakers.
        gst::init().map_err(|e| format!("initialize GStreamer: {e}"))?;
        let video = gst::ElementFactory::make("ximagesink")
            .build()
            .map_err(|e| format!("create X11 visual test sink: {e}"))?;
        Playback::open_with_sinks(
            asset,
            Some(counting_sink("audio/x-raw", audio_counter.clone())?),
            Some(video),
        )?
    } else {
        Playback::open(asset)?
    };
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
                    let audio_buffers = audio_counter.raw_buffers.load(Ordering::Relaxed);
                    if ximage && audio_buffers > 0 {
                        println!("SI_MEDIA_STATUS End of clip; raw audio buffers: {audio_buffers}");
                    } else {
                        println!("SI_MEDIA_STATUS End of clip; press Play to replay");
                    }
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
                            let current = playback
                                .position_ms()
                                .ok_or("media position is not available")?;
                            let target = if offset >= 0 {
                                current.saturating_add(offset as u64)
                            } else {
                                current.saturating_sub(offset.unsigned_abs())
                            };
                            let target = playback
                                .duration_ms()
                                .map_or(target, |duration| target.min(duration));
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
                        if headless {
                            println!(
                                "DECODE audio_buffers={} audio_raw={} audio_bytes={} video_buffers={} video_raw={} video_bytes={}",
                                audio_counter.buffers.load(Ordering::Relaxed),
                                audio_counter.raw_buffers.load(Ordering::Relaxed),
                                audio_counter.bytes.load(Ordering::Relaxed),
                                video_counter.buffers.load(Ordering::Relaxed),
                                video_counter.raw_buffers.load(Ordering::Relaxed),
                                video_counter.bytes.load(Ordering::Relaxed)
                            );
                        }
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
