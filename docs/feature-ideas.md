# Feature ideas

What came out of the research into Blokmap in December 2026 (see [blokmap-api.md](blokmap-api.md) and [reservations-and-check-in.md](reservations-and-check-in.md)): what v2.6 builds, what could come later, and what this project will not build. The ideas were weighed for three things: what a student gains, what other students lose or gain, and what the code can do safely with what is actually known about Blokmap.

## What v2.6 builds

### Mijn reservaties

A third tab with your upcoming reservations for this week and next, wherever you made them (the app, the site, or a buddy who booked for you). Reservations are grouped per series, with location, times, zone, seat, buddies, state and the check-in window. From there you can:

- **Annuleren**: cancel one or more blocks of a series, until each block ends;
- **Ik vertrek vroeger**: once you are checked in, cancel the blocks of the current series that have not started yet, as the site does.

Why: until now the app sent people to blokmap.com to cancel. Cancelling early is the one action that gives seats back while other students can still plan around them, and Blokmap asks for it. The app cancels only the user's own rows and reads the list again afterwards to confirm what is gone.

### Incheckwacht

An opt-in guard with three settings: **Uit** (the default), **Waarschuwen**, and **Waarschuwen en vrijgeven**.

- *Waarschuwen*: 15 minutes before a series' check-in window closes, if you have not checked in, a Windows notification reminds you to scan or to cancel. If the window closes less than 15 minutes after the anchor (the start of the series, or the booking moment for a seat booked after the start), the warning comes at the anchor. When the anchor is not certain, both times are counted from the earliest possible end of check-in. Normally once per series; a second warning only comes to announce a release that no shown warning announced yet (after switching modes, after *Toch vrijgeven*, after choosing a setting that would release earlier, or when the notification could not be shown).
- *Waarschuwen en vrijgeven*: the same warning, and if you still have not checked in 3, 5 or 10 minutes (your choice) before the window closes, the app cancels the first block of the series so the seat goes back a little earlier; the later blocks stay and are guarded as a new series. The release never comes earlier than halfway between the anchor and the close of check-in, and never less than 2 minutes after a warning that announced it; when that no longer fits more than 20 seconds before the window closes, the app only warns. It never releases before the time a shown warning announced. *Niet vrijgeven* stops the app from releasing a series; Blokmap still marks it `Absent` if nobody checks in.
- Before the `DELETE` the app checks every condition again on a read of at most 10 seconds old, using Blokmap's clock, and stops if any block is `Present`. It cancels exactly one block, the first `Created` block of that series that has not ended, reads the list again, and only reports as released what is really gone. After 3 failed attempts, or when an announced release can no longer be done in time, a notification tells the user to cancel or check in themselves.
- It does not release a series with buddies, a later block in a zone whose check-in settings are unknown, a series whose check-in deadline it cannot be sure of (no `createdAt`, and not seen by the app before the block started), or a series next to a row of that day it could not read or does not understand. Those only get the warning. A zone without check-in gets nothing. When the end of check-in of the first block is unknown (zones unreadable, or a first block without check-in followed by one that may need it), there is no warning and no release: the guard reads more often around the start and sends one notice, *Einde check-in niet gekend*, if it still does not know once the series has started.
- A minute after a window closes, a series the guard warned about that turned `Absent` gets one "Check-in gemist" notification. The app never acts on it.
- The guard works only for the account that switched it on and only with a valid login; logging out switches it off.
- *Ook als de app gesloten is* (on by default) keeps one Windows task, `BlokmapReserverenWacht`, 90 seconds before the next moment the guard acts on: a warning, a release, the read that checks for a missed check-in, or the start of a series whose end of check-in is unknown. Started that way, the app opens minimised and closes again by itself when nothing is due within 30 minutes and no notification was shown in the last 10 minutes.
- It only works while the app runs or Windows starts it. It then reads all of the user's reservations for this week and next itself, also those made on blokmap.com or on a phone; the tab does not have to be opened.

Be honest about the gain. Other students get the seat back only minutes earlier than when it lapses by itself. For the student, the release turns a recorded missed check-in into a cancellation, but nothing is known about how either is counted (see [section 7](reservations-and-check-in.md#7-penalties-and-blacklists)). The app must not promise that it avoids penalties. The idea comes from a fork by GitHub user isaacvandevelde; v2.6 is a rewrite.

### Smaller pieces

- A notification when a planned booking finishes: how many blocks succeeded and a reminder to check in, or that nothing is confirmed yet.
- One click from rejected blocks on the result screen to *Vrije plaatsen*, with exactly those blocks filled in. The user still presses start.
- The watcher's "Gereserveerd" notification names the check-in deadline.
- The watcher neither books nor announces a block the user cancelled or the Incheckwacht released, until its end or until the user picks it again when starting a watch.
- The FAQ states the check-in rules from [reservations-and-check-in.md](reservations-and-check-in.md): one check-in per series, the window per zone, what a missed check-in does, no strike per block.

## What could come later

| Idea | What it would do | Why it waited |
|---|---|---|
| **Travel time for "Meteen reserveren"** | The watcher only books a freed seat in a block that is already running if you can still reach the location before check-in closes; otherwise it only notifies. | Proposed for v2.6 but left out of its scope. It relies on the check-in anchor rule, which is only inferred for the server. |
| **Morning notice** | Once a day, before your first series: "Kom je niet? Annuleer nu." | Proposed for v2.6 but left out of its scope. It is the warning that frees seats while others can still use them, so it is a good next step. |
| **Plan zoals vorige week** | Fill the planning steps with last week's location, weekdays, blocks, buddies and zones, moved to the next opening moment. The user still presses start. | Opening times change in holidays and exam weeks and must be matched by weekday and time, not by id. Showing the next release moment needs `/windows`, and it is not known whether that route is public. |
| **Watcher retries your own rejected row** | When a seat frees in a block the lottery rejected, retry the existing reservation (requeue) instead of creating a new one, keeping buddies and zone order. | Only worth it if a new request over a rejected row fails, which is not known ([open question 8](reservations-and-check-in.md#open-questions)). A fresh request already works in most cases. |
| **"Opnieuw proberen" in Mijn reservaties** | The site's retry button for rejected blocks, on a click. | Not needed for the first version of the tab. It must stay manual. |
| **Blokmap's e-mail reminder** | Show and change Blokmap's own reminder setting, a backup for when the PC is off. | It changes an account setting, so it needs care: only on a click, after showing the current value. For now the FAQ can point to the setting on blokmap.com. |
| **Exclusive seats in the "free" test** | Count institution-only seats for students who belong to the location's institution, as the site does. | Needs the user's institutions and a careful check against the site's rule. Today the watcher may call a block full while the site shows room for such students. |

Other gaps that nobody has weighed yet: personal study statistics, managing buddies in the app, recent locations, and a calendar export built locally from Mijn reservaties.

## What this project will not build

| Idea | Why not |
|---|---|
| **Automatic check-in or faked presence** | It is fraud against the library and defeats the reason check-in exists. It is also not possible: the code is signed, and only staff can change a reservation's state by hand. It would put users at risk of a blacklist that does not expire, and betray the trust users give an app that holds their login. The app never sends anything that checks in. |
| **Probing availability by reserving** | A reservation made to see whether there is room takes a seat from someone else, even if it is cancelled a minute later. The public seat counts answer the question without that. |
| **Booking on autopilot** (the same plan every week, unattended) | It books blocks nobody may use, at the moment seats are scarcest, and together with Incheckwacht it would turn into "book everything, release what you do not need". It also runs unattended on a single-use refresh token. Every booking needs a plan or a watch that the user started. |
| **Over-booking as a safety net** (extra blocks or locations, the extras cancelled later) | It pushes other students into `Rejected` in the lottery, and the extras come back minutes before they lapse, when nobody can use them. The engine and the watcher never book outside the plan. |
| **Automatic retry loops** (reclaim lapsed blocks, keep retrying rejected ones) | It re-reserves seats for someone who is demonstrably not there, and repeated writes are exactly what the site avoids by hiding retry when a block is full. Retries stay limited: once after the lottery, in the watcher only when the counts show a free seat, otherwise only on a click. |
| **Seat hand-off or cancel-and-rebook** (cancel at a set second while a friend books the seat, or to move to a better seat) | It is queue-jumping. Cancel actions are never timed to the second and never paired with a booking. |
| **Live updates over the WebSocket** | A new dependency, an unverified protocol, and it only gains seconds on a result that is already decided. Polling the user's own list is enough. |
