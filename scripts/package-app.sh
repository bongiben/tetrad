#!/usr/bin/env bash
# Build Tetrad.app for macOS and a zip archive.
#   scripts/package-app.sh            -> dist/Tetrad.app + dist/Tetrad-macOS-<arch>-<version>.zip
#   scripts/package-app.sh --install  -> also copy to ~/Applications/Tetrad.app and link ~/.local/bin/tetrad
#   --zip  (accepted for clarity; zip is always produced)
#   --no-build  (reuse target/release/tetrad)
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

INSTALL=0
BUILD=1
TARGET="${TETRAD_TARGET:-}"
for arg in "$@"; do
  case "$arg" in
    --install) INSTALL=1 ;;
    --zip) ;;
    --no-build) BUILD=0 ;;
    -h|--help)
      sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) echo "Unknown argument: $arg" >&2; exit 2 ;;
  esac
done

if [ "$(uname -s)" != "Darwin" ]; then
  echo "Tetrad.app packaging is macOS-only. On Linux/Windows run: cargo build --release" >&2
  exit 1
fi

if [ "$BUILD" = "1" ]; then
  if [ -n "$TARGET" ]; then
    cargo build --release --target "$TARGET"
  else
    cargo build --release
  fi
fi
if [ -n "$TARGET" ]; then
  BIN="$ROOT/target/$TARGET/release/tetrad"
else
  BIN="$ROOT/target/release/tetrad"
fi

VERSION="$(python3 - <<'PY'
import re
for line in open('Cargo.toml'):
    m = re.match(r'\s*version\s*=\s*"([^"]+)"', line)
    if m:
        print(m.group(1)); break
else:
    print('0.0.0')
PY
)"
if [ -n "${TETRAD_ARCH:-}" ]; then
  ARCH="$TETRAD_ARCH"
elif [ -n "$TARGET" ] && [[ "$TARGET" == *aarch64* ]]; then
  ARCH="arm64"
else
  ARCH="$(uname -m)"
fi
APP="$ROOT/dist/Tetrad.app"
ZIP="$ROOT/dist/Tetrad-macOS-${ARCH}-${VERSION}.zip"
ICON="$ROOT/assets/AppIcon.icns"
if [ ! -f "$ICON" ]; then
  python3 "$ROOT/scripts/make_icon.py" >/dev/null
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/bin"
cp "$BIN" "$APP/Contents/Resources/bin/tetrad"
cp "$ICON" "$APP/Contents/Resources/AppIcon.icns"

cat > "$APP/Contents/MacOS/Tetrad" <<'EOF'
#!/bin/bash
# Keep the server running in the background; every app launch just ensures the
# server is up and opens/reopens the browser at the local URL.
RES="$(cd "$(dirname "$0")/../Resources" && pwd)"
URL="http://127.0.0.1:3000"
if [ -n "${TETRAD_BIND:-}" ]; then
  BIND="$TETRAD_BIND"
elif [ "${TETRAD_LAN:-0}" = "1" ] || [ "${TETRAD_LAN:-0}" = "true" ]; then
  BIND="0.0.0.0:3000"
else
  BIND="127.0.0.1:3000"
fi
DATA="$HOME/Library/Application Support/Tetrad"
LOGDIR="$HOME/Library/Logs"
mkdir -p "$DATA" "$LOGDIR"
if ! curl -sf --max-time 1 "$URL/login" >/dev/null 2>&1; then
  nohup "$RES/bin/tetrad" --db "$DATA/tetrad.db" --bind "$BIND" --no-open >>"$LOGDIR/Tetrad.log" 2>&1 </dev/null &
  for _ in $(seq 1 60); do
    curl -sf --max-time 1 "$URL/login" >/dev/null 2>&1 && break
    sleep 0.1
  done
fi
open "$URL"
EOF
chmod +x "$APP/Contents/MacOS/Tetrad"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Tetrad</string>
  <key>CFBundleDisplayName</key><string>Tetrad</string>
  <key>CFBundleIdentifier</key><string>local.tetrad.rs</string>
  <key>CFBundleExecutable</key><string>Tetrad</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIconName</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

# Ad-hoc signature lets the bundle launch cleanly on Apple Silicon without a
# developer account. (Gatekeeper still warns on downloaded unsigned apps.)
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true
fi
xattr -cr "$APP" 2>/dev/null || true

mkdir -p "$ROOT/dist"
rm -f "$ZIP"
if command -v ditto >/dev/null 2>&1; then
  ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
else
  (cd "$ROOT/dist" && zip -qr "$(basename "$ZIP")" "Tetrad.app")
fi
echo "Built: $APP"
echo "Zip:   $ZIP"

if command -v /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister >/dev/null 2>&1; then
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$APP" >/dev/null 2>&1 || true
fi

if [ "$INSTALL" = "1" ]; then
  mkdir -p "$HOME/Applications" "$HOME/.local/bin"
  rm -rf "$HOME/Applications/Tetrad.app"
  cp -R "$APP" "$HOME/Applications/Tetrad.app"
  ln -sf "$BIN" "$HOME/.local/bin/tetrad"
  if command -v /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister >/dev/null 2>&1; then
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$HOME/Applications/Tetrad.app" >/dev/null 2>&1 || true
  fi
  echo "Installed: $HOME/Applications/Tetrad.app"
  echo "Command:   $HOME/.local/bin/tetrad"
fi
