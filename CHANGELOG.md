# Changelog

All notable changes to Blokmap Reserveren. Download any version from the [releases page](https://github.com/Maxikozie/blokmap-snipe/releases). Versions follow `MAJOR.MINOR` (a patch number is added for bug-fix-only releases).

## [2.7.1] - 2026-12-15

The Incheckwacht also releases series you booked with buddies.

- **Incheckwacht**: on *Waarschuwen en vrijgeven* a series you booked together with buddies is now released like any other: the warning first, then the first block if you have not checked in. The app only ever cancels your own reservation; Blokmap's docs say your buddies keep theirs.
- *Mijn reservaties*: a series the Incheckwacht does not release says *geen vrijgave*; the reason is in the tooltip.

## [2.7] - 2026-12-15

A quieter window: much less text, icons instead of words.

- Most of the explanation under buttons and headings is gone, and so are the small *i* tips and the warnings that kept repeating. Where a control needs a word of explanation, it is a tooltip now; the full story stays in *Hoe werkt het?*.
- Buttons that were sentences are now one word or an icon with a tooltip: *Testen*, *Plannen*, *Start*, *Nieuw*, *Volgen*, *Stop*. In *Mijn reservaties* a bin cancels and a door with an arrow is *Ik vertrek vroeger*. The top bar uses icons for logging out, help and updating (a download arrow appears when a new version is out).
- Step 3 shows the start choice as two tiles with an icon, *Automatisch* and *In dit venster*; the test is the *Testen* button below them.
- *Mijn reservaties* puts the times of a series first, then location, zone and seat. The Incheckwacht's line for a series is one short sentence with a bell, for example *Niet ingecheckt? Blok 13:00–14:30 vrij om 13:25*.
- The login screen is one button. The other ways to log in (*Andere manieren*: an Edge window or cookies) take a few short steps instead of long instructions.

## [2.6.1] - 2026-12-15

The Incheckwacht now releases one block at a time, and cancelling starts with nothing ticked.

- **Incheckwacht**: *Waarschuwen en vrijgeven* now cancels only the first block of a series you did not check in for, not the whole series. The blocks after it stay booked and form a series of their own, with a check-in around the start of the next block and a new warning before that one closes. The warning and the notification name the block that is released.
- **Annuleren** in *Mijn reservaties* starts with no block ticked, because you usually want to cancel only a few. *Alle blokken* ticks them all at once (and *Geen blokken* clears them). *Ik vertrek vroeger* still ticks all later blocks.

## [2.6] - 2026-12-15

Your own reservations in the app, and a reminder before check-in closes.

- **Mijn reservaties.** A third tab shows your reservations for this week and next, wherever you made them, grouped per series of back-to-back blocks, with zone, seat, buddies, state and until when you can check in. When the app cannot be sure of that time, it shows the earliest possible one and says so. *Annuleren* cancels one or more blocks, until each block ends. *Ik vertrek vroeger* appears once you are checked in and cancels the blocks of that series that have not started yet, the way the site does it. The app only sends your own reservations (whether that also affects a buddy's seat is not known) and reads the list again afterwards to show what is really gone.
- **Incheckwacht** (off unless you switch it on), on the same tab. *Waarschuwen*: about 15 minutes before a series' check-in closes, a Windows notification reminds you to scan your QR code or to cancel. *Waarschuwen en vrijgeven*: the same warning, and if you have still not checked in 3, 5 or 10 minutes (your choice) before check-in closes, the app cancels the series so someone else can have the seat a little sooner. The warning always comes first, at least 2 minutes before the release, and says when the release will happen; the app never releases earlier, and without a warning that Windows accepted it releases nothing (the app cannot tell whether *Niet storen* hid it). The app reads your reservations again seconds before it acts and does nothing if a block is checked in. *Niet vrijgeven* stops the app from releasing one series; you still have to check in on time, or Blokmap marks you absent. *Toch vrijgeven* undoes it, with a new warning first. If cancelling fails three times or would come too late, a notification asks you to cancel or check in yourself; if it only partly works, you hear that at once.
- The Incheckwacht never cancels a series you booked with buddies, or one where something is uncertain (when check-in closes, a later block's zone settings, a row of that day it could not read). Those only get the warning. A zone without check-in has nothing to guard. When it does not know until when you can check in, it never releases and sends one notification, *Einde check-in niet gekend*, once the series has started. It cannot check in for you.
- The Incheckwacht works while the app runs, or when Windows starts it, and then reads all your reservations for this week and next by itself, also those made on blokmap.com or your phone. With *Ook als de app gesloten is* (on by default) it keeps one Windows task, `BlokmapReserverenWacht`, that starts the app minimised and wakes the PC shortly before each of its moments: a warning, a release, the check for a missed check-in, or the start of a series whose end of check-in it does not know. Started that way, the app closes again by itself when nothing is due within 30 minutes and no notification was shown in the last 10 minutes, unless you opened its window. The task is removed when nothing is pending, when you switch the Incheckwacht off and when you log out. If Blokmap does not answer, it retries, quickly at first and then once a minute. The idea comes from a fork by [@isaacvandevelde](https://github.com/isaacvandevelde); this version is a rewrite.
- A notification when a planned booking is done: *Reservatie klaar: 3/3 blokken* with the location and days and a reminder to check in, *Reservatie in behandeling* when nothing is confirmed yet, or *Reservatie mislukt*. None when you stop the booking yourself.
- Blocks that were rejected are one click away from *Vrije plaatsen*: *Volg deze blokken bij Vrije plaatsen* fills in the location, the days and exactly those blocks. You still press start.
- **Vrije plaatsen**: the *Gereserveerd* notification says until when you can check in (the earliest possible time), or that you are already checked in for that series; otherwise it points to *Mijn reservaties*. A block you cancelled in the app, or that the Incheckwacht released, is not booked or announced again until it ends; choosing it again when you start watching undoes that. A block you cancel on blokmap.com is not skipped.
- *Hoe werkt het?* now explains check-in correctly: you scan a QR code on site, once per series of back-to-back blocks; each zone sets the check-in period, usually until 30 minutes after the start; a missed check-in in a zone with check-in makes the reservation *Afwezig* and frees the seat for the rest of the series. The old answer about "a strike per block" was not backed by anything Blokmap publishes and is gone. New entries explain the Incheckwacht, cancelling, and why the app cannot check in for you.
- For contributors: [`docs/`](https://github.com/Maxikozie/blokmap-snipe/blob/main/docs/README.md) describes the Blokmap API, the life of a reservation and the app's architecture, and [CONTRIBUTING.md](https://github.com/Maxikozie/blokmap-snipe/blob/main/CONTRIBUTING.md) explains how to build, test and send a change.

## [2.5] - 2026-12-09

A notification when a seat frees up, and a calmer window.

- **Vrije plaatsen.** A new screen for blocks that are full. Pick a location, days, blocks and a time window; the app reads Blokmap's public seat counts about once a minute and shows a Windows notification as soon as a seat is free. Click the notification to bring the app to the front. Blocks you already have a reservation for are skipped.
- Around the moment unclaimed reservations lapse, the app looks every 10 seconds. That moment is the end of the check-in period after each block starts (for example 9:20 or 9:30 for a 9:00 block, depending on the library), not only in the morning.
- **Meteen reserveren** (optional): the app books the seat itself the moment it is free, with your zone preference, and tells you how it went. Only switch it on for blocks you will attend: if you do not check in, Blokmap marks you absent. Without it the app only reads and never sends a reservation.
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
