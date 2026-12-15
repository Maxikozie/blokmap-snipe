# Reservations and check-in

Unofficial and reverse-engineered; last verified 2026-12-14. The labels in italics say how each statement is known; see [README.md](README.md). The requests behind this page are in [blokmap-api.md](blokmap-api.md).

A word on "block": Blokmap's interface calls one bookable opening time a *tijdsblok*, and calls a run of back-to-back reservations a *blok* as well. This page says **block** for one opening time and **series** for a run of contiguous blocks.

## 1. The opening moment

A location's opening times are bookable from the moment in their `reservableFrom` field *(used by the app in production)*. Many locations release them in batches: a location picks up to one moment per weekday, for example Monday 09:00, and at each moment the opening times from the day after it up to the day of the next moment become bookable. A setting can push that limit a number of weeks further ahead. A location without such moments has everything bookable at once *(stated in the Blokmap docs)*.

This app is built around that moment: it plans one booking request per day and sends it when the waiting room opens *(used by the app in production)*.

## 2. Waiting room and lottery

Some locations open a **waiting room** a few minutes before each moment, 15 minutes by default. The length is the location's `waitingRoomPeriod` *(used by the app in production; the default is stated in the Blokmap docs)*.

- A reservation made while the waiting room is open gets the state `Queued` *(stated in the Blokmap docs)*.
- At the moment itself, the seats are drawn at random among everyone in the waiting room, so a faster click gives no advantage. A group that books together with buddies is drawn as one unit. After the draw it is first come, first served *(stated in the Blokmap docs)*.
- The site shows a countdown to the draw: the first release moment after the reservation's `createdAt` *(seen in the site bundle)*. How the server orders the draw is not visible from outside.

Outside a waiting room a new reservation is `Pending` while Blokmap looks for a seat, usually for a few seconds. Either way it ends up `Created` (you have a seat) or `Rejected` (no seat) *(stated in the Blokmap docs; seen in the site bundle)*.

### How a seat is chosen

Contiguous blocks on the same day are booked as a whole or rejected as a whole: you never get the morning of a series without the afternoon *(stated in the Blokmap docs)*. For each series Blokmap looks, in this order, for: the same seat as a reservation you already have right before or after; the zone your buddies are in; a zone where the whole group keeps one seat for the whole series; your preferred zones in your order; any other zone. If no single seat is free for the whole series, Blokmap can split it over two seats; you then move once, without checking in again *(stated in the Blokmap docs)*. A split series can be retried as "Zoek één stoel" while it has not started *(stated in the Blokmap docs; seen in the site bundle)*.

## 3. States

There are exactly six states *(used by the app in production; the complete list is seen in the site bundle)*. There is no `Cancelled` or `Expired` state: a cancelled reservation is deleted, and "ended" is only a label the site shows once the block's end has passed *(seen in the site bundle)*.

| State | Site label (nl) | Meaning |
|---|---|---|
| `Pending` | Wachtend | Blokmap is still looking for a seat. Usually a few seconds. |
| `Queued` | Wachtzaal | Made in the waiting room; waits for the draw. |
| `Created` | Aangemaakt (the docs say *Bevestigd*) | You have a seat and have not checked in. |
| `Rejected` | Afgewezen | No seat, or a manager rejected it. Can be retried while the block has not ended. |
| `Present` | Aanwezig | Checked in by scanning, or set by a manager. |
| `Absent` | Afwezig | No check-in within the window, or set by a manager. |

`Created` and `Present` hold a seat; `Pending` and `Queued` are still undecided *(seen in the site bundle)*. A reservation only turns `Absent` by itself in a zone with QR check-in (`isReservationScannable`); in other zones it stays `Created` unless a manager changes it *(stated in the Blokmap docs)*.

## 4. Contiguous series

You check in **once per series of contiguous reservations**, not once per block. One check-in at the start of a series confirms all the blocks that follow. A gap, for example a lunch break, starts a new series that needs its own check-in *(stated in the Blokmap docs)*.

The site's own code builds a series from your `Created` and `Present` reservations: same location, same day, and each block's `endTime` equal to the next block's `startTime` *(seen in the site bundle)*. A series counts as checked in when any of its rows is `Present` *(inferred from the one-check-in rule; this is what the app uses from v2.6)*.

Example: 09:00–10:30, 10:30–12:30 and 13:30–17:00 on one day are two series. You check in around 09:00 and again around 13:30. Forget the second scan and the afternoon becomes `Absent` *(the Blokmap docs give a similar example)*.

## 5. The check-in window

Each zone sets how long before and after the start check-in is possible: `reservationScanPeriodStart` and `reservationScanPeriodEnd`, in seconds, 30 minutes each by default, at most 2 hours before and 6 hours after *(seen in the site bundle; stated in the Blokmap docs)*.

The site computes the window it shows like this *(seen in the site bundle)*:

```
anchor = the later of (the first block's start, the first block's createdAt)
window = from anchor - reservationScanPeriodStart  to  anchor + reservationScanPeriodEnd
```

using the zone of the first block of the series. The site shows no window for zones without QR check-in or once you are `Present`.

- A series booked in advance, starting 09:00, with the default settings: check in between 08:30 and 09:30.
- A seat booked at 10:10 in a block that started at 10:00: the anchor is 10:10, so check-in stays open until 10:40.

That a reservation turns `Absent` when its check-in period passes is *stated in the Blokmap docs*. That the server uses exactly this anchor, including the `createdAt` part, and one deadline per series is *inferred*: the site shows this window to students, but nobody has watched the server apply it. The app uses the formula with that caveat.

## 6. When the window is missed

- The reservation becomes `Absent` and the seat is freed **for the rest of the series**, so other students can book it *(stated in the Blokmap docs; the site's own text says the same, seen in the site bundle)*.
- Still coming? The site tells you to scan anyway. A late scan gives you your old seat back if it is still free, or another one if there is room; otherwise you can scan again later *(seen in the site bundle)*.
- A manager on site can set you to `Present` by hand, for example if you have no smartphone *(stated in the Blokmap docs)*.
- An `Absent` block that has not started yet can be retried like a rejected one *(seen in the site bundle)*.

A student scans a signed code on site; a client cannot check in. This app does not try, and it never will.

## 7. Penalties and blacklists

What is known, and nothing more:

- **Penalty points are announced, not built.** Blokmap's manager docs (updated in December 2026) say penalty points are still in development and managers can neither set nor see them *(stated in the Blokmap docs)*.
- **Missed check-ins are recorded.** Blokmap already records when a student does not check in for a reservation in a zone with QR check-in, and that record counts for the whole platform, not one location *(stated in the Blokmap docs)*. A student has no way to see that record: the student's own statistics contain no absence count *(seen in the site bundle)*.
- **Warnings.** The site warns that repeated absences can lead to being excluded from reserving *(seen in the site bundle)*, and the docs say some locations can block students who regularly do not show up or come late *(stated in the Blokmap docs)*.
- **Blacklists are set by hand.** A location manager can put a profile on the location's blacklist, and an organisation can do the same for all its locations. A blacklisted student cannot make new reservations there; existing reservations stay. A blacklist does not expire by itself; a manager lifts it *(stated in the Blokmap docs)*. Creating a reservation then fails with `AuthAclViolation`, which the site shows as "Je bent buitengesloten voor deze locatie" *(seen in the site bundle)*.
- **Late cancelling has no documented penalty.** Neither the site nor the docs mention a deadline or a sanction for cancelling, and the docs ask students to cancel as soon as they know they will not come *(stated in the Blokmap docs)*. How a cancellation after the block has started is recorded is not known.

Keep the app's texts within these facts: no "strike per block", and no promise that an action avoids a penalty.

## 8. Buddies

- A student can book for up to 5 accepted buddies at once, so a group of at most 6 *(stated in the Blokmap docs; seen in the site bundle)*. The request carries their profile ids in `friendIds`.
- Only the new blocks of that request are booked for the buddies; earlier reservations stay yours alone. The group is placed in one zone as long as there is room, with seat numbers close together. A buddy group goes before your zone preference *(stated in the Blokmap docs)*.
- Blokmap books only if it can book for everyone. If a buddy already has a reservation at that time (`FriendReservationDuplicate`) or is blacklisted at the location, nothing is booked *(stated in the Blokmap docs; seen in the site bundle)*.
- **Every buddy gets reservation rows of their own**, on their own profile, and checks in with their own account. Each row lists the whole group in `group`, with who made the request *(stated in the Blokmap docs; seen in the site bundle)*.
- A buddy who was rejected while others got a seat retries from their own profile *(stated in the Blokmap docs)*.
- **Cancelling in a group.** The docs say each buddy can cancel their own reservation without anything changing for the others *(stated in the Blokmap docs)*. The site's code only ever deletes the ids of the user's own rows *(seen in the site bundle)*. This project has not verified the docs' statement against the server, so the app treats it as unknown: it cancels only the user's own rows and says so in the confirmation. Since v2.7.1 the Incheckwacht also releases a series that has buddies, again with only the user's own row.

## 9. Cancelling and leaving early

- A reservation can be cancelled until its block **ends**, also after it has started, whatever its state *(stated in the Blokmap docs; seen in the site bundle)*. Ended reservations cannot be cancelled in the site.
- Cancelling deletes the reservation and frees the seat for others. It cannot be undone *(stated in the Blokmap docs)*. Cancel a whole series by sending all its ids.
- **Leaving early** ("Ik vertrek vroeger"): when you are checked in and later blocks of the current series still have to start, those later blocks are cancelled. The block you are in stays. The site only offers it in that situation *(stated in the Blokmap docs; seen in the site bundle)*.
- Blokmap's request to students is plain: check in on time, or cancel in advance if you cannot come, so someone else can use the seat *(seen in the site bundle)*.

## Open questions

Only the live server can answer these. They need a real account, so they are the account owner's call. The safest way to answer them is to watch blokmap.com's own requests in the browser's developer tools while acting on your own reservations, not to point a development build at the real server.

1. **Cancel response.** Does `DELETE /api/reservations` answer 204 or 200, and with what body? What comes back for an ended block, an unknown id, or someone else's id? Is a list of several ids all-or-nothing?
2. **Buddies and cancelling.** When the requester cancels, do the buddies' rows really stay, as the docs say? And the other way round?
3. **The server's check-in deadline.** Does the server use `max(start, createdAt) + reservationScanPeriodEnd`, counted from the first block of a series? Do all later blocks of the series turn `Absent` at that one deadline?
4. **Timing of `Absent`.** Is it written on the second, or by a periodic job with some delay?
5. **States after one scan.** Are the later blocks of a series `Present` at once, or `Created` until they start?
6. **What a late cancel counts as.** Does a cancellation after the start (before the deadline) count only as a cancellation, or also in an absence or missed-check-in record? A probe cannot settle this; it needs an answer from Blokmap.
7. **Requeue timing.** Does a retry of a `Rejected` reservation in a block that is not full become `Created` within seconds, or wait for the next release moment?
8. **A new request over a rejected row.** Does a fresh create for a block where you already have a `Rejected` row fail, succeed, or add a second row?
9. **Rate limits and token lifetimes.** Are there limits on reading your own reservations once a minute? How long do the access and refresh tokens live?
10. **Zone settings in practice.** Do `isReservationScannable` and the check-in periods match what happens on site at the locations students use? Are there scannable zones where staff check people in by hand?
11. **Penalty points.** When they arrive: what earns one, does a late cancellation count, and will a student be able to see them?
12. **Release moments.** Does `GET /api/locations/{loc}/windows` answer without a login? (One harmless request settles this; see [blokmap-api.md](blokmap-api.md#2-harmless-requests-without-a-login).)
