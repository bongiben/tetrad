#!/usr/bin/env bash
# Headless Chrome DOM smoke check for the main views (macOS, local only).
set -euo pipefail
cd "$(dirname "$0")/.."

BIN="${1:-target/debug/tetrad}"
CHROME="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
if [ ! -x "$BIN" ]; then
  cargo build -q
  BIN="target/debug/tetrad"
fi
if [ ! -x "$CHROME" ]; then
  echo "Chrome not found; set CHROME=/path/to/chrome" >&2
  exit 1
fi

PORT="${PORT:-3990}"
DB="$(mktemp -u /tmp/fm-dom-XXXXXX.db)"
PROFILE="$(mktemp -d /tmp/fm-dom-profile-XXXXXX)"
"$BIN" --db "$DB" --bind "127.0.0.1:$PORT" --no-open >/tmp/fm-dom-server.log 2>&1 &
PID=$!
cleanup() {
  kill "$PID" 2>/dev/null || true
  rm -f "$DB" /tmp/fm-dom-server.log /tmp/fm-dom-*.html
  rm -rf "$PROFILE"
}
trap cleanup EXIT

for _ in $(seq 1 50); do
  curl -sf "http://127.0.0.1:$PORT/api/tasks" >/dev/null 2>&1 && break
  sleep 0.1
done

TODAY=$(date +%F)
SMOKE_ID=$(curl -s -X POST "http://127.0.0.1:$PORT/api/tasks" \
  -H 'Content-Type: application/json' \
  -H 'X-Requested-With: tetrad' \
  -d "{\"title\":\"DOM smoke task\",\"due_date\":\"$TODAY\",\"is_important\":true,\"is_urgent\":false}" \
  | python3 -c "import sys,json; print(json.load(sys.stdin)['id'])")
curl -s -X POST "http://127.0.0.1:$PORT/api/tasks/$SMOKE_ID/subtasks" \
  -H 'Content-Type: application/json' \
  -H 'X-Requested-With: tetrad' \
  -d '{"title":"Smoke step"}' >/dev/null
curl -s -X POST "http://127.0.0.1:$PORT/api/tasks" \
  -H 'Content-Type: application/json' \
  -H 'X-Requested-With: tetrad' \
  -d '{"title":"DOM inbox capture","is_inbox":true}' >/dev/null

for view in today matrix work calendar review; do
  "$CHROME" --headless=new --disable-gpu --no-sandbox \
    --user-data-dir="$PROFILE/$view" --virtual-time-budget=5000 \
    --dump-dom "http://127.0.0.1:$PORT/#$view" > "/tmp/fm-dom-$view.html" 2>/dev/null
done

python3 - <<'EOF'
checks = {
  "today": ["capture-input", "today-committed", "today-inbox", "today-due", "today-pull", "DOM inbox capture", "today-audit-link"],
  "matrix": ["undo-btn", "settings-btn", "settings-dialog", "settings-phone-title", "joplin-url", "context-bar", "matrix-next", "mobile-nav", "complete-time-totals", "DOM smoke task", "card-steps", "Smoke step"],
  "work": ["Start timer", "Up next", "work-layout", "outcome-chips", "work-head", "work-subtasks-box", "work-time-totals"],
  "calendar": ["cal-layout", "cal-day", "DOM smoke task"],
  "review": ["Weekly notes", "weekly-notes", "weekly-steps", "Quadrant audit", "review-audit-count", "Weekly insights", "review-insights-body", "review-audit-summary", "Uncategorised", "Recent time entries", "Time this week", "Usage this week", "Status patterns this week", "Status notes / paused"],
}
failed = False
for view, needles in checks.items():
    html = open(f"/tmp/fm-dom-{view}.html").read()
    missing = [n for n in needles if n not in html]
    if missing:
        failed = True
        print(f"FAIL {view}: missing {missing}")
    else:
        print(f"OK   {view} ({len(needles)} checks)")
matrix_html = open("/tmp/fm-dom-matrix.html").read()
review_html = open("/tmp/fm-dom-review.html").read()
if 'class="context-bar hidden"' in matrix_html:
    failed = True
    print("FAIL matrix: context-bar should be visible")
if 'class="context-bar hidden"' not in review_html:
    failed = True
    print("FAIL review: context-bar should be hidden")
if 'id="matrix-next" class="matrix-next hidden"' in matrix_html:
    failed = True
    print("FAIL matrix: matrix-next should be visible when tasks exist")
css = open("src/static/style.css").read()
for needle in ["min-width: 1200px", ".cal-layout", ".mobile-nav"]:
    if needle not in css:
        failed = True
        print(f"FAIL css: missing {needle}")
if failed:
    raise SystemExit(1)
print("DOM smoke passed")
EOF
