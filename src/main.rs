//! COSMIC panel applet for the sound mode of Bluetooth headphones: music (A2DP) or call mode (HFP,
//! with mic). All switching is done by `bin/bt-profile-toggle`, which the keyboard shortcut runs too.

mod app;
mod auto;
mod sound;

fn main() -> cosmic::iced::Result {
    cosmic::applet::run::<app::Applet>(())
}
