<p align="center"><img src="docs/banner.svg" alt="blokmap-snipe: a stick figure sniper aiming at a study desk" width="100%"></p>

A small Windows app that books your [Blokmap](https://blokmap.com) study seat for you the moment booking opens, even while you're asleep. The interface is in Dutch.

## Download

Get **`Blokmap.Reserveren.exe`** from the [latest release](../../releases/latest). There's nothing to install. Windows SmartScreen may warn you because the exe isn't signed: click *More info → Run anyway*.

## How it works

1. Open the app and log in to Blokmap with your normal account.
2. Pick a location, one or more days that open at the same time, your time slots and any buddies.
3. Click **Automatisch**. The app adds a Windows scheduled task that wakes the PC and starts it just before booking opens, plus a few backup starts.
4. Click **Test of alles klaar staat** to check that everything is ready.

At opening time the app sends one request per day and keeps track of the waiting room and the lottery. If a slot is rejected, it tries once more. Your login and settings stay on your own PC in `%LOCALAPPDATA%\BlokmapReserveren`.

Needs Windows 10/11 with Microsoft Edge. At opening time the PC must be on and online, so don't let it sleep or hibernate.

## Build from source

Requires Node 24.

```
cd app/tools && npm install && cd ..
node build.cjs                    # writes the exe to "Blokmap Reserveren/" in the repo root
node test/run-test.cjs simple     # runs the booking engine against a local mock
```

*Not affiliated with Blokmap. Only book seats you'll actually use: a no-show earns you a strike.*
