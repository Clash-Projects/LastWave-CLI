//! Continuous local-fixture IPC/decoder soak. External scripts sample process resources.
use anyhow::{Context, Result, bail};
use lastwave_audio::{Mpv, MpvEvent};
use serde_json::json;
use std::{path::PathBuf, time::Duration};

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().context("Usage: soak <owned-audio-file> [seconds]")?).canonicalize()?;
    let seconds: u64 = args.next().and_then(|v| v.to_str().and_then(|s| s.parse().ok())).unwrap_or(3600);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut player = Mpv::spawn(&["--ao=null".into(), "--loop-file=inf".into()], tx).await?;
    println!(
        "{}",
        json!({"event":"started","parent_pid":std::process::id(),"mpv_pid":player.process_id(),"seconds":seconds})
    );
    player.load(path.to_str().context("Path must be Unicode")?, false, None, "LastWave generated fixture soak").await?;
    let start = tokio::time::Instant::now();
    let mut ticks = tokio::time::interval(Duration::from_secs(10));
    let deadline = tokio::time::sleep(Duration::from_secs(seconds));
    tokio::pin!(deadline);
    let mut restarts = 0;
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            _ = ticks.tick() => {
                let quality = player.telemetry().await;
                if start.elapsed() > Duration::from_secs(10) && quality.source.sample_rate.is_none() { bail!("Audio stopped during soak"); }
                println!("{}", json!({"event":"sample","seconds":start.elapsed().as_secs(),"restarts":restarts,"quality":quality}));
            }
            event = rx.recv() => match event {
                Some((_, MpvEvent::Exited)) | None => bail!("mpv exited during soak"),
                Some((_, MpvEvent::EndFile { reason, .. })) if reason == "error" => bail!("decoder failed during soak"),
                Some((_, MpvEvent::PlaybackRestart)) => restarts += 1,
                _ => {}
            }
        }
    }
    player.quit().await;
    println!("{}", json!({"event":"complete","seconds":start.elapsed().as_secs(),"restarts":restarts}));
    Ok(())
}
