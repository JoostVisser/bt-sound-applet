# Bluetooth Sound

A COSMIC panel applet that shows and switches the sound mode of Bluetooth headphones: music (A2DP)
or call mode (HFP, with mic). All switching is done by `bin/bt-profile-toggle`, which a keyboard
shortcut can run too.

- `just install` builds and installs both. Add "Bluetooth Sound" in COSMIC Settings › Desktop ›
  Panel › Applets.
- `just check` runs the tests and the linter.

## What it works around

**WirePlumber bug [#1002](https://gitlab.freedesktop.org/pipewire/wireplumber/-/issues/1002), fixed
in 0.5.18.** When an app opens the mic, WirePlumber switches to headset mode, but about every other
time it puts the saved A2DP profile back within half a second, while the app is still recording.
Fedora 43 has 0.5.14; Fedora 45 has 0.5.19 (`rpm -q wireplumber`).

**No fix known:**

- The A2DP link can be missing while the headset link is up, after a console switch or a bad
  connect. The script connects it again.
- WirePlumber goes back to music when no app records, so also when a call app releases the mic while
  muted. Call mode holds the mic open.

## After upgrading to WirePlumber 0.5.18 or later

1. Turn off "Start call mode when an app uses the mic" in the applet, and make a call with a few
   mutes. [#1035](https://gitlab.freedesktop.org/pipewire/wireplumber/-/issues/1035) reports other
   switching problems on 0.5.17 and 0.5.18; if switching is worse, turn it back on and stop here.
2. If the headphones leave headset mode while muted, raise WirePlumber's
   `bluetooth.autoswitch-restore-timeout` (milliseconds; check its name and default with
   `wpctl settings`).
3. When calls work without automatic call mode, remove it: `src/auto.rs`, its setting and toggle in
   `src/app.rs`, and the script's `release` command.
4. If call mode by hand stays, `start_call` no longer has to save the headset profile: opening the
   mic switches by itself, and a saved headset profile is what the headphones start in when they
   reconnect.

Keep the part that restores the A2DP link (`ensure_profile`), and the applet's display and switch.
