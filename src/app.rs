//! The panel applet: an icon for the sound mode; its popup explains the mode, switches it and turns
//! automatic call mode on or off.

use crate::auto::{self, Auto};
use crate::sound::{self, Mode, Sound};
use cosmic::app::{Core, Task as Command};
use cosmic::applet::padded_control;
use cosmic::cosmic_config::{Config, ConfigGet, ConfigSet};
use cosmic::iced::widget::mouse_area;
use cosmic::iced::window::Id;
use cosmic::iced::{Alignment, Length, Rectangle, Subscription};
use cosmic::surface::action::{app_popup, destroy_popup};
use cosmic::widget::{divider, icon, text, toggler, Column, Row};
use cosmic::Element;
use std::time::{Duration, Instant};

const APP_ID: &str = "io.github.joostvisser.BluetoothSound";
const AUTO_CALL: &str = "auto_call";
/// A switch makes a burst of changes; they are read once, after this.
const SETTLE: Duration = Duration::from_millis(300);
/// How often the battery is read; `pactl` doesn't tell when it changes.
const BATTERY: Duration = Duration::from_secs(60);

pub struct Applet {
    core: Core,
    popup: Option<Id>,
    config: Option<Config>,
    auto_call: bool,
    auto: Auto,
    sound: Sound,
    /// Why the last switch failed, kept until the next one.
    error: Option<String>,
    read_error: Option<String>,
    /// A read or switch is running; a change meanwhile is read after it.
    busy: bool,
    changed: bool,
}

#[derive(Clone, Debug)]
pub enum Message {
    Changed,
    Read(Result<Sound, String>),
    /// Runs `bt-profile-toggle <command>`.
    Switch(&'static str),
    Switched((Option<Sound>, Option<String>)),
    AutoCall(bool),
    Tick,
    PopupClosed(Id),
    Surface(cosmic::surface::Action<Message>),
}

impl cosmic::Application for Applet {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: ()) -> (Self, Command<Message>) {
        let config = Config::new(APP_ID, 1).ok();
        let auto_call = config.as_ref().and_then(|c| c.get(AUTO_CALL).ok()).unwrap_or(true);
        let applet = Applet {
            core,
            popup: None,
            config,
            auto_call,
            auto: Auto::default(),
            sound: Sound::default(),
            error: None,
            read_error: None,
            busy: false,
            changed: false,
        };
        // The first read comes from the subscription, once it listens.
        (applet, Command::none())
    }

    fn on_close_requested(&self, id: Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    fn subscription(&self) -> Subscription<Message> {
        let battery = cosmic::iced::time::every(BATTERY).map(|_| Message::Changed);
        let changes = Subscription::batch([Subscription::run(sound::changes).map(|()| Message::Changed), battery]);
        if !self.auto.waiting() {
            return changes;
        }
        let ticks = cosmic::iced::time::every(Duration::from_secs(5)).map(|_| Message::Tick);
        Subscription::batch([changes, ticks])
    }

    fn update(&mut self, message: Message) -> Command<Message> {
        match message {
            Message::Changed => return self.read(),
            Message::Read(result) => {
                self.read_error = None;
                match result {
                    Ok(sound) => self.sound = sound,
                    Err(error) => self.read_error = Some(error),
                }
                return self.done();
            }
            Message::Switch(command) => return self.switch(command),
            Message::Switched((sound, error)) => {
                if let Some(sound) = sound {
                    self.sound = sound;
                }
                self.error = error;
                return self.done();
            }
            Message::AutoCall(on) => {
                self.auto_call = on;
                if let Some(config) = &self.config {
                    if let Err(error) = config.set(AUTO_CALL, on) {
                        self.error = Some(format!("Couldn't save the setting: {error}"));
                    }
                }
                return self.follow_calls();
            }
            Message::Tick => return self.follow_calls(),
            Message::PopupClosed(id) => {
                if self.popup == Some(id) {
                    self.popup = None;
                }
            }
            Message::Surface(action) => return cosmic::task::message(cosmic::Action::Surface(action)),
        }
        Command::none()
    }

    fn view(&self) -> Element<'_, Message> {
        self.panel_view()
    }

    fn view_window(&self, _id: Id) -> Element<'_, Message> {
        self.popup_view()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

impl Applet {
    fn read(&mut self) -> Command<Message> {
        if self.busy {
            self.changed = true;
            return Command::none();
        }
        self.busy = true;
        let read = async {
            tokio::time::sleep(SETTLE).await;
            sound::read().await
        };
        Command::perform(read, |result| cosmic::Action::App(Message::Read(result)))
    }

    /// Runs a switch, also during a read: the script waits for another switch itself.
    fn switch(&mut self, command: &'static str) -> Command<Message> {
        self.busy = true;
        self.error = None;
        Command::perform(sound::switch(command), |result| cosmic::Action::App(Message::Switched(result)))
    }

    /// A read or switch finished: reads again if something changed meanwhile, else acts on it.
    fn done(&mut self) -> Command<Message> {
        self.busy = false;
        if std::mem::take(&mut self.changed) {
            return self.read();
        }
        self.follow_calls()
    }

    fn follow_calls(&mut self) -> Command<Message> {
        if self.busy {
            return Command::none();
        }
        match self.auto.next(&self.sound, self.auto_call, Instant::now()) {
            Some(command) => self.switch(command),
            None => Command::none(),
        }
    }

    /// The panel button: a click opens or closes the popup, a middle click switches.
    fn panel_view(&self) -> Element<'_, Message> {
        let have_popup = self.popup;
        let button = self
            .core
            .applet
            .icon_button(mode_icon(self.sound.mode()))
            .on_press_with_rectangle(move |offset, bounds| toggle_popup(have_popup, offset, bounds));
        self.core.applet.autosize_window(mouse_area(button).on_middle_press(Message::Switch("toggle"))).into()
    }

    fn popup_view(&self) -> Element<'_, Message> {
        let mode = self.sound.mode();
        let connected = mode != Mode::Disconnected;
        let name = if connected { self.sound.device.as_str() } else { "Bluetooth sound" };
        let mut title = Row::new().spacing(4).align_y(Alignment::Center).push(text::heading(name).width(Length::Fill));
        if let Some(percent) = self.sound.battery.filter(|_| connected) {
            title = title
                .push(icon::from_name(battery_icon(percent)).size(16).symbolic(true).icon())
                .push(text::caption(format!("{percent}%")));
        }
        let header = Column::new().spacing(2).push(title).push(text::caption(self.explanation()));
        let mut content = Column::new().padding([8, 0]).push(padded_control(header));
        if let Some(error) = self.error.as_ref().or(self.read_error.as_ref()) {
            content = content.push(padded_control(text::caption(error.as_str())));
        }
        content = content.push(separator());
        if connected {
            content = content
                .push(mode_row(Mode::Music, "Music", mode == Mode::Music, "music"))
                .push(mode_row(Mode::Call, "Call mode, with mic", mode == Mode::Call, "call"))
                .push(separator());
        }
        let auto = toggler(self.auto_call)
            .label("Start call mode when an app uses the mic".to_string())
            .width(Length::Fill)
            .on_toggle(Message::AutoCall);
        content.push(padded_control(auto)).into()
    }

    /// What the mode means, in a line or two.
    fn explanation(&self) -> String {
        let codec = |label: &str| match self.sound.codec.as_str() {
            "" => label.to_string(),
            codec => format!("{label} · {codec}"),
        };
        match self.sound.mode() {
            Mode::Disconnected => "No headphones connected".into(),
            Mode::Music => codec("Music"),
            Mode::Call => {
                let users = match self.sound.recording_apps.as_slice() {
                    [] if self.auto.started() => format!("Ends {} min after the last app used the mic", auto::LINGER.as_secs() / 60),
                    [] => "On until you switch to music".into(),
                    apps => format!("Mic used by {}", apps.join(", ")),
                };
                format!("{}\n{users}", codec("Call mode"))
            }
            Mode::Headset => format!("{}\nNot held: it can switch back during a call", codec("Headset")),
            Mode::MusicMissing => "The music link is down, so sound has headset quality.\nChoose Music to restore it.".into(),
            Mode::Off => "Sound is off for these headphones".into(),
        }
    }
}

fn toggle_popup(have_popup: Option<Id>, offset: cosmic::iced::Vector, bounds: Rectangle) -> Message {
    if let Some(id) = have_popup {
        return Message::Surface(destroy_popup(id));
    }
    Message::Surface(app_popup::<Applet>(
        |_| Default::default(),
        move |state: &mut Applet| {
            let id = Id::unique();
            state.popup = Some(id);
            let mut settings = state.core.applet.get_popup_settings(state.core.main_window_id().unwrap(), id, None, None, None);
            settings.positioner.anchor_rect = Rectangle {
                x: (bounds.x - offset.x) as i32,
                y: (bounds.y - offset.y) as i32,
                width: bounds.width as i32,
                height: bounds.height as i32,
            };
            settings
        },
        Some(Box::new(|state: &Applet| Element::from(state.core.applet.popup_container(state.popup_view())).map(cosmic::Action::App))),
    ))
}

/// A mode to choose, with a tick when it is on.
fn mode_row<'a>(mode: Mode, label: &'a str, active: bool, command: &'static str) -> Element<'a, Message> {
    let symbol = |name| icon::from_name(name).size(16).symbolic(true).icon();
    let mut row = Row::new().spacing(8).align_y(Alignment::Center).push(symbol(mode_icon(mode))).push(text::body(label).width(Length::Fill));
    if active {
        row = row.push(symbol("object-select-symbolic"));
    }
    cosmic::applet::menu_button(row).on_press(Message::Switch(command)).into()
}

fn mode_icon(mode: Mode) -> &'static str {
    match mode {
        Mode::Disconnected | Mode::Off => "bluetooth-disabled-symbolic",
        Mode::Music => "audio-headphones-symbolic",
        Mode::Call | Mode::Headset => "audio-headset-symbolic",
        Mode::MusicMissing => "dialog-warning-symbolic",
    }
}

/// COSMIC has a battery icon for every 10%.
fn battery_icon(percent: u8) -> String {
    format!("battery-level-{}-symbolic", percent.min(100) / 10 * 10)
}

fn separator<'a>() -> Element<'a, Message> {
    padded_control(divider::horizontal::default()).padding([4, 12]).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battery_icon_is_the_level_below() {
        assert_eq!(battery_icon(100), "battery-level-100-symbolic");
        assert_eq!(battery_icon(89), "battery-level-80-symbolic");
        assert_eq!(battery_icon(4), "battery-level-0-symbolic");
        assert_eq!(battery_icon(255), "battery-level-100-symbolic");
    }
}
