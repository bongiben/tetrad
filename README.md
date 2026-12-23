# Tetrad

Tetrad is a task manager built around a four-quadrant priority matrix. It runs
as a local web app: a small Rust server stores everything in a local SQLite
database and you use the interface in your browser. It works on macOS, Linux
and Windows.

![Tetrad Matrix](docs/screenshots/matrix.png)

## Screenshots

| Work | Today |
|---|---|
| ![Work view](docs/screenshots/work.png) | ![Today view](docs/screenshots/today.png) |

| Review reports | Mobile Matrix |
|---|---|
| ![Review reports](docs/screenshots/review.png) | ![Mobile Matrix](docs/screenshots/matrix-mobile.png) |

## Download and run

Download the latest release from
**[github.com/bongiben/tetrad/releases/latest](https://github.com/bongiben/tetrad/releases/latest)**.

| System | Asset | Run |
|---|---|---|
| macOS Apple Silicon | `Tetrad-macOS-arm64-<version>.zip` | Unzip, drag `Tetrad.app` to `~/Applications`, open it |
| macOS Intel | `Tetrad-macOS-x86_64-<version>.zip` | Same |
| Linux x86_64 | `Tetrad-linux-x86_64-<version>.tar.gz` | `tar -xzf Tetrad-linux-x86_64-*.tar.gz && ./tetrad` |
| Windows x86_64 | `Tetrad-windows-x86_64-<version>.zip` | Unzip and run `tetrad.exe` |

Tetrad opens `http://127.0.0.1:3000` in your browser. The macOS app is ad-hoc
signed, not notarized: on first launch, right-click **Tetrad → Open** if
Gatekeeper warns.

The Mac app keeps the server running in the background after you close the
browser tab. Clicking **Tetrad** again reopens the page. Its database is at
`~/Library/Application Support/Tetrad/tetrad.db` and the log is
`~/Library/Logs/Tetrad.log`.

## Run from source

Requires stable [Rust](https://rustup.rs).

```sh
git clone https://github.com/bongiben/tetrad.git
cd tetrad
cargo run --release
```

Data is stored in `./tetrad.db` by default (`--db PATH` changes it). To build
and install the Mac app from source:

```sh
scripts/package-app.sh --install   # builds dist/Tetrad.app and a zip, installs ~/Applications/Tetrad.app
```

`scripts/package-app.sh` without `--install` builds `dist/Tetrad.app` and
`dist/Tetrad-macOS-<arch>-<version>.zip`. It does not touch `/Applications`.

### Docker

The `Dockerfile` installs the published Linux x86_64 release archive into a
non-root Debian image. On Apple Silicon, build and run with `--platform linux/amd64`.

```sh
docker build --platform linux/amd64 --build-arg VERSION=0.2.6 -t tetrad .
docker run --rm --platform linux/amd64 \
  -p 127.0.0.1:8787:3000 \
  -e TETRAD_AUTH_TOKEN=choose-a-long-token \
  -v tetrad-data:/data \
  --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges:true \
  tetrad
```

Open `http://127.0.0.1:8787` and enter the token you chose.

## Phone and LAN access

LAN access is off by default. The server and Mac app bind `127.0.0.1` only
until you opt in:

```sh
cargo run --release -- --lan                # binds 0.0.0.0:3000
# or: cargo run --release -- --bind 0.0.0.0:3000
```

For the Mac app, launch with `TETRAD_LAN=1`. If you use a custom bind address,
set `TETRAD_BIND` (for example `TETRAD_BIND=0.0.0.0:3000`).

Once LAN access is on:

1. Open **Settings → Phone / LAN pairing** on the Mac.
2. Scan the QR code with the phone camera. It contains a one-time pairing code
   valid for 5 minutes and signs the phone in automatically.
3. Or open `http://<computer-lan-ip>:3000` on the phone and enter the access
   token shown in the terminal or saved at `~/.config/tetrad/auth-token`.

Desktop requests from `127.0.0.1` do not need a login. LAN requests require a
session or token. LAN traffic is plain HTTP unless you put an HTTPS reverse
proxy or Tailscale in front; cookies and tokens are not encrypted on an
untrusted Wi-Fi network.

## Features

- **Matrix (default):** Do Now, Schedule, Batch and Drop quadrants. Drag cards
  to reorder or move between quadrants. Hold a dragged card over a **Too big** task
  for half a second and confirm to add it as a subtask (step); Undo reverses
  it. Use **Pull out** on a step (in Matrix cards, Work, or the task editor)
  to turn it back into its own task in the same quadrant. A `Next` strip
  highlights the next task and opens it in Work. Cards stay compact; tags and
  full editing are in the task popup.
- **Today:** capture tasks to Inbox, commit up to three tasks for today, see
  due/overdue tasks, and start Work from your commitments.
- **Work:** one task at a time with title and steps pinned at the top. Start a
  timer or log time manually; totals show today and this task. Done, Skip,
  Reschedule, Move and Edit; Done advances to the next task.
- **List and Calendar:** filter, sort, bulk tag/move/reschedule, and expand
  tasks inline to edit. Calendar shows a month grid and day agenda.
- **Review (reporting):** **Weekly insights** (quick report of moves,
  reschedules, title/category edits, steps nested/pulled out/reordered,
  completion flow, categorisation accuracy and overloaded step lists; title
  and category edits have been logged since v0.2.6), weekly
  metrics, time by category, quadrant audit, uncategorised tasks, recent time
  entries, usage and status notes. Weekly notes are collapsed at the bottom.
- **Statuses:** Active, Too big (with breakdown suggestions), Paused (requires
  a note) and Dropped / cancelled. Completing a task is separate: ticking a
  checkbox or pressing Done opens a confirmation popup where you can add an
  optional note and minutes; the task only closes when you press **Complete
  task**, and **Cancel** leaves it open.
- **Settings:** tags, paste/CSV import, optional Joplin sync, auto-move window,
  backups, phone pairing, help and log out.

### Keyboard shortcuts

`/` focus search · `c` quick capture · `n` new task · `?` help ·
`Ctrl/⌘+Enter` save editor · `Ctrl/⌘+Z` undo.
Work view: `j` next · `k` previous · `d` done · `s` skip.

## Joplin sync (optional, read-only)

Tetrad can read notes from a Joplin notebook through Joplin's local Data API.
It only sends GET requests and never writes to Joplin.

Setup:

1. In Joplin desktop, enable **Web Clipper** (default URL
   `http://127.0.0.1:41184`).
2. Create a notebook named `Tetrad` (or use your own name).
3. In Tetrad open **Settings → Joplin sync (optional)**, enter the URL, notebook
   and Web Clipper API token, then **Save Joplin settings**. **Test connection**
   checks the notebook exists; **Sync Joplin** pulls the notes.
4. The same settings can come from `JOPLIN_URL`, `JOPLIN_NOTEBOOK`,
   `JOPLIN_TOKEN` or `~/.config/tetrad/joplin-token`; saved Settings values
   override env defaults. CLI: `cargo run --release -- sync-joplin`.

Notes import with their title, body, due date and tags. Tags `do-now`,
`schedule`, `batch` and `drop` set the quadrant; other tags copy across. Local
completion and status are preserved, and existing subtasks are not overwritten
on later syncs.

## Import, backups and data

- **Import:** paste one task per line, or CSV with columns
  `title,notes,due_date,quadrant,tags,due_time` (header optional). Quadrant is
  `do-now`, `schedule`, `batch` or `drop`; date is `YYYY-MM-DD`; time is
  optional `HH:MM`; tags are separated by `;`.
- **Backups:** a SQLite snapshot is created on every server start and every 12
  hours; the newest 14 are kept in `backups/` next to the database. **Settings
  → Backups** shows the folder, files and a **Back up now** button. Restore by
  stopping Tetrad, copying a backup over `tetrad.db`, and restarting.
- **Data location:** `tetrad.db` next to the binary/source checkout by default;
  the Mac app uses `~/Library/Application Support/Tetrad/tetrad.db`.

## Security notes

- LAN/phone access is opt-in. Default bind is `127.0.0.1:3000`.
- Phone pairing QR codes are one-time codes valid for 5 minutes; the permanent
  token is not included in the QR or returned by the onboarding API.
- Logins use random server-side sessions (7-day expiry) stored in `tetrad.db`.
  **Log out** revokes the session. Cookies are `HttpOnly; SameSite=Lax` and
  become `Secure` when the request arrives over an HTTPS proxy.
- The desktop bypass applies only to direct `127.0.0.1` requests without proxy
  headers. Behind nginx, Caddy or Tailscale, every request must authenticate —
  use HTTPS at the proxy.
- Mutating API requests and logout require the `X-Requested-With: tetrad`
  header.
- No secrets are stored in the repository. The LAN token is generated per
  install and saved in `~/.config/tetrad/auth-token` (`chmod 600` on Unix).
- There is no built-in TLS, login rate limiting or token-rotation UI yet. Use
  trusted networks or TLS; keep backups private.
- Releases include a `SHA256SUMS` file and the Dockerfile verifies the Linux
  archive against it; CI runs `cargo audit`.

## Development and tests

```sh
cargo test
scripts/dom-smoke.sh                 # headless Chrome DOM checks (macOS, local)
scripts/evals/review-focus.sh        # Playwright behaviour checks against a temp DB
```

Project layout:

- `src/` — Rust server (`api.rs`, `auth.rs`, `db.rs`, `stats.rs`, `joplin.rs`)
- `src/static/` — HTML, CSS and vanilla JS UI
- `tests/` — API and database tests
- `scripts/` — Mac packaging, icon generation, Playwright checks and gallery
- `docs/` — design notes, plans and screenshot gallery
- `.github/workflows/release.yml` — builds macOS arm64/Intel, Linux and Windows
  release archives on `v*` tags
