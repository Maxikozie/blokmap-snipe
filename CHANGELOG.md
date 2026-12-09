# Changelog

All notable changes to Blokmap Reserveren. Download any version from the [releases page](https://github.com/Maxikozie/blokmap-snipe/releases). Versions follow `MAJOR.MINOR` (a patch number is added for bug-fix-only releases).

## [2.5] - 2026-12-09

A notification when a seat frees up, and a calmer window.

- **Vrije plaatsen.** A new screen for blocks that are full. Pick a location, days, blocks and a time window; the app reads Blokmap's public seat counts about once a minute and shows a Windows notification as soon as a seat is free. Click the notification to bring the app to the front. Blocks you already have a reservation for are skipped.
- Around the moment unclaimed reservations lapse, the app looks every 10 seconds. That moment is the end of the check-in period after each block starts (for example 9:20 or 9:30 for a 9:00 block, depending on the library), not only in the morning.
- **Meteen reserveren** (optional): the app books the seat itself the moment it is free, with your zone preference, and tells you how it went. Only switch it on for blocks you will attend: a no-show earns you a strike. Without it the app only reads and never sends a reservation.
- The app has to stay open while it watches; minimised is fine. Closing it stops the watch (it asks first). If the window starts later, Windows starts the app at that time, minimised.
- **Planning in three steps**: *Waar en wanneer*, *Extra* (buddies and zones, can be skipped) and *Starten*, with one main button per screen. Tabs at the top switch between *Reserveren* and *Vrije plaatsen*.
- Less text on screen: explanations moved to *Hoe werkt het?* and to tooltips. The follow-up screen got the same clean-up.
- **Light or dark** with one click in the top bar (it follows Windows until you choose), and a GitHub button that opens this repository.
- Your Blokmap login is now stored encrypted on disk (Windows DPAPI, tied to your Windows account). An existing login is converted on the first start, so you stay logged in after updating.

## [2.4] - 2026-12-08

Updates from inside the app.

- **One-click updates.** When a new version is out, the top bar shows *Bijwerken naar …*. The app downloads the new exe from the GitHub release, checks it against the release's SHA-256, puts it in place of the old one and restarts. Your login, settings and scheduled plan stay as they are, so you no longer have to plan again after updating. Not possible while a booking is running.
- The version check asks GitHub only which release is the latest; nothing about you is sent. Turn it off under *Hoe werkt het?*.
- *Hoe werkt het?* now shows the app's version, with a link to what's new.
- Every release now includes `SHA256SUMS.txt`.
- The exe carries proper version and copyright details, and the project is now MIT licensed.
- Releases are set up to be code signed through SignPath (see the [code signing policy](CODE_SIGNING_POLICY.md)).

## [2.3] - 2026-12-08

- **Floor plan.** Under *Voorkeur voor een zone?* you see the library's floor plan from Blokmap with every zone drawn on it. Click zones on the plan or in the list; libraries with several floors get a button per floor, and *Groter tonen* opens the plan full screen.
- **At most 5 study buddies**, like on the site.
- The exe is built on GitHub Actions straight from the source in this repository.

## [2.2] - 2026-12-08

- New look: neutral black and white design, colour only where it means something, the Geist typeface built in, and a matching dark mode. Booking works the same.

## [2.1] - 2026-12-08

- **Zone preferences.** Pick up to 6 zones (tables) in order of preference, the way Blokmap's new *Voorkeur voor een zone?* step works. A preference can never cost you a seat: if Blokmap refuses it, the app asks again without one.
- *Test of alles klaar staat* shows and tests your zone preference.

## [2.0] - 2026-12-06

- Full rewrite in Rust: one exe of about 14 MB instead of 92 MB, with its own window.
- Login happens inside the app on the real Blokmap site.
- Planning is one screen. The booking engine, scheduled task and keep-awake work as in 1.2; login and settings carry over.

## [1.2] - 2026-12-06

- Book several days in one plan, as long as they open at the same time; one request per day.
- Since 1.1: five scheduled starts around opening time (−10, −5, −2, +3 and +8 min).
