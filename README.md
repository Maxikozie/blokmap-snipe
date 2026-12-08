<p align="center"><img src="docs/banner.svg" alt="blokmap-snipe: a stick figure sniper aiming at a study desk" width="100%"></p>

A small Windows app that books your [Blokmap](https://blokmap.com) study seat for you the moment booking opens, even while you're asleep. The interface is in Dutch.

## Download

Get **`Blokmap.Reserveren.exe`** from the [latest release](../../releases/latest). It's one file of about 14 MB and there's nothing to install. Windows SmartScreen may warn you because the exe isn't signed: click *More info → Run anyway*.

The older Node version (v1.2, 92 MB, opens in an Edge window) is still on the [releases page](../../releases).

## How it works

1. Open the app and click **Inloggen op Blokmap**. The real Blokmap site opens inside the app; log in with your normal account. The app notices when you're in and takes it from there. It never sees your password.
2. Pick a location, one or more days that open at the same time, your time slots, any buddies and, if you like, up to six preferred zones (tables) in order.
3. Choose **Automatisch**. The app adds a Windows scheduled task that wakes the PC and starts it just before booking opens, plus a few backup starts. Or choose **In dit venster wachten** and leave the window open.
4. Click **Test of alles klaar staat** to check that everything is ready.

At opening time the app sends one request per day and keeps track of the waiting room and the lottery. If a slot is rejected, it tries once more. Your zone preference travels with each request the way the site sends it; if Blokmap refuses it, the app asks again without one. Your login and settings stay on your own PC in `%LOCALAPPDATA%\BlokmapReserveren`.

If Google or Microsoft refuse to sign you in inside the app, open **Lukt het niet?** on the login screen: you can log in through a separate Edge window or paste your cookies by hand.

## Requirements

- Windows 10 or 11 with the WebView2 runtime. Windows 11 has it built in, and so does an up-to-date Windows 10.
- Microsoft Edge only for the fallback login.
- At opening time the PC must be on and online, so don't let it sleep or hibernate.

## Build from source

Requires Rust (stable, MSVC toolchain). The tests are Node scripts (Node 20 or newer) that drive the exe against a local mock of Blokmap.

```
cd app
cargo build --release             # writes target\release\blokmap-reserveren.exe
cargo build                       # debug build, used by the tests by default
node test/run-test.cjs simple     # booking engine against the mock
node test/ui-test.cjs             # the real window from login to result
```

Set `APP_EXE` to test another exe. The source is in `app/src`: `engine.rs` is the booking engine, `api.rs` the Blokmap client, `win.rs` the scheduled task and keep-awake, and `ui/` the window (egui).

*Not affiliated with Blokmap. Only book seats you'll actually use: a no-show earns you a strike.*
