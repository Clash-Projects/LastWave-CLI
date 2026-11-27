//! Requested processing is separate from observations at mpv's audio API boundary.
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Mpv;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Processing {
    pub volume: f64,
    pub speed: f64,
    pub normalize: bool,
    pub skip_silence: bool,
    pub eq: Vec<EqBand>,
    pub bit_perfect: bool,
    pub device: Option<String>,
}

impl Default for Processing {
    fn default() -> Self {
        Self {
            volume: 100.0,
            speed: 1.0,
            normalize: false,
            skip_silence: false,
            eq: Vec::new(),
            bit_perfect: false,
            device: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EqBand {
    pub frequency: f64,
    pub gain: f64,
    pub q: f64,
}

impl Processing {
    pub fn arguments(&self) -> Result<Vec<String>> {
        if !self.volume.is_finite()
            || !(0.0..=100.0).contains(&self.volume)
            || !self.speed.is_finite()
            || !(0.25..=4.0).contains(&self.speed)
        {
            bail!("Volume must be 0–100 and speed must be 0.25–4, both finite");
        }
        if self.eq.len() > 16 {
            bail!("At most 16 EQ bands are supported");
        }
        for band in &self.eq {
            if !band.frequency.is_finite()
                || !(20.0..=20_000.0).contains(&band.frequency)
                || !band.gain.is_finite()
                || !(-24.0..=24.0).contains(&band.gain)
                || !band.q.is_finite()
                || !(0.1..=20.0).contains(&band.q)
            {
                bail!("EQ requires finite frequency 20–20000 Hz, gain -24–24 dB and Q 0.1–20");
            }
        }
        let mut args = vec![
            format!("--volume={}", self.volume),
            format!("--speed={}", self.speed),
            "--audio-fallback-to-null=no".into(),
        ];
        if let Some(device) = &self.device {
            if device.is_empty() || device.contains(['\n', '\r', '\0']) {
                bail!("Invalid output device");
            }
            args.push(format!("--audio-device={device}"));
        }
        if self.bit_perfect {
            if self.volume != 100.0 || self.speed != 1.0 || self.normalize || self.skip_silence || !self.eq.is_empty() {
                bail!("Bit-perfect mode requires volume 100, speed 1 and no EQ, normalization or silence skipping");
            }
            let direct = self.device.as_deref().is_some_and(|d| {
                if cfg!(windows) {
                    d.starts_with("wasapi/")
                } else if cfg!(target_os = "macos") {
                    d.starts_with("coreaudio/")
                } else {
                    d.starts_with("alsa/hw:")
                }
            });
            if !direct {
                bail!("Select an explicit WASAPI, CoreAudio or ALSA hw device for bit-perfect mode");
            }
            args.extend(
                [
                    "--audio-exclusive=yes",
                    "--audio-samplerate=0",
                    "--audio-format=auto",
                    "--audio-channels=auto",
                    "--af=",
                    "--replaygain=no",
                    "--audio-pitch-correction=no",
                    "--gapless-audio=no",
                ]
                .map(str::to_owned),
            );
        } else {
            let mut filters: Vec<String> =
                self.eq.iter().map(|b| format!("equalizer=f={}:t=q:w={}:g={}", b.frequency, b.q, b.gain)).collect();
            if self.normalize {
                filters.push("loudnorm=I=-14:TP=-1.5:LRA=11".into());
            }
            if self.skip_silence {
                filters.push("silenceremove=start_periods=1:start_threshold=-50dB:stop_periods=-1:stop_duration=0.5:stop_threshold=-50dB".into());
            }
            if !filters.is_empty() {
                args.push(format!("--af=lavfi=[{}]", filters.join(",")));
            }
        }
        Ok(args)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcmFormat {
    pub sample_format: Option<String>,
    pub sample_rate: Option<u64>,
    pub channels: Option<u64>,
    /// Storage width of the observed PCM format, not the source's valid bit depth.
    pub storage_bits: Option<u8>,
}

impl PcmFormat {
    fn from_value(value: &Value) -> Self {
        let format = value["format"].as_str().map(str::to_owned);
        let storage_bits = format.as_deref().and_then(|f| match f.trim_end_matches('p') {
            "u8" => Some(8),
            "s16" => Some(16),
            "s32" | "float" => Some(32),
            "s64" | "double" => Some(64),
            _ => None,
        });
        Self {
            sample_format: format,
            sample_rate: value["samplerate"].as_u64().filter(|n| *n > 0),
            channels: value["channel-count"].as_u64().filter(|n| *n > 0),
            storage_bits,
        }
    }
    fn known(&self) -> bool {
        self.sample_format.is_some()
            && self.sample_rate.is_some()
            && self.channels.is_some()
            && self.storage_bits.is_some()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Telemetry {
    pub codec: Option<String>,
    pub bitrate: Option<f64>,
    pub source: PcmFormat,
    pub output: PcmFormat,
    pub backend: Option<String>,
    pub device: Option<String>,
    pub volume: Option<f64>,
    pub speed: Option<f64>,
    pub filters: Value,
    pub exclusive_requested: bool,
    pub format_matches: bool,
    /// mpv reports the audio API format; hardware precision/exclusive state is not attested.
    pub bit_perfect_verified: bool,
}

impl Mpv {
    pub async fn telemetry(&mut self) -> Telemetry {
        let source = PcmFormat::from_value(&self.get("audio-params").await.unwrap_or(Value::Null));
        let output = PcmFormat::from_value(&self.get("audio-out-params").await.unwrap_or(Value::Null));
        let tracks = self.get("track-list").await.unwrap_or(Value::Null);
        let codec = tracks
            .as_array()
            .and_then(|t| t.iter().find(|t| t["type"] == "audio" && t["selected"] == true))
            .and_then(|t| t["codec"].as_str())
            .map(str::to_owned);
        let bitrate =
            self.get("audio-bitrate").await.ok().and_then(|v| v.as_f64()).filter(|n| n.is_finite() && *n > 0.0);
        let backend = self.get("current-ao").await.ok().and_then(|v| v.as_str().map(str::to_owned));
        let device = self.get("audio-device").await.ok().and_then(|v| v.as_str().map(str::to_owned));
        let volume = self.get("volume").await.ok().and_then(|v| v.as_f64());
        let speed = self.get("speed").await.ok().and_then(|v| v.as_f64());
        let filters = self.get("af").await.unwrap_or(Value::Null);
        let exclusive_requested = self.get("audio-exclusive").await.ok().and_then(|v| v.as_bool()).unwrap_or(false);
        let format_matches = source.known() && output.known() && source == output;
        Telemetry {
            codec,
            bitrate,
            source,
            output,
            backend,
            device,
            volume,
            speed,
            filters,
            exclusive_requested,
            format_matches,
            bit_perfect_verified: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_processing_in_direct_mode_and_non_finite_values() {
        let device = if cfg!(windows) {
            "wasapi/device"
        } else if cfg!(target_os = "macos") {
            "coreaudio/device"
        } else {
            "alsa/hw:0,0"
        };
        let clean = Processing { bit_perfect: true, device: Some(device.into()), ..Processing::default() };
        assert!(clean.arguments().unwrap().contains(&"--audio-exclusive=yes".into()));
        for bad in [
            Processing { volume: 99.0, ..clean.clone() },
            Processing { normalize: true, ..clean.clone() },
            Processing { skip_silence: true, ..clean.clone() },
            Processing { speed: 1.01, ..clean.clone() },
            Processing { device: None, ..clean.clone() },
            Processing { eq: vec![EqBand { frequency: 1000.0, gain: 1.0, q: 1.0 }], ..clean },
        ] {
            assert!(bad.arguments().is_err());
        }
        assert!(Processing { speed: f64::NAN, ..Processing::default() }.arguments().is_err());
        assert!(
            Processing { eq: vec![EqBand { frequency: 1000.0, gain: f64::INFINITY, q: 1.0 }], ..Processing::default() }
                .arguments()
                .is_err()
        );
    }
    #[test]
    fn missing_pcm_metadata_stays_unknown() {
        let unknown = PcmFormat::from_value(&Value::Null);
        assert!(!unknown.known());
        assert_eq!(unknown.storage_bits, None);
        let pcm = PcmFormat::from_value(&serde_json::json!({"format":"s32p","samplerate":192000,"channel-count":2}));
        assert!(pcm.known());
        assert_eq!(pcm.storage_bits, Some(32));
    }
}
