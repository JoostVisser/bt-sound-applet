# List the recipes
default:
    @just --list

build:
    cargo build --release

# Run the tests and the linter; warnings fail
check:
    bash -n bin/bt-profile-toggle
    cargo test --release
    cargo clippy --release --all-targets -- -D warnings

# Install the applet and its script; add "Bluetooth Sound" in COSMIC Settings › Desktop › Panel › Applets
install: build
    install -Dm755 bin/bt-profile-toggle ~/.local/bin/bt-profile-toggle
    install -Dm755 target/release/bt-sound-applet ~/.local/bin/bt-sound-applet
    install -Dm644 resources/io.github.joostvisser.BluetoothSound.desktop ~/.local/share/applications/io.github.joostvisser.BluetoothSound.desktop
    # The panel doesn't restart a stopped applet: take it out of the panel config and put it back.
    pkill -x bt-sound-applet || true
    p=~/.config/cosmic/com.system76.CosmicPanel.Panel/v1/plugins_wings; \
      if grep -q '"io.github.joostvisser.BluetoothSound",' "$p"; then \
        saved="$(mktemp)"; cp "$p" "$saved"; grep -v '"io.github.joostvisser.BluetoothSound",' "$saved" > "$p"; \
        sleep 2; cat "$saved" > "$p"; rm "$saved"; fi
