//! `lastwave doctor`: what each music service in use can reach, and through which path.

use anyhow::{Result, bail};
use lastwave_core::{
    doctor::{self, Check, Expect, Outcome, Section},
    paths::Paths,
    service::Service,
};

use crate::style;

const NAME_WIDTH: usize = 30;

pub async fn run(paths: &Paths, services: &[Service], offline: bool) -> Result<()> {
    println!("\n  {}\n", style::bold("lastwave doctor"));
    let mut tally = Tally::default();

    for &service in services {
        let report = |section: Section| print_section(&section, &mut tally);
        match service {
            #[cfg(feature = "ytmusic")]
            Service::YouTubeMusic => crate::ytmusic::doctor(paths, offline, report).await?,
            #[allow(unreachable_patterns)]
            other => bail!("{} isn't built into this lastwave", other.name()),
        }
    }
    print_section(&audio_devices().await, &mut tally);
    print_section(&crate::owned::diagnostics(paths, offline).await, &mut tally);
    if !offline {
        print_section(&doctor::external().await, &mut tally);
    }

    // Report optional and unavailable checks separately.
    let removed =
        (tally.removed > 0).then(|| format!(" · {} removed as expected", style::dim(&tally.removed.to_string())));
    println!(
        "  {} available{} · {}\n",
        style::green(&tally.available.to_string()),
        removed.unwrap_or_default(),
        if tally.problems == 0 {
            style::green("no problems")
        } else {
            style::red(&format!("{} problems", tally.problems))
        }
    );
    tally.finish()
}

async fn audio_devices() -> Section {
    let check = doctor::timed("mpv output devices", async {
        let (tx, _) = tokio::sync::mpsc::unbounded_channel();
        let mut player = lastwave_audio::Mpv::spawn(&[], tx).await?;
        let result = player.get("audio-device-list").await;
        player.quit().await;
        let devices = result?;
        let count = devices.as_array().map_or(0, Vec::len);
        if count == 0 {
            bail!("No output devices reported");
        }
        Ok(format!("{count} device entries; hardware playback not tested"))
    })
    .await;
    Section { title: "AUDIO", checks: vec![check] }
}

#[derive(Default)]
struct Tally {
    available: usize,
    removed: usize,
    problems: usize,
}

impl Tally {
    fn finish(&self) -> Result<()> {
        if self.problems > 0 {
            bail!("Doctor found {} required checks that failed", self.problems);
        }
        Ok(())
    }
}

fn print_section(section: &Section, tally: &mut Tally) {
    println!("  {}", style::dim(section.title));
    for check in &section.checks {
        print_check(check, tally);
    }
    println!();
}

fn print_check(check: &Check, tally: &mut Tally) {
    let name = format!("{:<NAME_WIDTH$}", check.name);
    let line = match (&check.outcome, check.expect) {
        (Outcome::Ok(detail), Expect::Available) => {
            tally.available += 1;
            format!("{}  {name}{}", style::green("✓"), style::dim(detail))
        }
        (Outcome::Ok(detail), Expect::Removed) => {
            tally.available += 1;
            format!("{}  {name}{}", style::cyan("✓"), style::cyan(&format!("available after all · {detail}")))
        }
        (Outcome::Ok(detail), Expect::Optional) => {
            tally.available += 1;
            format!("{}  {name}{}", style::green("✓"), style::dim(detail))
        }
        (Outcome::Failed(reason), Expect::Removed) => {
            tally.removed += 1;
            style::dim(&format!("–  {name}removed · {reason}"))
        }
        (Outcome::Failed(reason), Expect::Optional) => style::dim(&format!("–  {name}{reason}")),
        (Outcome::Failed(reason), Expect::Available) => {
            tally.problems += 1;
            format!("{}  {name}{}", style::red("✗"), style::red(reason))
        }
    };
    println!("  {line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_failures_produce_an_error_for_shell_automation() {
        let tally = Tally { available: 4, removed: 0, problems: 1 };
        assert!(tally.finish().unwrap_err().to_string().contains("1 required checks"));
        let optional_only = Tally { available: 0, removed: 2, problems: 0 };
        assert!(optional_only.finish().is_ok());
    }
}
