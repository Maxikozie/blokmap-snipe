# Contributing

Thanks for wanting to help. Blokmap Reserveren is a small Windows app (Rust and egui, one exe, no installer) used by students who trust it with their Blokmap login. Most of the rules below exist to keep that trust, and to keep the app a fair user of a service built by other students.

Before changing anything about Blokmap itself, read [docs/README.md](docs/README.md) and the pages it lists. For how the code is put together, read [docs/architecture.md](docs/architecture.md).

## Build and test

You need Windows 10 or 11, Rust stable with the MSVC toolchain, and Node 20 or newer for the tests. Run everything from `app/`:

```
cargo build                      # debug exe (target\debug\blokmap-reserveren.exe), used by the tests
cargo build --release            # slow (fat LTO); only for a final check
cargo test                       # unit tests
node test/run-test.cjs simple    # booking engine against the mock (other scenarios: full, multi, onefull, ...)
node test/ui-test.cjs            # the real window from login to result
node test/update-test.cjs        # updater against a fake GitHub release
node test/watch-test.cjs         # free-seat watcher: notify only, book at once, scheduled start
node test/crypt-test.cjs         # an old plain cookie file is encrypted (DPAPI) and you stay logged in
node test/mine-test.cjs          # Mijn reservaties: list, cancel, leave early, fallbacks
node test/guard-test.cjs         # Incheckwacht: every scenario, 5 at a time, about 2 minutes
node test/shot.cjs out.png --login [--ui flags] [--theme dark|light] [--go wait|schedule]   # screenshot of one screen
```

The Node tests start `test/mock.cjs`, a fake Blokmap on localhost, and drive the exe over its named pipe. Set `APP_EXE` to test another exe. `mine-test.cjs` and most of `guard-test.cjs` seed blocks of today and cannot run between about 23:15 and 00:25 Brussels time.

`cargo build` must finish without warnings, and every test above must pass before you open a pull request.

`test/ts-test.cjs` is not in this list on purpose. It is for the maintainer only: it starts the exe from a real scheduled task and writes a self-test request into the real data folder. Do not run it.

## Running a development build safely

If you use the app for real on the same PC, your real login, plan and scheduled tasks are on that PC too. A development build started with the defaults would use all of them: it reads your real login from `%LOCALAPPDATA%\BlokmapReserveren`, talks to the real blokmap.com, and can replace your real scheduled task.

- **Start the exe only through the test scripts.** They set `BLOKMAP_DATA` to a temporary folder, point `BLOKMAP_API` and `BLOKMAP_AUTH` at the mock, and set `BLOKMAP_TASK` to a test name. If you start it by hand, set all four yourself.
- **Test task names start with `BlokmapReserverenTEST`.** The app derives every task name from `BLOKMAP_TASK`: the plan task itself, `…Vrij` for Vrije plaatsen and `…Wacht` for the Incheckwacht. A test task that really fires starts the exe *without* the test environment, so with your real data and the real Blokmap. Every test removes its tasks again before their start time, also when it fails. Check afterwards with `Get-ScheduledTask -TaskName 'BlokmapReserverenTEST*'` in PowerShell; it should find nothing.
- **Never touch the real data folder** (`%LOCALAPPDATA%\BlokmapReserveren`) or the real `BlokmapReserveren`, `BlokmapReserverenVrij` and `BlokmapReserverenWacht` tasks from a test or a script.
- **Never let a copy of a real cookie file go through a token refresh.** The refresh token is single-use: the copy would log the real app out.
- **Do not point a development build at the real Blokmap** to find out how the server behaves. If you need to know, watch blokmap.com's own requests in your browser's developer tools while you act on your own reservations. [docs/blokmap-api.md](docs/blokmap-api.md) lists harmless requests that need no login.

## Conventions

- **Dutch in the app.** All UI text is Dutch (Flemish, with the informal "je"). Code comments are Dutch too, short and to the point, like the existing ones. Documentation for contributors, like this file, is in English.
- **Visual, not wordy.** A button is an icon with a tooltip, or one or two words. No explanation under buttons or headings and no repeated warnings; a longer explanation goes in a tooltip or in *Hoe werkt het?* (`ui/faq.rs`).
- **Keep the existing code style.** Long lines and compact code. Do not reformat code you did not change (no rustfmt over whole files).
- **Colours come from the palette.** Every colour comes from the `LIGHT` and `DARK` palettes in `ui/theme.rs` through `pal(ctx)`; never write a colour in a view. Colour only where it means something (ok, warn, bad, link); hairlines instead of shadows. Fonts are Geist through `f()`, `sb()`, `bold()` and `mono()`. Icons are drawn with the `icon()` painter; no icon fonts or image files.
- **Reuse the building blocks** in `ui/theme.rs` (`card`, `note`, `button`, `chip`, `tile`, `sec_head`, `para`, `segmented`, `toggle`, `icon_button`, `icon_btn`, ...) and in `ui/mod.rs` (`page`, the `confirm` dialog) instead of drawing new ones.
- **Nothing blocking on the UI thread.** Network requests, PowerShell and anything else that can take time run in a `Job::spawn`. Read state that other threads keep (`engine::snapshot()`, `watch::snapshot()`, `guard::snapshot()`) instead of asking Blokmap from a frame.
- **Both themes.** Check a changed screen in light and dark (`BLOKMAP_THEME=dark|light`, or `node test/shot.cjs ... --theme dark`) and at the minimum window width.
- **New behaviour gets a test**, against the mock. Extend `test/mock.cjs` rather than skipping a case; keep the existing tests passing on it.

## Hard rules

These are not up for discussion in a pull request.

- **Only blokmap.com (with auth.blokmap.com) and GitHub.** No new network destinations: no analytics, no crash reporting, no other servers. The Privacy section of the README promises this.
- **Nothing outside the data folder.** Login and settings stay in `%LOCALAPPDATA%\BlokmapReserveren`; the only exception is the exe swap next to the exe during an update. No registry writes. Scheduled tasks only under the names above.
- **Never probe availability by reserving.** A reservation made to see whether there is room takes a seat from someone else, even if it is cancelled a minute later. Read the public seat counts.
- **Never automate check-in or fake presence.** Never call `/profiles/scan`, `/qr/resolve` or `PATCH /reservations/{id}`, and never set a reservation `Present` or `Absent`. Checking in is how a library knows who is really there. (Retrying your own rejected rows, as the engine does, and cancelling, as in the next rule, are not check-in.)
- **Cancel only the user's own reservations**, only on their click or through the Incheckwacht they switched on, and confirm afterwards by reading the list again. The Incheckwacht's release rule (every condition in `guard::may_release`, described in [docs/architecture.md](docs/architecture.md)) only gets stricter, never looser.
- **Never log or print cookie or token values.** Reservation ids may be logged shortened to their first 8 characters.
- **The booking engine (`engine.rs`) keeps its behaviour.** Hooks for new features go in `main.rs` or `backend.rs`.
- **Say only what is known.** Texts in the app and the docs stay within what [docs/reservations-and-check-in.md](docs/reservations-and-check-in.md) can back up. For example: no "strike per block", and no promise that an action avoids a penalty.

## Releases

The maintainer decides when to release and publishes the release. Contributors do not bump the version, tag or publish. The steps are in the README under *Releasing*: the version in `app/Cargo.toml`, a section in `CHANGELOG.md`, a GitHub release published as a pre-release, after which the workflow builds the exe, attaches it with `SHA256SUMS.txt` and marks the release as latest.

## Workflow

1. Fork the repository and create a branch for one change.
2. Keep the pull request small: one feature or one fix. Open an issue first for anything bigger, so the idea can be weighed before you spend time on it. [docs/feature-ideas.md](docs/feature-ideas.md) lists ideas that were weighed already, including what this project will not build.
3. In the pull request, say what you changed and why, and **what you tested**: the commands you ran and their result, and screenshots in both themes for a change to the window. Say what you could not test.
4. Update the docs when you change behaviour: the README for users, `docs/` for contributors, and `CHANGELOG.md` only if the maintainer asks.

By contributing you agree that your work is published under the project's [MIT license](LICENSE).
