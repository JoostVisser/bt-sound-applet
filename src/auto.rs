//! When call mode starts and ends by itself: it starts when an app opens the headphones' mic, and
//! ends once no app has used it for a while. Call mode started by hand is ended by hand.

use crate::sound::{Mode, Sound};
use std::time::{Duration, Instant};

/// How long the mic stays free before call mode ends. Apps can release it while muted, so this has
/// to outlast a muted stretch; until it ends, music has headset quality.
pub const LINGER: Duration = Duration::from_secs(120);

#[derive(Debug, Default)]
pub struct Auto {
    /// Call mode was on at the last look.
    in_call: bool,
    /// This started call mode, so it ends it too.
    started: bool,
    free_since: Option<Instant>,
    /// Call mode was ended while an app was recording: leave it off until that app is done.
    declined: bool,
    /// The headphones went away in call mode, which left headset mode saved as their profile.
    restore_music: bool,
}

impl Auto {
    /// The `bt-profile-toggle` command to run now, if any. Not to be asked while one is running.
    pub fn next(&mut self, sound: &Sound, enabled: bool, now: Instant) -> Option<&'static str> {
        let ended = self.in_call && !sound.call_mode;
        self.in_call = sound.call_mode;
        if !sound.connected {
            let restore_music = self.restore_music || self.in_call || ended;
            *self = Auto { restore_music, ..Default::default() };
            return sound.call_mode.then_some("release");
        }
        if sound.call_mode {
            self.restore_music = false;
            return self.end_when_free(sound, now);
        }

        let failed = self.started;
        self.started = false;
        self.free_since = None;
        self.declined = sound.recording() && (self.declined || ended || failed);
        if enabled && sound.recording() && !self.declined {
            self.started = true;
            return Some("call");
        }
        if self.restore_music && !sound.recording() && !sound.music_missing {
            self.restore_music = false;
            return (sound.mode() == Mode::Headset).then_some("music");
        }
        None
    }

    fn end_when_free(&mut self, sound: &Sound, now: Instant) -> Option<&'static str> {
        if !self.started || sound.recording() {
            self.free_since = None;
            return None;
        }
        let free_since = *self.free_since.get_or_insert(now);
        if now.duration_since(free_since) < LINGER {
            return None;
        }
        self.started = false;
        self.free_since = None;
        self.in_call = false;
        Some("music")
    }

    /// Call mode ends when the mic stays free, so `next` has to be asked again as time passes.
    pub fn waiting(&self) -> bool {
        self.free_since.is_some()
    }

    /// Call mode was started by this, not by hand.
    pub fn started(&self) -> bool {
        self.started
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(call_mode: bool, recording: bool) -> Sound {
        let profile = if call_mode { "headset-head-unit" } else { "a2dp-sink" };
        let recording_apps = if recording { vec!["Zen".to_string()] } else { vec![] };
        Sound { connected: true, call_mode, profile: profile.into(), recording_apps, ..Default::default() }
    }

    #[test]
    fn a_call_starts_and_ends_by_itself_and_survives_a_mute() {
        let (mut auto, start) = (Auto::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(auto.next(&sound(false, false), true, at(0)), None);
        assert_eq!(auto.next(&sound(false, true), true, at(1)), Some("call"));
        assert_eq!(auto.next(&sound(true, true), true, at(3)), None);
        assert_eq!(auto.next(&sound(true, false), true, at(10)), None);
        assert!(auto.waiting());
        assert_eq!(auto.next(&sound(true, false), true, at(100)), None);
        assert_eq!(auto.next(&sound(true, true), true, at(110)), None);
        assert!(!auto.waiting());
        assert_eq!(auto.next(&sound(true, false), true, at(200)), None);
        assert_eq!(auto.next(&sound(true, false), true, at(319)), None);
        assert_eq!(auto.next(&sound(true, false), true, at(320)), Some("music"));
        assert_eq!(auto.next(&sound(false, false), true, at(321)), None);
    }

    #[test]
    fn a_call_started_by_hand_stays_on() {
        let (mut auto, now) = (Auto::default(), Instant::now());
        assert_eq!(auto.next(&sound(true, false), true, now), None);
        assert_eq!(auto.next(&sound(true, false), true, now + LINGER * 10), None);
    }

    #[test]
    fn a_call_ended_by_hand_stays_off_until_the_app_is_done() {
        let (mut auto, now) = (Auto::default(), Instant::now());
        auto.next(&sound(true, true), true, now);
        assert_eq!(auto.next(&sound(false, true), true, now), None);
        assert_eq!(auto.next(&sound(false, true), true, now), None);
        assert_eq!(auto.next(&sound(false, false), true, now), None);
        assert_eq!(auto.next(&sound(false, true), true, now), Some("call"));
    }

    #[test]
    fn a_failed_start_is_not_tried_again_and_again() {
        let (mut auto, now) = (Auto::default(), Instant::now());
        assert_eq!(auto.next(&sound(false, true), true, now), Some("call"));
        assert_eq!(auto.next(&sound(false, true), true, now), None);
        assert_eq!(auto.next(&sound(false, true), true, now), None);
    }

    #[test]
    fn nothing_starts_when_turned_off() {
        let (mut auto, now) = (Auto::default(), Instant::now());
        assert_eq!(auto.next(&sound(false, true), false, now), None);
        assert_eq!(auto.next(&sound(false, true), true, now), Some("call"));
    }

    #[test]
    fn losing_the_headphones_in_a_call_closes_the_mic_and_brings_music_back() {
        let (mut auto, now) = (Auto::default(), Instant::now());
        auto.next(&sound(true, true), true, now);
        let gone = |call_mode| Sound { call_mode, ..Default::default() };
        assert_eq!(auto.next(&gone(true), true, now), Some("release"));
        assert_eq!(auto.next(&gone(false), true, now), None);

        let headset = Sound { profile: "headset-head-unit".into(), ..sound(false, false) };
        let connecting = Sound { music_missing: true, ..headset.clone() };
        assert_eq!(auto.next(&connecting, true, now), None);
        assert_eq!(auto.next(&headset, true, now), Some("music"));
        assert_eq!(auto.next(&headset, true, now), None);
    }
}
