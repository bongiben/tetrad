#!/usr/bin/env bash
# Run the Review Focus Playwright assertions against a temp DB server.
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo build -q
TMP_DIR="$(mktemp -d /tmp/fm-review-focus-XXXXXX)"
DB="$TMP_DIR/test.db"
PORT="${PORT:-4024}"
LOG="$TMP_DIR/server.log"
cleanup() {
  if [ -n "${PID:-}" ]; then kill "$PID" 2>/dev/null || true; fi
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT
target/debug/tetrad --db "$DB" --bind "127.0.0.1:$PORT" --no-open >"$LOG" 2>&1 &
PID=$!
for _ in $(seq 1 60); do
  curl -sf "http://127.0.0.1:$PORT/login" >/dev/null 2>&1 && break
  sleep 0.2
done
export DYLD_LIBRARY_PATH="${DYLD_LIBRARY_PATH:-/opt/homebrew/Cellar/llhttp/9.3.1/lib}"
BASE_URL="http://127.0.0.1:$PORT" node scripts/evals/review_focus.cjs
