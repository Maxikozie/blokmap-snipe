<p align="center"><img src="docs/banner.svg" alt="blokmap-snipe: a stick figure sniper aiming at a study desk" width="100%"></p>

A small Windows app that books your [Blokmap](https://blokmap.com) study seat for you the moment booking opens, even while you're asleep. It can also watch blocks that are full and tell you when a seat frees up, show and cancel your reservations, and remind you before your check-in closes. The interface is in Dutch.

## Download

Get **`Blokmap.Reserveren.exe`** from the [latest release](../../releases/latest). It's one file of about 14 MB and there's nothing to install. Windows SmartScreen may warn you about a new app that few people have downloaded yet: click *More info → Run anyway*. Only do that with the exe from this page.

Each release also has a `SHA256SUMS.txt`. To check your download, run `Get-FileHash Blokmap.Reserveren.exe` in PowerShell and compare the hash. If your antivirus flags the exe, it's a false positive: the exe is built on GitHub straight from this source, and you can [report it](https://www.microsoft.com/en-us/wdsi/filesubmission) or open an issue.

**Updating.** From v2.4 on, the app tells you when a new version is out (a download button in the top bar). One click downloads it, checks it and restarts; your login and scheduled plan stay. See the [changelog](CHANGELOG.md) for what changed in each version. The older Node version (v1.2, 92 MB, opens in an Edge window) is still on the [releases page](../../releases).

## How it works

1. Open the app and click **Inloggen**. The real Blokmap site opens inside the app; log in with your normal account. The app notices when you're in and takes it from there. It never sees your password.
2. **Waar en wanneer**: pick a location, one or more days that open at the same time, and your time slots.
3. **Extra** (optional): add buddies and up to six preferred zones (tables) in order, from the list or the floor plan.
4. **Starten**: choose **Automatisch** and the app adds a Windows scheduled task that wakes the PC and starts it just before booking opens, plus a few backup starts. Or choose **In dit venster** and leave the window open. **Testen** checks that everything is ready.

At opening time the app sends one request per day and keeps track of the waiting room and the lottery. If a slot is rejected, it tries once more. Your zone preference travels with each request the way the site sends it; if Blokmap refuses it, the app asks again without one. Your login and settings stay on your own PC in `%LOCALAPPDATA%\BlokmapReserveren`; the login tokens in there are encrypted with Windows DPAPI, so only your own Windows account can read them. Besides blokmap.com, the app itself only contacts GitHub: to see whether a newer version exists (on by default; you can turn that off under *Hoe werkt het?*) and to download an update when you click *Bijwerken*. See [Privacy](#privacy).

If Google or Microsoft refuse to sign you in inside the app, open **Andere manieren** on the login screen: you can log in through a separate Edge window or paste your cookies by hand.

## Free seats (Vrije plaatsen)

Is a block full? Seats come back during the day: reservations lapse when people don't check in on time, and others delete theirs. Open the **Vrije plaatsen** tab, pick the location, days and blocks you want, and set from when until when the app should look. It reads Blokmap's public seat counts about once a minute, and every 10 seconds around the moment unclaimed reservations lapse (the end of the check-in period after each block starts). When a seat is free you get a Windows notification; click it to bring the app to the front and book on blokmap.com.

Switch on **Meteen reserveren** and the app books the seat itself, with your zone preference, and tells you the result. Use that only for blocks you will attend. Without it the app only reads; it never sends a reservation to find out whether there is room. The app has to stay open while it watches (minimised is fine). If the window starts later, Windows starts the app at that time. A block you cancelled in the app (*Mijn reservaties*), or that the Incheckwacht released, is skipped (no booking, no notification) until it ends, unless you pick it again when you start watching. A block you cancel on blokmap.com is not skipped: take it out of *Vrije plaatsen* if you no longer want it.

## Your reservations (Mijn reservaties)

The **Mijn reservaties** tab shows your reservations for this week and next, wherever you made them: in the app, on blokmap.com, or by a buddy who booked for you. Back-to-back blocks on the same day form one series, because Blokmap asks for one check-in per series. For each series you see the location, times, zone, seat, buddies, state and the check-in period, for example *Check in vóór 09:00*. If the app cannot be sure when check-in closes (the reservation has no creation time and the app first saw it after it started), it shows the earliest possible time and says it is not certain. A series stays on the list until 15 minutes after its last block; a missed check-in stays for the rest of the day.

- **Annuleren** cancels one or more blocks of a series: tick the ones you want to cancel, or press *Alles*. You can cancel a block until it ends.
- **Ik vertrek vroeger** appears when you are checked in and later blocks of the series still have to start. It cancels those later blocks; the block you are in stays. This is what the button with the same name on blokmap.com does.

The app only sends your own reservations. According to Blokmap's documentation your buddies' reservations stay; this project has not checked that against the server, so let them know. After cancelling, the app reads the list again and only reports as cancelled what is really gone. Cancelling cannot be undone.

## Check-in reminder (Incheckwacht)

At many libraries you have to scan a QR code on site within a set time after your series starts. If you don't, Blokmap marks the reservation *Afwezig* and frees the seat for someone else. The **Incheckwacht**, on the *Mijn reservaties* tab, is off until you switch it on:

- **Waarschuwen**: about 15 minutes before the check-in of a series closes, if you have not checked in, you get a Windows notification to scan your code or to cancel.
- **Waarschuwen en vrijgeven**: the same warning, and if you have still not checked in 3, 5 or 10 minutes (your choice) before check-in closes, the app cancels the first block of that series, so the seat goes back a few minutes before it would lapse anyway. The blocks after it stay booked: they now form a series of their own, with a check-in around the start of the next block and a new warning before that one closes. The warning always comes first, at least 2 minutes earlier, and says at what time the app will release; the app never releases earlier than that time. Only a notification that Windows really showed counts: if it could not be shown, the app tries again and releases nothing until one was shown. A notification that Windows hides (for example with *Niet storen*) does count, because the app cannot tell. After you switch modes, press *Toch vrijgeven*, or choose a setting that would release earlier, you get a new warning before anything is released. The app reads your reservations again seconds before it acts and does nothing if any block is checked in. Coming after all? Open the app and press **Niet vrijgeven** next to that series; the app then releases nothing of it, and you still have to check in on time. **Toch vrijgeven** undoes that, with a new warning first.

What it will not do:

- It cannot check in for you. Only a scan on site, or the staff, can do that.
- A series you booked with buddies is released like any other, with only your own reservation in the request (Blokmap's docs say your buddies keep theirs; this project has not checked that against the server).
- It never cancels a series where something is not certain: when check-in closes (no creation time, and first seen after the start), a later block in a zone whose check-in settings are unknown, or a row of that day it could not read or does not understand, which might hide an earlier block. Those only get the warning.
- A series in a zone without check-in has nothing to guard: no warning and no release.
- When it does not know until when you can check in (the zone's settings could not be read, or the first block has no check-in but a later one may), it never releases and sends no warning. Around the start it reads your list every few minutes; if it still does not know once the series has started, you get one notification, *Einde check-in niet gekend*.
- It only works while the app runs, or when Windows starts it. It then reads all your reservations for this week and next by itself, also those made on blokmap.com or on your phone; you do not have to open the tab.
- It only works while the PC is on, or allowed to wake. With **Ook als de app gesloten is** (on by default) Windows starts the app minimised shortly before each moment the Incheckwacht acts on (a warning, a release, checking whether a check-in was missed, or the start of a series whose end of check-in it does not know) and wakes the PC from sleep for it. Started that way, the app closes again by itself when nothing is due within 30 minutes and no notification was shown in the last 10 minutes, unless you opened its window. A PC that is shut down is not switched on. If the app starts late, it still warns while check-in is open, but it only releases when there is still time to warn you at least 2 minutes before.
- If Blokmap does not answer, it tries again, quickly at first and then once a minute, and keeps the PC awake for at most 10 minutes past the moment it missed. A missed check-in is reported once, a minute after check-in closes, for a series it warned about.

Nobody knows how Blokmap counts a cancellation shortly before check-in closes compared with a missed check-in, so the Incheckwacht does not promise to protect you from anything. It exists so a seat you are not going to use reaches someone else a little sooner. The idea comes from a fork by [@isaacvandevelde](https://github.com/isaacvandevelde); this version is a rewrite.

## Requirements

- Windows 10 or 11 with the WebView2 runtime. Windows 11 has it built in, and so does an up-to-date Windows 10.
- Microsoft Edge only for the fallback login.
- At opening time, and while the app watches for free seats, the PC must be on and online, so don't let it sleep or hibernate.
- For the Incheckwacht the PC must be on and online at its moments (warning, release, the check for a missed check-in, the start of a series whose end of check-in it does not know), or asleep with wake timers allowed in the Windows power settings.

## Build from source

Requires Rust (stable, MSVC toolchain). The tests are Node scripts (Node 20 or newer) that drive the exe against a local mock of Blokmap.

```
cd app
cargo build --release             # writes target\release\blokmap-reserveren.exe
cargo build                       # debug build, used by the tests by default
cargo test                        # unit tests
node test/run-test.cjs simple     # booking engine against the mock
node test/ui-test.cjs             # the real window from login to result
node test/update-test.cjs         # the updater against a fake GitHub release
node test/watch-test.cjs          # the free-seat watcher: a full block frees up
node test/mine-test.cjs           # Mijn reservaties: list, cancel, leave early
node test/guard-test.cjs          # the Incheckwacht: warn, release and every case where it must not
```

Set `APP_EXE` to test another exe. The tests run the app with its own temporary data folder against the mock, never against blokmap.com. `mine-test.cjs` and most of `guard-test.cjs` use blocks of today, so they cannot run between about 23:15 and 00:25 Brussels time (`mine-test` stops with a message, `guard-test` skips those scenarios).

The source is in `app/src`: `engine.rs` is the booking engine, `watch.rs` the free-seat watcher, `checkin.rs` the series and check-in rules, `guard.rs` the Incheckwacht, `backend.rs` what the window and the tests can ask of the app, `api.rs` the Blokmap client, `win.rs` the scheduled tasks, keep-awake and notifications, `update.rs` the version check and updater, and `ui/` the window (egui). [docs/architecture.md](docs/architecture.md) explains how these fit together, and the rest of [docs/](docs/README.md) describes Blokmap as far as it is known. Read [CONTRIBUTING.md](CONTRIBUTING.md) before you run a development build on a PC with a real login.

## Releasing

The maintainer publishes releases; contributors do not tag.

1. Bump `version` in `app/Cargo.toml`, run `cargo build` once so `Cargo.lock` follows (the workflow builds with `--locked`), and add a `## [X.Y] - date` section to [CHANGELOG.md](CHANGELOG.md).
2. Commit, then publish a GitHub release tagged `vX.Y` **as a pre-release**, with the changelog section as its notes.
3. The [`Release bouwen`](.github/workflows/release.yml) workflow checks the version and changelog, runs the unit tests, builds the exe, attaches the exe and `SHA256SUMS.txt`, and marks the release as latest. Only then do existing apps offer the update.

## Privacy

Apart from the version check (on by default, can be switched off), the app only sends something when you use a feature.

What it connects to, and why:

- **blokmap.com**: to log you in (inside the app, on the real Blokmap site), to make the reservations you planned and, if you use *Vrije plaatsen*, to read the public seat counts of the blocks you chose. To show *Mijn reservaties* and, when you switched it on, for the Incheckwacht, the app reads your own reservations and the public check-in settings of their zones. It cancels your own reservations only when you click *Annuleren* or *Ik vertrek vroeger*, or through the Incheckwacht when you chose *Waarschuwen en vrijgeven*; it only ever sends your own reservation ids and never checks in. When you log in inside the app, Blokmap's page may send you on to your own sign-in provider (Google, Microsoft, your university), as it would in a browser; the app does not see what you type there. Your login cookies and settings are stored only on your own PC, in `%LOCALAPPDATA%\BlokmapReserveren` (the login tokens encrypted with Windows DPAPI), and the cookies are sent only to blokmap.com. *Uitloggen* deletes your login; your settings and the Incheckwacht's memory (reservation ids, times and its recent events) stay until you delete the folder.
- **GitHub** (api.github.com, github.com, and GitHub's download host for release files): when the window opens, the app asks which version is the latest release of this project. No personal data is sent. If you click *Bijwerken*, it downloads the new exe from this repository's release and checks its SHA-256 before using it. You can turn the version check off under *Hoe werkt het?* → *Niet meer zoeken naar nieuwe versies*.

The app has no analytics, telemetry or advertising, and contacts no other servers itself.

**Changes to your system.** The app has no installer. It writes to `%LOCALAPPDATA%\BlokmapReserveren` and, when you update, next to the exe (the new version arrives as `.exe.new`; the previous one is kept as `.exe.old` until the restart cleans it up). When you choose *Automatisch*, it adds a Windows scheduled task (`BlokmapReserveren`) that starts it shortly before booking opens. *Annuleren* removes that task. If you let *Vrije plaatsen* start at a later time, it adds a second, one-time task (`BlokmapReserverenVrij`) that starts the app at that time; *Stop* removes it. If the Incheckwacht is on with *Ook als de app gesloten is*, it may add a third, one-time task (`BlokmapReserverenWacht`) that starts the app shortly before the Incheckwacht's next moment; the Incheckwacht moves that task when the moment changes and removes it when nothing is pending, when you switch it off and when you log out. After its first notification the app shows an icon in the notification area until you close it. Nothing is written to the registry. To remove the app completely: cancel any plan, stop watching for free seats, switch the Incheckwacht off, delete the exe and delete `%LOCALAPPDATA%\BlokmapReserveren`.

**How the exe is built.** It is built by GitHub Actions straight from the source at the release tag; nothing built on a personal computer is published. Use `SHA256SUMS.txt` to check that your download is the published file.

## License

[MIT](LICENSE)

*Not affiliated with Blokmap. Only book seats you'll actually use, and cancel the ones you won't: Blokmap records missed check-ins, and a library can block students who often don't show up.*
