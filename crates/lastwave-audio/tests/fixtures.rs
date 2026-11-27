//! Real decoder/IPC tests. Fixtures are generated, never downloaded music.
use lastwave_audio::{
    Mpv, MpvEvent,
    quality::{EqBand, Processing},
};
use serde_json::json;
use std::{fs, process::Command, time::Duration};

fn mpv_available() -> bool {
    let available = Command::new("mpv").arg("--version").output().is_ok_and(|o| o.status.success());
    assert!(available || std::env::var_os("LASTWAVE_REQUIRE_MPV").is_none(), "mpv is required");
    available
}

fn wav(rate: u32, bits: u16) -> Vec<u8> {
    let frames = rate * 2;
    let bytes_per_sample = bits / 8;
    let data_size = frames * u32::from(bytes_per_sample) * 2;
    let mut out = Vec::with_capacity(data_size as usize + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_size).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(bytes_per_sample) * 2).to_le_bytes());
    out.extend_from_slice(&(bytes_per_sample * 2).to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    for frame in 0..frames {
        let phase = f64::from(frame) * 440.0 * std::f64::consts::TAU / f64::from(rate);
        let sample = (phase.sin() * 0.05 * ((1u64 << (bits - 1)) - 1) as f64) as i32;
        for _ in 0..2 {
            out.extend_from_slice(&sample.to_le_bytes()[..usize::from(bytes_per_sample)]);
        }
    }
    out
}

#[tokio::test]
async fn generated_flac_reports_source_and_output_at_three_rates() {
    if !mpv_available() {
        return;
    }
    let root = std::env::temp_dir().join(format!("lastwave-formats-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    for (rate, bits) in [(44_100, 16), (96_000, 24), (192_000, 24)] {
        let wave = root.join(format!("{bits}-{rate}.wav"));
        let flac = root.join(format!("{bits}-{rate}.flac"));
        fs::write(&wave, wav(rate, bits)).unwrap();
        let encoded = Command::new("mpv")
            .args(["--no-config", "--no-video", "--oac=flac", "--of=flac"])
            .arg(format!("--o={}", flac.display()))
            .arg(&wave)
            .output()
            .unwrap();
        assert!(encoded.status.success(), "{}", String::from_utf8_lossy(&encoded.stderr));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut player = Mpv::spawn(&["--ao=null".into()], tx).await.unwrap();
        player.load(flac.to_str().unwrap(), false, None, "Generated FLAC").await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            while let Some((_, event)) = rx.recv().await {
                if event == MpvEvent::PlaybackRestart {
                    break;
                }
            }
        })
        .await
        .expect("decoder did not start");
        player.set("pause", json!(true)).await.unwrap();
        let telemetry = player.telemetry().await;
        assert_eq!(telemetry.codec.as_deref(), Some("flac"));
        assert_eq!(telemetry.source.sample_rate, Some(u64::from(rate)));
        assert_eq!(telemetry.output.sample_rate, Some(u64::from(rate)));
        assert_eq!(telemetry.source.channels, Some(2));
        assert_eq!(telemetry.backend.as_deref(), Some("null"));
        assert!(!telemetry.bit_perfect_verified);
        println!("{bits}/{rate}: {}", serde_json::to_string(&telemetry).unwrap());
        player.quit().await;
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn real_mpv_applies_the_combined_processing_chain() {
    if !mpv_available() {
        return;
    }
    let processing = Processing {
        volume: 65.0,
        speed: 1.25,
        normalize: true,
        skip_silence: true,
        eq: vec![EqBand { frequency: 1000.0, gain: 2.0, q: 1.0 }],
        ..Processing::default()
    };
    let mut args = processing.arguments().unwrap();
    args.push("--ao=null".into());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut player = Mpv::spawn(&args, tx).await.unwrap();
    player.load("av://lavfi:sine=frequency=440:duration=6", false, None, "Generated processing tone").await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Some((_, MpvEvent::PlaybackRestart)) => break,
                Some((_, MpvEvent::EndFile { reason, error, .. })) if reason == "error" => {
                    panic!("combined processing failed: {error:?}");
                }
                Some((_, MpvEvent::Exited)) | None => panic!("mpv exited before decoding"),
                _ => {}
            }
        }
    })
    .await
    .expect("combined processing never produced audio");
    player.set("pause", json!(true)).await.unwrap();
    let observed = player.telemetry().await;
    assert_eq!(observed.volume, Some(65.0));
    assert_eq!(observed.speed, Some(1.25));
    assert!(observed.filters.as_array().is_some_and(|filters| !filters.is_empty()));
    assert!(observed.source.sample_rate.is_some());
    assert!(observed.output.sample_rate.is_some());
    assert_eq!(observed.backend.as_deref(), Some("null"));
    assert!(!observed.bit_perfect_verified);
    player.quit().await;
}
