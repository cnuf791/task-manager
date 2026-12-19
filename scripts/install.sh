#!/usr/bin/env bash
# Build (if needed) and install Task Manager for the current user.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ ! -x target/release/task-manager ]; then
  echo "Building release binary (this can take a few minutes the first time)…"
  cargo build --release
fi

BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"

install -Dm755 target/release/task-manager "$BIN_DIR/task-manager"
install -Dm644 assets/task-manager.svg "$ICON_DIR/task-manager.svg"
mkdir -p "$APP_DIR"
sed "s|@EXEC@|$BIN_DIR/task-manager|g" assets/task-manager.desktop.in > "$APP_DIR/task-manager.desktop"
chmod 644 "$APP_DIR/task-manager.desktop"

# Per-process network monitoring needs CAP_NET_RAW so NetHogs can open a
# packet socket without running the whole app as root. Granting it here
# makes the Network column work for the normal user; if setcap is missing
# or we lack sudo, the app still works and just shows "—" there.
if command -v nethogs >/dev/null 2>&1; then
  if command -v setcap >/dev/null 2>&1; then
    if sudo setcap cap_net_raw+ep "$BIN_DIR/task-manager" 2>/dev/null; then
      echo "Granted CAP_NET_RAW to task-manager (per-process network enabled)."
    else
      echo "Note: could not set CAP_NET_RAW (need sudo). Per-process network will show '—'."
      echo "      To enable it later, run: sudo setcap cap_net_raw+ep \"$BIN_DIR/task-manager\""
    fi
  else
    echo "Note: 'setcap' not found (install libcap2-bin). Per-process network will show '—'."
  fi
else
  echo "Note: 'nethogs' not installed. Per-process network will show '—'."
  echo "      Install it with your package manager (e.g. sudo apt install nethogs)."
fi

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$APP_DIR" || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f "$HOME/.local/share/icons/hicolor" || true

echo "Installed:"
echo "  binary:   $BIN_DIR/task-manager"
echo "  launcher: $APP_DIR/task-manager.desktop"
echo "Launch it from your app grid, or run: $BIN_DIR/task-manager"
