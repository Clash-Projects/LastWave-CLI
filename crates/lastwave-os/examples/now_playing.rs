//! Shows a made-up track in the system's media controls and prints each request that arrives,
//! for trying the integration without a running music service:
//!
//! ```sh
//! cargo run -p lastwave-os --example now_playing [--paused] [--youtube] [--title <title>] [cover.jpg]
//! ```
//!
//! On Linux, `playerctl -p lastwave play-pause` or `busctl --user call org.mpris.MediaPlayer2.lastwave
//! /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player Seek x 10000000` send requests too.

use std::{sync::Arc, time::Duration};

use lastwave_os::media::{Command, Controls, State, Track};

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut paused, mut youtube, mut title, mut artwork) = (false, false, "Example Song".to_owned(), None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--paused" => paused = true,
            "--youtube" => youtube = true,
            "--title" => title = args.next().expect("--title takes the title"),
            path => artwork = Some(Arc::from(std::fs::read(path).expect("cover is readable"))),
        }
    }
    let link = if youtube {
        "https://music.youtube.com/watch?v=dQw4w9WgXcQ"
    } else {
        "https://example.com/music/example-song"
    };
    lastwave_os::run_main(move || {
        let (tx, rx) = std::sync::mpsc::channel();
        let controls = Controls::new(move |command| {
            let _ = tx.send(command);
        })
        .expect("this system has no media controls lastwave can use");
        let track = Track {
            title,
            artist: "lastwave".into(),
            album: "Media Controls".into(),
            duration: Duration::from_secs(215),
            artwork,
            link: Some(link.into()),
        };
        let mut state = State { track: Some(track), playing: !paused, position: Duration::ZERO, volume: u16::MAX / 2 };
        let mut since = std::time::Instant::now();
        controls.update(state.clone());
        println!("Showing a track. Try the media keys, Control Center or playerctl; Ctrl+C quits.");
        for command in rx {
            println!("{command:?}");
            if state.playing {
                state.position += since.elapsed();
            }
            since = std::time::Instant::now();
            match command {
                Command::Play => state.playing = true,
                Command::Pause => state.playing = false,
                Command::Toggle => state.playing = !state.playing,
                Command::Seek(position) => state.position = position,
                Command::Next | Command::Previous => state.position = Duration::ZERO,
                Command::Volume(volume) => state.volume = volume,
            }
            controls.update(state.clone());
        }
    });
}
