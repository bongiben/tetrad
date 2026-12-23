#!/usr/bin/env bash
# Compatibility wrapper: builds Tetrad.app via scripts/package-app.sh.
# Pass --install to copy to ~/Applications/Tetrad.app and link ~/.local/bin/tetrad.
set -euo pipefail
exec "$(cd "$(dirname "$0")" && pwd)/package-app.sh" "$@"
