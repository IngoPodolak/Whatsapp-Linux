#!/bin/sh
# Baut WhatsApp für Linux (z. B. RaidPool OS): den Installer und die WhatsApp-App, und startet den Installer.
# Voraussetzung: Rust (https://rustup.rs) und diese Bibliotheken:
#   Debian/Ubuntu: sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev \
#                  libxkbcommon-dev libgl1-mesa-dev libwayland-dev libx11-dev libxdo-dev
#   Fedora:        sudo dnf install gcc pkgconf-pkg-config gtk3-devel webkit2gtk4.1-devel libsoup3-devel libxkbcommon-devel mesa-libGL-devel
#   Arch:          sudo pacman -S base-devel gtk3 webkit2gtk-4.1 libsoup3 libxkbcommon mesa
set -e
cd "$(dirname "$0")"
cargo build --release
echo "Fertig: target/release/whatsapp-installer und target/release/whatsapp"
./target/release/whatsapp-installer
