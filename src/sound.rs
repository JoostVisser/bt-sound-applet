//! The headphones' state as `bt-profile-toggle status --json` prints it, running that script, and
//! waiting for a change.

use cosmic::iced::futures::{SinkExt, Stream};
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Disconnected,
    Music,
    /// Headset mode, held by call mode.
    Call,
    /// Headset mode without call mode: WirePlumber can leave it at any time.
    Headset,
    /// The music link is down, so only headset mode is available.
    MusicMissing,
    Off,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub connected: bool,
    pub call_mode: bool,
    pub device: String,
    pub profile: String,
    pub codec: String,
    pub music_missing: bool,
    /// Charge in percent, for headphones that report it.
    pub battery: Option<u8>,
    /// Apps using the headphones' mic, without call mode itself.
    pub recording_apps: Vec<String>,
}

impl Sound {
    pub fn mode(&self) -> Mode {
        match self.profile.as_str() {
            _ if !self.connected => Mode::Disconnected,
            _ if self.call_mode => Mode::Call,
            _ if self.music_missing => Mode::MusicMissing,
            profile if profile.starts_with("a2dp") => Mode::Music,
            profile if profile.starts_with("headset") => Mode::Headset,
            _ => Mode::Off,
        }
    }

    pub fn recording(&self) -> bool {
        !self.recording_apps.is_empty()
    }
}

/// Runs a switch (`music`, `call`, `toggle`, `release`), then reads the state it left. The error
/// is the script's own, which it also shows as a notification.
pub async fn switch(command: &'static str) -> (Option<Sound>, Option<String>) {
    let error = script(&[command]).await.err();
    match read().await {
        Ok(sound) => (Some(sound), error),
        Err(read_error) => (None, error.or(Some(read_error))),
    }
}

pub async fn read() -> Result<Sound, String> {
    let json = script(&["status", "--json"]).await?;
    serde_json::from_slice(&json).map_err(|e| format!("Couldn't read the sound state: {e}"))
}

async fn script(args: &[&str]) -> Result<Vec<u8>, String> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let output = Command::new(home.join(".local/bin/bt-profile-toggle"))
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Couldn't run bt-profile-toggle: {e}"))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if error.is_empty() { "bt-profile-toggle failed".into() } else { error })
}

/// An item each time a sound card, source or recording stream changes. Starts `pactl` again when it
/// stops, as it does when PipeWire restarts.
pub fn changes() -> impl Stream<Item = ()> {
    cosmic::iced::stream::channel(1, |mut output: cosmic::iced::futures::channel::mpsc::Sender<()>| async move {
        loop {
            let pactl = Command::new("pactl")
                .arg("subscribe")
                .env("LC_ALL", "C")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn();
            if let Ok(mut pactl) = pactl {
                // What changed while nothing was listening.
                let _ = output.send(()).await;
                let mut lines = BufReader::new(pactl.stdout.take().expect("stdout is piped")).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if matters(&line) {
                        let _ = output.send(()).await;
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    })
}

/// Whether a `pactl subscribe` line can change what is shown. Sinks and their streams don't: they
/// change with every volume step.
fn matters(line: &str) -> bool {
    [" on card #", " on source #", " on source-output #"].iter().any(|kind| line.contains(kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scripts_json_gives_the_mode() {
        let mode = |json: &str| serde_json::from_str::<Sound>(json).unwrap().mode();
        assert_eq!(mode(r#"{"connected":false,"call_mode":true,"profile":""}"#), Mode::Disconnected);
        assert_eq!(mode(r#"{"connected":true,"profile":"a2dp-sink-sbc_xq"}"#), Mode::Music);
        assert_eq!(mode(r#"{"connected":true,"profile":"headset-head-unit"}"#), Mode::Headset);
        assert_eq!(mode(r#"{"connected":true,"profile":"headset-head-unit","call_mode":true}"#), Mode::Call);
        assert_eq!(mode(r#"{"connected":true,"profile":"headset-head-unit","music_missing":true}"#), Mode::MusicMissing);
        assert_eq!(mode(r#"{"connected":true,"profile":"off"}"#), Mode::Off);
    }

    #[test]
    fn the_battery_is_optional() {
        let battery = |json: &str| serde_json::from_str::<Sound>(json).unwrap().battery;
        assert_eq!(battery(r#"{"connected":true,"battery":80}"#), Some(80));
        assert_eq!(battery(r#"{"connected":true,"battery":null}"#), None);
        assert_eq!(battery(r#"{"connected":true}"#), None);
    }

    #[test]
    fn volume_changes_are_ignored() {
        assert!(matters("Event 'change' on card #1434"));
        assert!(matters("Event 'new' on source-output #1700"));
        assert!(!matters("Event 'change' on sink #1572"));
        assert!(!matters("Event 'change' on sink-input #1556"));
        assert!(!matters("Event 'new' on client #1800"));
    }
}
