# Architecture

How the app is put together, for someone who opens the code for the first time. It describes v2.6. For how Blokmap itself behaves, read [blokmap-api.md](blokmap-api.md) and [reservations-and-check-in.md](reservations-and-check-in.md); for how to build, test and send a change, read [CONTRIBUTING.md](../CONTRIBUTING.md).

The app is one Windows exe written in Rust. The window is drawn with egui (through eframe); the login runs the real Blokmap site in a WebView2 control. There is no installer, no service and no background process besides the app itself, a small keep-awake helper and up to three one-time scheduled tasks. Code comments and UI texts are in Dutch.

## Modules

Everything is in `app/src`.

| File | What it owns |
|---|---|
| `main.rs` | Start-up: the command-line flags, one app per data folder, handing a request to an app that already runs, starting the pipe server, the engine hook, the Incheckwacht and the watcher, and quitting. `on_engine_done` sends the "Reservatie klaar", "Reservatie in behandeling" (nothing confirmed yet, no check-in reminder) or "Reservatie mislukt" notification and pokes the Incheckwacht. `quit()` waits for a running guard tick (at most 15 s) and then puts the guard's wake task in order (`guard::leave_task`); `quit_for_update()` skips the task, the new version takes over. While either runs, `/api/ping` answers `quitting: true`, and a second start waits (up to 50 s) for the pipe and then starts itself instead of handing its request to an app that is closing. An automatic quit (engine done without a window, `--guard`) waits until 10 minutes after the last notification that was really shown, because removing the notification-area icon also removes its notification. |
| `backend.rs` | What the app can do, shared by the window and the pipe: session, logout, the plan (save, check, schedule, wait, cancel), `reservations()` and `cancel()` for *Mijn reservaties*, and `dispatch`, the table of pipe routes. Holds the 10-minute in-memory caches for zones, opening times and location names. |
| `engine.rs` | The booking engine: wait for the opening moment, refresh the session, set the clock against Blokmap's, send one request per day at the right moment, follow the waiting room and the lottery, retry rejected blocks once, write the result. Its behaviour is fixed; other features hook in from `main.rs` and `backend.rs`. |
| `watch.rs` | *Vrije plaatsen*: polls the public seat counts of the blocks the user chose, notifies when a seat is free and, with *Meteen reserveren*, books it. Skips blocks the user cancelled or the Incheckwacht released (`guard::blocked`). The top of the file is a contract with the window: its types and signatures are fixed. |
| `checkin.rs` | Pure calculation, no network, files or clock: turns reservation rows into `Series` (contiguous blocks, same location and day) and computes each series' check-in (`Done`, `NotNeeded`, `Unknown` or a `Window`), its anchor, whether that anchor is certain, and whether the series is `guardable`. Unit-tested. |
| `guard.rs` | The Incheckwacht. Three layers: the file `incheckwacht.json` behind one mutex; `decide`, a pure function that says per series what is due now (warn, release, report too late, report missed) and when to look again; and the guard thread, which only does I/O. See [The Incheckwacht](#the-incheckwacht) below. |
| `api.rs` | The Blokmap client: cookies (stored encrypted with DPAPI), session refresh, `bm()` (every authenticated call, with refresh and one retry on 401), profile, locations, opening times and seat counts, zones, floor plans, friends, the user's reservations (`my_rows` also returns the server's `Date`), creating, requeueing and cancelling (`cancel_reservations`, which refuses ids that are not UUID-like). |
| `win.rs` | Windows: the scheduled tasks, keep-awake (in-process and the helper process), PowerShell, bringing the window forward, notifications and the notification-area icon, opening a URL or the data folder. |
| `login.rs` | Taking over the cookies after the in-app login, pasted cookies, and the fallback login through a separate Edge window. Pokes the Incheckwacht after a login. |
| `update.rs` | The version check against GitHub releases and the one-click update (download, SHA-256 check against `SHA256SUMS.txt`, swap, restart). |
| `ipc.rs` | The named pipe: single instance and the request channel. |
| `util.rs` | Time in Europe/Brussels, the data folder and its file names (`Files`), the log, small settings, the shared error type (`Fail`, `Res`). |
| `ui/mod.rs` | The window: app state, routing between the screens and tabs, the top bar, overlays and dialogs (`confirm`), `Job` (runs a closure on a background thread and hands the result back to the UI), the `BLOKMAP_UI` debug hooks and the screenshot hook. |
| `ui/theme.rs` | The `LIGHT` and `DARK` palettes, the Geist fonts, the icon painter and the building blocks (`card`, `note`, `button`, `chip`, `tile`, `sec_head`, `para`, `segmented`, `toggle`, ...). |
| `ui/plan_view.rs`, `ui/status_view.rs` | Planning in three steps, and following a booking (countdown, steps, result per block, readiness check). |
| `ui/watch_view.rs` | The *Vrije plaatsen* tab. |
| `ui/mine_view.rs` | The *Mijn reservaties* tab (new in v2.6): your series with their check-in, *Annuleren* and *Ik vertrek vroeger* with a confirmation dialog, and the Incheckwacht card with its settings and recent events. It reads `backend::reservations()` in a `Job` and the guard through `guard::snapshot()`, and changes guard settings only through `guard::set` and `guard::set_hold`. |
| `ui/login_view.rs`, `ui/weblogin.rs` | The login screen and the embedded WebView2 login. |
| `ui/faq.rs`, `ui/floorplan.rs` | *Hoe werkt het?*, and the floor plan with the zones drawn on it. |

## Threads

| Thread | Started by | What it does | May block? |
|---|---|---|---|
| UI | `ui::run()` on the main thread | Draws the window every frame. | **Never.** No network, no PowerShell, no waiting on a lock that a network call holds. Slow work goes into `Job::spawn`; state kept by other threads is read through their snapshots (`engine::snapshot()`, `watch::snapshot()`, `guard::snapshot()`). |
| `Job` threads | the UI | One short-lived thread per background task of the window (login check, plan check, reading reservations, cancelling, ...). | Yes; the result comes back over a channel and triggers a repaint. |
| `motor` (engine) | `engine::start` | The booking run, from waiting to result. | Yes. Timing-critical around the opening moment. |
| `vrije-plaatsen` (watcher) | `watch::start` / `watch::resume` | The free-seat watch. | Yes. |
| `incheckwacht` (guard) | `guard::start()` in `main.rs`, once the pipe serves | Sleeps in 250 ms steps and compares the wall clock, so a resume from sleep is noticed. Runs one tick at a time (`TICK` mutex). After a failed read, or while the engine is busy, no tick starts before the retry time (only a poke goes first), so a moment that has passed never makes it read in a loop. | Yes. It never sends anything while the engine is preparing, armed or firing (it looks again every 3 s). While the engine only waits for the opening it reads as usual, like the watcher, so a reservation made meanwhile is guarded. |
| `opdrachten` (pipe server) | `ipc::Server::serve` | Accepts pipe connections; each request runs on its own short thread and calls `backend::dispatch`. | Yes, per request. |
| `meldingen` | the first notification | Owns the hidden window behind the notification-area icon; a click on a notification brings the app forward (and opens *Mijn reservaties* if it was a guard notification of the last 2 minutes; a click on the icon, a second start or an `--auto` hand-over never switches the tab). | Yes. |
| keep-awake threads | `win::KeepAwake::start` | Hold `SetThreadExecutionState` while a value lives (engine, guard moments). | Yes, by design. |

Shared state lives in `static Mutex`es inside each module. Locks are held briefly; none is held across a network call that the UI thread could wait on.

Besides the app there can be one helper process: the same exe started with `--keep-awake <until>`, detached, which keeps the PC awake until a planned booking even when the window is closed. Its pid is in `wakker.json.pid`.

## The pipe and `backend::dispatch`

`ipc.rs` creates a named pipe whose name is derived from the data folder: `\\.\pipe\BlokmapReserveren-` plus the first 16 hex characters of the SHA-1 of the lowercased folder path. Taking the first instance of that pipe is the single-instance lock; Windows releases it when the process ends, so there is never a stale lock. An app with a different `BLOKMAP_DATA` gets a different pipe, which is why a test app never talks to the real one.

The protocol is one line of JSON each way: `{"m": "GET", "p": "/api/state", "b": {...}}` in, `{"status": 200, "body": {...}}` out. `test/client.cjs` speaks it from Node.

A second start of the exe for the same data folder finds the pipe taken and passes its request on: `--auto` becomes `POST /api/auto`, `--watch` becomes `POST /api/watch/resume`, `--guard` becomes `POST /api/guard/wake` (these two without bringing the window forward), and a plain start becomes `POST /api/show`. If that app is closing (its `/api/ping` says `quitting`), the second start waits for the pipe and runs itself.

`backend::dispatch(method, path, body)` is the single table of routes. The groups are:

- app: `/api/ping`, `/api/show`, `/api/state` (engine, plan, watcher and guard in one answer), `/api/auto`;
- session and login: `/api/session`, `/api/login/*`, `/api/logout`;
- Blokmap data: `/api/locations`, `/api/days`, `/api/zones`, `/api/friends`;
- the plan and the engine: `/api/plan`, `/api/config`, `/api/check`, `/api/schedule`, `/api/wait`, `/api/cancel`, `/api/reset`;
- the watcher: `/api/watch/options`, `/api/watch/state`, `/api/watch/start`, `/api/watch/stop`, `/api/watch/resume`;
- *Mijn reservaties*: `GET /api/reservations`, `POST /api/reservations/cancel {ids}`;
- the Incheckwacht: `GET /api/guard/state`, `POST /api/guard/set {mode, leadMin?, wake?}`, `POST /api/guard/hold {key, hold}`, `POST /api/guard/wake`.

The window calls the same backend functions directly; the pipe exists for the tests and for a second start.

## Command-line flags

| Flag | Meaning |
|---|---|
| (none) | Normal start with the window. |
| `--auto` | Started by the plan task: start the engine first; the window is secondary. Quits when there is nothing to do. |
| `--watch` | Started by the *Vrije plaatsen* task: resume the watch, window minimised and not activated. Quits if there is nothing to watch. |
| `--guard` | Started by the Incheckwacht task: window minimised; the app quits by itself when the guard has nothing to do within 30 minutes, unless the window was restored, the engine or a login is busy, the watcher needs the window (a watcher waiting for its own scheduled start does not), or a notification was shown less than 10 minutes ago. While Blokmap does not answer, retrying does not keep it open, but a known moment does until nothing can be done for it any more (see *Failures* below); an instance that never managed to read stays open, without keeping the PC awake. |
| `--keep-awake <ms>` | The keep-awake helper process. |
| `--after-update` | Started by the updater: wait (up to 25 s) for the old process to let go, clean up the old exe. |
| `--no-window` | Run without a window (also `BLOKMAP_NO_WINDOW`); used by the tests. |

## Scheduled tasks

All task names come from `BLOKMAP_TASK` (default `BlokmapReserveren`). All are registered through PowerShell with `-WakeToRun`, never from the UI thread, and are checked after registration.

| Task | Created by | Starts | Removed |
|---|---|---|---|
| `{task}` | *Automatisch* in the plan (`win::schedule_task`) | `--auto`, with a main start 10 minutes before opening and backup starts at −5, −2, +3 and +8 minutes | *Annuleren*, or a new plan |
| `{task}Vrij` | *Vrije plaatsen* with a later start (`win::schedule_watch`) | `--watch`, once | *Stop* |
| `{task}Wacht` | the guard thread only (`win::schedule_guard`), when the Incheckwacht is on with *Ook als de app gesloten is* | `--guard`, once, 90 s before the next guard moment | by the guard thread when nothing is pending, when the mode is off, on logout, or when the wake option is off; at quit if the mode is off or the wake option is off and the thread had not done it yet |

The guard keeps at most one `{task}Wacht` task and only re-registers it when the moment shifts by more than 30 s or the exe moved; `taskAt` and `taskExe` in its file remember the registered time and exe. Within 90 s of a moment the thread leaves the task alone (it already started this app); if the app quits then, `guard::leave_task` registers a new one for `max(moment − 90 s, now + 45 s)`, because a task that already fired counts as no task.

## The data folder

`%LOCALAPPDATA%\BlokmapReserveren`, or `BLOKMAP_DATA`. Nothing is written anywhere else (apart from the exe swap during an update, next to the exe).

| File | Written by | Contents |
|---|---|---|
| `cookies.txt` | `api.rs` (after a login, on every session refresh) | The Blokmap session cookies, encrypted with DPAPI. *Uitloggen* deletes it. |
| `config.json` | `backend.rs` (saving a plan) | The plan the engine runs. |
| `laatste-resultaat.json` | `engine.rs` | The result of the last booking run. |
| `vrije-plaatsen.json` | `watch.rs` | The watcher's choice and whether it is running. |
| `incheckwacht.json` | `guard.rs` only | Incheckwacht settings (`mode`, `leadMin`, `wake`, `owner`), per-series memory (`ids` of its blocks, `warned`, `announced`, `releaseAt`, `warnFailed`, `noted`, `hold`, `released`, `missed`, `attempts`, `late`, `until`), first-seen times of reservation ids, blocks not to rebook, the last 30 events, `taskAt` and `taskExe`. Written atomically. A corrupt file is kept as `incheckwacht.json.bad` (see *The file* in [The Incheckwacht](#the-incheckwacht)). |
| `instellingen.json` | `util.rs` (for the window) | Small window preferences: the theme, and whether the first-time *Waarschuwen en vrijgeven* question was confirmed (`incheckwachtVrijgevenBevestigd`, written only after the mode was really saved). |
| `geen-updatecheck` | `update.rs` | Empty marker: the user turned the version check off. |
| `instance.json` | `main.rs` | Pipe name and pid of the running app. |
| `log.txt` | every module through `util::log` / `warn` / `error` | The app log. Never contains cookie or token values; reservation ids are shortened to 8 characters. |
| `wakker.json`, `wakker.json.pid` | `win.rs` | The keep-awake helper's end time and pid. |
| `login-webview\`, `login-browser\` | WebView2 and the Edge fallback | Browser profiles for the login. |
| `venster-start.tmp` | `ui/mod.rs` | Marker that the window is starting. |
| `zelftest.json`, `zelftest-uitslag.json` | `test/ts-test.cjs` and `main.rs` | Self-test: proof that a scheduled task really starts the exe. `main.rs` only answers a request file younger than 5 minutes. |

## The Incheckwacht

The guard reads reservations through the same path as the window (`backend::read_reservations`), so both see the same series. Per tick it reads settings, checks it should run at all, reads Blokmap, asks `decide` what is due for every series, acts, and plans the next moment and the wake task.

- **Reading.** Two reads: `inWeekOf=<today>` (so today is in it, whatever week rule Blokmap uses) and `inWeekOf=<Monday of next week>`, deduplicated by id. An id that the two reads return with different states makes its day doubtful (`Present` wins). The list's age (`fetchedAt`) is the moment before the first request; the clock skew is measured against the moment before each request, and the time that request took (`clockLag`, not serialized) says how much earlier Blokmap's clock may really be.
- **Series** are built from every row of today and later, including blocks that already ended (a checked-in first block that is over still makes the series checked in). Only then whole series are filtered for display: a series stays while any block ended less than 15 min ago, and a missed series stays for the rest of its day.
- **Hidden blocks.** A series is not guardable (`doubtful`) if another row of the same day and location (or without location), in any state, ends where its first block starts or runs across that start, or if a row of that day (and location, when known) could not be read or has a state the app does not know. Such rows are logged once.
- **Memory follows the blocks.** Each series memory stores the ids of its blocks. If the first id differs (cancelled and booked again under the same key), everything starts again except *Niet vrijgeven*; a block that the memory did not know voids the announcement. *Niet vrijgeven* also holds for a series that shares any block with a held memory under another key. Older files without ids load, with no valid announcement.
- **Earliest end.** When the anchor is not certain, `earliestCloses = closes − (anchor − start)`; the warning time and the time in the warning use that earliest end.
- **Unknown end of check-in** (zones unreadable, no rule, or a first block without check-in followed by one that may need it): never a release. Around the start the guard reads every few minutes (`min(poll, 3 min)`); if the end is still unknown once the first block started, one plain notification. Such a series always has a moment (the start of those frequent reads, then the start), so there is a wake task for it when the app is closed.

- **Off** means off: no requests at all and no task. Logged out, a different account than the `owner` who switched it on, or an expired session make it inactive in the same way.
- **Timing** for a series with a check-in window: `warn_at = max(earliestCloses − 15 min, earliest anchor)` (both equal `closes` and `anchor` when the anchor is certain), `release_at = max(closes − lead, anchor + half the window)`, with `lead` 3, 5 or 10 minutes. The times can be shortened for tests (see below).
- **The release rule.** `guard::may_release` sends a `DELETE` only if every one of these holds, on a read of at most 10 s old: (1) mode is release and the logged-in profile is the owner; (2) the series is guardable: every block `Created`, none `Present`, every zone known and with check-in, location known, a check-in window, and no row that could hide a block before it (see *Hidden blocks*); (3) no *Niet vrijgeven*, also not one inherited through a shared block; (4) a warning that was really shown announced the release of exactly these blocks (same first block, no block it did not name) at least 2 minutes earlier, and the announced time has come: the guard never releases before the time it announced, and if a setting would now release earlier, it warns again first (switching the mode voids every announcement); (5) Blokmap's earliest possible clock (`Date` header against the moment after the request) is past `release_at`, which also counts for the announced time in (4), and its latest possible clock (`Date` header against the moment before the request, plus 1 s) is more than 20 s before `closes`, checked again right before the request is sent; (6) the anchor is certain: the first block has `createdAt`, or the app saw it before the block started; (7) fewer than 3 attempts, and the series is not already released, given up (`late`) or missed. The request carries exactly one id: the first `Created` block of that series whose end is in the future. The blocks after it stay; without that block they form a new series (new key, fresh memory, its own warning and check-in window). That the server then applies the check-in deadline of the new first block is inferred from the site's own series rule, not observed. If the access token expires within a minute, the guard refreshes the session and reads again first; the guard's `DELETE` (`api::cancel_reservations_once`) waits at most about 1 s for a running refresh, is never resent after a `401`, and is not sent if the 20 s margin has been reached meanwhile. No `DELETE` follows a redirect (a `3xx` is a failure), for the guard and for a click. Afterwards the guard reads again and only counts as released what is really gone (missing or `Rejected`); blocks that became `Absent` count as a missed check-in, and a partial release is reported at once. Since v2.7.1 a series with buddies counts as guardable too, by the maintainer's decision; the request still carries only the user's own row. Apart from that decision, this rule may become stricter; it must never become looser.
- ***Niet vrijgeven* / *Toch vrijgeven*.** Every change of the hold clears the announcement of that series (and of the memories it inherited a hold from): after *Toch vrijgeven* the guard warns again, with a release time at least 2 minutes later, or, if that no longer fits, does not release at all.
- **Warnings.** `warned` is set even if the notification could not be shown; an announcement only counts (`announced`, `releaseAt`) when it was shown (`BLOKMAP_NO_TOAST` counts as shown). A failed announcement is retried about every 30 s.
- **Missed**: one read a minute after `closes`; a series the guard warned about that is now `Absent` gets one event and one notification. Never a `DELETE`.
- **Rebooking**: every block that a cancel or a release removed is written to `norebook` until its end; `watch.rs` skips those blocks, and starting a watch for them again clears the mark.
- **Failures.** When a read fails (no network, Blokmap down, a timeout), the guard retries after 3, 5, 10, 20 and 30 s, then once a minute; with no moment within 3 minutes and after a successful read, never faster than every 30 s. The PC is kept awake for a missed moment for at most 10 minutes, and never after that series' check-in end plus the after-read. Once nothing can be done for a missed moment any more (check-in end plus after-read, or 30 minutes after the start when the end is unknown), it is dropped: the next known moment takes over, with its own wake task, and a `--guard` start may quit. Retrying goes on while the app runs; the first successful read decides everything again. None of this changes what may be released: rule 5 and the check right before the `DELETE` still apply. An expired session is different: one notification, then the guard waits for a new login. A `--guard` start keeps the PC awake from the start for the moment its task was planned for (`taskAt` + 90 s), so a first read that fails (Wi-Fi not back yet) does not let the PC fall asleep again.
- **The file.** A missing `incheckwacht.json` means the defaults (off). A file that exists but cannot be read right now (locked, no access) is never overwritten: nothing is saved, the window keeps the last known state and the guard tries again in 5 s. A file that is still not valid JSON (or not valid UTF-8) after two short retries is renamed to `incheckwacht.json.bad`, an error event is written, a `{task}Wacht` task left by the old file is removed, and the guard starts again, off. If saving fails after a step (a warning, a release attempt, a notice), the guard does not repeat that step for that series until the app quits (no second `DELETE` on an attempt that was not counted, no notification every few seconds) and plans no moment for it: the ordinary reads go on.
- **Limits** that the design accepts: the guard only works while the app runs (opened by the user or started by its task) and only knows reservations it has read; it cannot check in; it does nothing while the PC is off; it cannot tell whether Windows hid a notification it accepted (*Niet storen*).

## Tests

Unit tests (`cargo test`) cover `checkin.rs`, `guard.rs` (`decide` and the release rule, each condition shown to matter) and smaller helpers. Everything else is tested end to end by Node scripts in `app/test`:

- `mock.cjs` is a fake Blokmap (API and auth) on `127.0.0.1:MOCK_PORT`. `MOCK_SCEN` picks a booking scenario (`simple`, `full`, `expired`, `onefull`, ...), and control routes change it while a test runs: `/setscen`, `/setfree` and `/seedres` for the watcher, `/seedmine`, `/setzone`, `/setstate` and `/setflag` for reservations, check-in and failing deletes, the `/login` family for the login, and `/stats`, which counts what the app sent (POSTs, deletes and their ids, reservation reads, authenticated requests).
- `client.cjs` talks to the app over its pipe (`makeCall`, `waitReady`).
- Each test script creates a temporary data folder, starts the mock and the exe with the test environment, drives it over the pipe, and asserts on the pipe answers, the mock's `/stats`, the files in the data folder and the log.

Environment variables the app reads:

| Variable | Purpose |
|---|---|
| `BLOKMAP_DATA` | Data folder (and therefore pipe name). Tests always set a temporary one. |
| `BLOKMAP_API`, `BLOKMAP_AUTH`, `BLOKMAP_LOGIN_URL`, `BLOKMAP_COOKIE_DOMAIN` | Where Blokmap is. Tests point them at the mock. |
| `BLOKMAP_TASK` | Base name of the scheduled tasks. Tests use `BlokmapReserverenTEST...`. |
| `BLOKMAP_NO_WINDOW`, `BLOKMAP_NO_TOAST`, `BLOKMAP_STDOUT` | No window; no real Windows notification (still logged); log to stdout too. |
| `BLOKMAP_UPDATE_API`, `BLOKMAP_UPDATE_DL`, `BLOKMAP_NO_UPDATE_CHECK` | A fake GitHub release for `update-test.cjs`, or no version check. |
| `BLOKMAP_PROBE_MARGIN_MS`, `BLOKMAP_WATCH_POLL_MS`, `BLOKMAP_ZONES_KEEP_MS` | Shorter readiness-check margin, watcher poll interval, zone cache time (0 = no cache). |
| `BLOKMAP_GUARD_WARN_MS`, `_LEAD_MS`, `_NOTICE_MS`, `_SAFETY_MS`, `_AFTER_MS`, `_POLL_MS`, `_RETRY_MS` | The Incheckwacht's times (defaults 15 min, 3/5/10 min, 2 min, 20 s, 60 s, 30 min, 5 s), so `guard-test.cjs` runs in seconds. |
| `BLOKMAP_THEME`, `BLOKMAP_SIZE`, `BLOKMAP_SHOT`, `BLOKMAP_SHOT_MS` | Theme, window size, and a screenshot of the window after a delay (used by `shot.cjs`). |
| `BLOKMAP_UI` | Comma-separated debug hooks in `ui/` that put a screen in a given state for tests and screenshots, for example `faq`, `watch`, `log`, `zones`, `friends`, `submit`, `check`, `watchdemo`, `watchpick`, `watchgo`, and for v2.6 `mine`, `minedemo`, `minecancel`, `guarddemo` and `guardask`. |
| `BLOKMAP_LOGIN_UA` | User agent of the embedded login (login tests). |

A test task that really fires starts the exe without any of these variables, with the real data and the real Blokmap. That is why every test removes its `BlokmapReserverenTEST*` tasks in a `finally` block; see [CONTRIBUTING.md](../CONTRIBUTING.md).
