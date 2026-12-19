# The Blokmap API, as a student-side client sees it

Unofficial and reverse-engineered; last verified 2026-12-19. See [README.md](README.md) for what that means and for the meaning of the labels in italics:
*used by the app in production*, *seen in the site bundle*, *stated in the Blokmap docs*, *stated in the API description*, *probed without login*, *observed with a login* and *inferred*.

Blokmap publishes a machine-readable description of this API at `https://blokmap.com/api/openapi.json` (a readable version is at `https://blokmap.com/api/scalar`). Look there first for a route or a field; [the last section](#1-read-the-api-description) says how far to trust it.

This page covers only what a student's own client does or could reasonably do: read public availability, manage your own session, and read, make, cancel and retry your own reservations. Staff and institution features are left out on purpose. All ids, names, dates and tokens in the examples are made up.

The code that implements this is `app/src/api.rs`. The tests run against `app/test/mock.cjs`, a fake Blokmap that follows the contracts below.

## Base URLs and requests

| What | URL | Known from |
|---|---|---|
| Main API | `https://blokmap.com/api` | *used by the app in production* |
| Login and token refresh | `https://auth.blokmap.com/api` | *used by the app in production* |
| WebSocket for live reservation updates | `wss://blokmap.com/api/ws` | *seen in the site bundle*; the app does not use it |

The app can point both at the mock with the environment variables `BLOKMAP_API` and `BLOKMAP_AUTH`.

Every request the app sends carries `Accept: application/json`, `Content-Type: application/json`, `Origin: https://blokmap.com` and `Referer: https://blokmap.com/`. Authenticated requests add a `Cookie` header and nothing else: there is no `Authorization` header *(used by the app in production; the site's client also authenticates with cookies only, seen in the site bundle)*. The main API looks only at the `blokmap_access_token` cookie *(stated in the API description; observed with a login on 2026-12-19: reads succeed with that cookie alone)*.

Query arrays are written with brackets, for example `openingTimeStatsIncludes[]=stats` *(used by the app in production)*.

Times: `startTime` and `endTime` are wall-clock times in Brussels, as `"HH:MM"` or `"HH:MM:SS"`; the app accepts both and uses the first five characters. `startsAt`, `endsAt`, `createdAt` and `reservableFrom` are ISO 8601 instants in UTC *(used by the app in production)*. Durations such as `waitingRoomPeriod` or `reservationScanPeriodEnd` are two-element arrays whose first element is a number of seconds, for example `[1800, 0]`; the app reads only the first element *(used by the app in production; that the second element is a sub-second part is inferred)*.

Ids: locations, zones and opening times have numeric ids; profiles and reservations have UUID strings *(used by the app in production; the UUID type of reservation ids is seen in the site bundle)*.

The `Date` header of any response gives the server's clock. The app measures its clock offset from it before an opening moment *(used by the app in production)*.

## The session

### Cookies

A login leaves three cookies that the app keeps: `blokmap_access_token`, `blokmap_refresh_token` and `connect.sid` *(used by the app in production)*. The two tokens are JWTs; the app reads their `exp` claim to know when they run out instead of assuming a lifetime *(used by the app in production)*. The access token is short-lived (minutes) and the refresh token lasts much longer *(used by the app in production)*. On 2026-12-19 the access token lived 10 minutes and the refresh token 7 days, counted from the last refresh *(observed with a login, from the `iat` and `exp` claims)*. So a login that is not used for a week is gone, and the app's check before planning ("Je login blijft geldig tot …") matters for a booking more than a week ahead. Blokmap can change these lifetimes; keep reading `exp`.

The app logs in by showing the real Blokmap login inside a WebView2 window and taking the cookies once the user is in; it never sees a password *(used by the app in production)*. The site's single sign-on starts at `https://auth.blokmap.com/api/sso/{provider}` *(seen in the site bundle)*. The app stores the cookies encrypted with Windows DPAPI in its data folder. Never log or print a cookie or token value.

### Refreshing

```
POST https://auth.blokmap.com/api/token/refresh
Cookie: blokmap_access_token=...; blokmap_refresh_token=...; connect.sid=...
(no body)
```

A successful refresh answers 2xx with `Set-Cookie` headers that carry a new `blokmap_access_token` and a new `blokmap_refresh_token`. The app treats the refresh as successful only when a new access token is present, merges the new cookies into the old set and saves them *(used by the app in production)*. A refresh that fails with 5xx, 429 or 408 does not mean the login is gone; the app tries again later. Any other failure means the user has to log in again *(used by the app in production)*.

**The refresh token is single-use.** Each refresh replaces it, and the old one stops working *(used by the app in production)*. Three rules follow:

1. **401, then refresh, then retry once.** On a 401 from an authenticated call, refresh once and repeat the call once. A second 401 means the session has expired. The site does the same when the error body's `blokmapCode` is `InvalidAccessToken` or `MissingAccessToken` *(seen in the site bundle)*. The app only refreshes if the cookie file has not changed since it sent the failed call; if it has, another thread already refreshed and the app just retries with the new cookies *(used by the app in production)*.
2. **One refresh at a time.** Inside the app, refreshes are serialised; a caller that arrives during a refresh waits for its result instead of starting a second one. The refresh request gets a long timeout (45 s), because giving up after Blokmap has already rotated the token would lose the login *(used by the app in production)*.
3. **Two processes must never refresh the same cookie file, and a copy of the file must never be refreshed.** Both sides hold the same refresh token. Whoever refreshes first gets new tokens; the other side's token is now spent, its next refresh fails and it is logged out. If the spent copy was the real one, the user's real login is gone. The app runs as a single instance per data folder for this reason, and the test scripts use their own temporary data folder.

A refresh only happens when needed: before an opening moment the app refreshes only if the access token would expire before it is needed *(used by the app in production)*.

### Who am I

```
GET /api/auth/me            (cookie)
```

Returns the profile. The app reads `id`, `username`, `firstName` and `lastName` *(used by the app in production)*. The profile also carries the user's buddy code as `friendCode`, and institutions when asked for with `profileIncludes[]=institutions` *(seen in the site bundle)*. The other fields are `isAdmin`, `isFinalised`, `finalisation`, `avatar`, `state` (`Active` or `Disabled`), `profileType`, `createdAt`, `updatedAt`, `lastLoginAt` and `isImpersonated` *(stated in the API description; observed with a login on 2026-12-19)*.

```json
{ "id": "00000000-0000-4000-8000-00000000aaaa", "username": "student.example",
  "firstName": "Student", "lastName": "Example", "friendCode": "EXAMPLE1" }
```

## Locations

| Request | Auth | Known from |
|---|---|---|
| `GET /api/locations/search?language=nl&page=1&perPage=64&isReservable=true` | none | *used by the app in production*; the list is in `data` |
| `GET /api/locations/{loc}` | none | *used by the app in production* |
| `GET /api/locations/{loc}/ground-plans` and `.../ground-plans/{plan}/svg` | none | *used by the app in production* (floor plans) |
| `GET /api/locations/{loc}/windows` | none | *seen in the site bundle*; *probed without login* on 2026-12-19 |

From a location the app reads `id`, `name`, `city` and `waitingRoomPeriod` (the length of the waiting room before each opening moment) *(used by the app in production)*. The location also has `reservationWindowLength` (how many extra weeks ahead students can book) *(seen in the site bundle)* and `timezone`, for example `Europe/Brussels` *(probed without login)*. The app assumes Brussels time everywhere.

`/windows` lists the moments at which new opening times are released, as `[{ "id", "locationId", "weekday" (0-6), "startTime", "createdAt", "updatedAt", ... }]` *(seen in the site bundle; probed without login)*. `weekday` 0 is Monday *(probed without login: a location with moments on Wednesday and Sunday answered 2 and 6)*. The site uses it to show "Nieuwe reservaties vanaf …" and the time of the lottery. The app instead takes the opening moment from each opening time's `reservableFrom`, which is the release moment minus the waiting room: with a moment at 09:00 and a waiting room of 15 minutes, `reservableFrom` is 08:45 *(probed without login)*.

## Opening times and free seats

An opening time is one bookable block (the app's UI calls it a *blok*).

```
GET /api/locations/{loc}/opening-times?inWeekOf=2027-01-11&openingTimeStatsIncludes[]=stats
```

No login needed; read-only *(used by the app in production)*. Without `openingTimeStatsIncludes[]=stats` the answer is the same list without seat counts. `inWeekOf` is a date; the answer covers the week that contains it *(used by the app in production)*.

```json
[
  { "id": 5001, "day": "2027-01-12", "startTime": "09:00:00", "endTime": "12:30:00",
    "startsAt": "2027-01-12T08:00:00.000Z", "endsAt": "2027-01-12T11:30:00.000Z",
    "reservableFrom": "2027-01-11T08:00:00.000Z",
    "stats": { "sharedSeatCount": 120, "sharedOccupancy": 117,
               "exclusiveSeatCount": 0, "exclusiveOccupancy": 0,
               "nonReservableSeatCount": 30 } }
]
```

- `reservableFrom` is the moment booking opens for this block *(used by the app in production)*. It can be null *(seen in the site bundle)*; that this means "bookable now" is *inferred*.
- `stats` is per opening time and covers the whole location, not one zone *(inferred: an opening time belongs to all zones together, stated in the Blokmap docs)*. **Free = `sharedSeatCount - sharedOccupancy`**, never below zero; the app treats a missing `stats` object as "unknown", not as zero *(used by the app in production)*.
- The site calls a block full when occupancy is at least the seat count. For a student whose profile belongs to the institution that owns the location, the site adds `exclusiveSeatCount` and `exclusiveOccupancy` to both sides *(seen in the site bundle)*. The API description says the same: members of the location's institution sum both pools, everyone else sees only the shared pool, and `sharedOccupancy` includes institution members who overflowed into shared seats *(stated in the API description)*. The app only counts shared seats, so for such students it can call a block full while the site still shows room.
- Besides `inWeekOf` the route takes `day`, `startDate`, `endDate`, `time`, `sequenceId` and `zoneId` *(stated in the API description)*. The app only uses `inWeekOf`.
- `nonReservableSeatCount` is the number of seats you can walk into without a reservation *(seen in the site bundle; stated in the Blokmap docs)*.
- An opening time can also have a `sequenceId` *(seen in the site bundle)*; that it links opening times a manager created together is *inferred*.

The site itself never polls these counts; it refetches them after the user's own changes and when the page regains focus *(seen in the site bundle)*.

## Zones and their check-in settings

```
GET /api/locations/{loc}/zones
```

No login needed *(used by the app in production)*. A zone is a part of the location with its own seats and rules, often a reading room or a table.

```json
[
  { "id": 11, "locationId": 101,
    "name": { "nl": "Leeszaal 1", "en": "Reading room 1" },
    "seatCount": 40, "seatCountForInstitution": 0,
    "activeFrom": "2026-09-01", "activeUntil": null,
    "reservableFrom": "2026-09-01", "reservableUntil": null,
    "hasReservationSeatAssignment": true,
    "isReservationScannable": true,
    "reservationScanPeriodStart": [1800, 0],
    "reservationScanPeriodEnd": [1800, 0] }
]
```

| Field | Meaning | Known from |
|---|---|---|
| `name` | Translations object, sometimes a plain string | *used by the app in production* |
| `seatCount` | Seats in the zone | *used by the app in production* |
| `activeFrom`, `activeUntil`, `reservableFrom`, `reservableUntil` | Dates; a zone is usable on a day when it is active and reservable on that day. The end dates are exclusive. An empty `reservableFrom` means no reservations in this zone. | *used by the app in production*; exclusive end *stated in the Blokmap docs* |
| `hasReservationSeatAssignment` | Each reservation gets a seat number | *seen in the site bundle* |
| `isReservationScannable` | The zone uses QR check-in. Only in such zones does a reservation turn `Absent` by itself. | *seen in the site bundle*; *stated in the Blokmap docs*; the app reads it from v2.6 |
| `reservationScanPeriodStart` | How long before the anchor check-in opens, `[seconds, 0]`, default 1800 | *seen in the site bundle*; the app reads it from v2.6 |
| `reservationScanPeriodEnd` | How long after the anchor check-in closes, `[seconds, 0]`, default 1800 | *used by the app in production* |
| `description`, `image`, `createdAt`, `updatedAt` | Extra fields the app does not read | *probed without login* on 2026-12-19 |
| `isQrCodeRotating` | Optional. Whether the zone's check-in code changes over time. The site's schema has it; the server did not send it yet on 2026-12-19. | *seen in the site bundle* |

Locations can set the check-in period between 2 hours before and 6 hours after the start *(stated in the Blokmap docs)*. The defaults are not universal: one busy location opens check-in only 5 minutes before the start (`reservationScanPeriodStart` `[300, 0]`) *(probed without login on 2026-12-19)*. Always read the zone. How these fields turn into a check-in window is explained in [reservations-and-check-in.md](reservations-and-check-in.md#5-the-check-in-window).

## Your reservations

### Listing

```
GET /api/profiles/{me}/reservations?inWeekOf=2027-01-11      (cookie)
```

The answer is a plain JSON array, not paginated *(used by the app in production)*. `{me}` is your profile id from `/auth/me`. The app sends a date in the wanted week. When the booking engine misses a day it expects in the answer, it asks once more without a filter and picks that day out, because the exact week rule has not been confirmed *(used by the app in production; the reason is inferred)*. For *Mijn reservaties* and the Incheckwacht (v2.6) the app reads two weeks, `inWeekOf=<today>` and `inWeekOf=<Monday of next week>`, and merges them by id. The site's filter schema also has `day`, `state`, `locationId`, `zoneId`, `query`, `page` and `perPage` *(seen in the site bundle)*; for this route the API description lists only `day`, `inWeekOf`, `locationId` and `reservationIncludes[]` *(stated in the API description)*.

What the list really returns *(observed with a login on 2026-12-19)*:

- Without a filter: every reservation the profile ever had, past ones included, in one array. `inWeekOf` and `day` narrow it down as expected.
- Each row already carries `openingTime`, `location`, `zone` and `group` without asking for them. Asking for `reservationIncludes[]=profile` and `reservationIncludes[]=updatedBy` adds `createdBy` and `updatedBy`.
- `updatedAt` is the moment of the last state change: the check-in scan for a `Present` row, the lapse of the check-in window for an `Absent` one.
- No rate-limit headers and no refusals at a handful of requests in a row.

A reservation row covers one opening time:

```json
{
  "id": "00000000-0000-4000-8000-000000000001",
  "state": "Created",
  "day": "2027-01-12",
  "startTime": "09:00",
  "endTime": "12:30",
  "zoneId": 11,
  "openingTimeId": 5001,
  "seatNumber": 17,
  "createdAt": "2027-01-11T08:00:02.000Z",
  "updatedAt": null,
  "group": [
    { "profileId": "00000000-0000-4000-8000-00000000bbbb", "name": "Buddy Example",   "isRequester": false, "state": "Created" },
    { "profileId": "00000000-0000-4000-8000-00000000cccc", "name": "Other Example",   "isRequester": false, "state": null }
  ],
  "zone": { "id": 11, "name": { "nl": "Leeszaal 1" } }
}
```

`group` lists **the others** the reservation was requested together with, never yourself *(stated in the API description; observed with a login on 2026-12-19)*. When you made the request, no member has `isRequester: true`; when a buddy made it, that buddy is in the list with `isRequester: true`. A member's `state` is that person's state for the same opening time, and `null` when they have no reservation for it. The app drops its own profile id from the list anyway, so it works either way; `app/test/mock.cjs` still puts the user in the group.

| Field | Notes | Known from |
|---|---|---|
| `id` | UUID string | *used by the app in production* |
| `state` | One of `Pending`, `Queued`, `Created`, `Rejected`, `Absent`, `Present`. The API description lists a seventh, `Cancelled`, that the site does not know; see [reservations-and-check-in.md](reservations-and-check-in.md#3-states). | *used by the app in production*; six states *seen in the site bundle*; seven *stated in the API description* |
| `day`, `openingTimeId` | Which block | *used by the app in production* |
| `zone.name` | Name of the zone you got | *used by the app in production* |
| `seatNumber` | Number, null or missing | *used by the app in production* |
| `startTime`, `endTime`, `zoneId`, `createdAt`, `updatedAt`, `group` | `group` defaults to an empty list | *seen in the site bundle* |
| `location`, `zone`, `openingTime`, `createdBy` | Optional embedded objects | *seen in the site bundle* |

The schema in the site bundle marks the embedded objects as optional. Up to v2.5 the app only relied on `id`, `state`, `day`, `openingTimeId`, `zone.name` and `seatNumber`. v2.6 also reads the times, `createdAt`, `group` and the location, and must work when they are missing: it looks up the opening time by `openingTimeId`, treats the check-in deadline as uncertain without `createdAt`, and lets the Incheckwacht leave alone a day with a row it could not read.

What the states mean, and which ones still hold a seat, is in [reservations-and-check-in.md](reservations-and-check-in.md#3-states).

### Creating

```
POST /api/locations/{loc}/reservations/{me}      (cookie)
```

```json
{
  "reservations": [ { "openingTimeId": 5001 }, { "openingTimeId": 5002 } ],
  "friendIds": [ "00000000-0000-4000-8000-00000000bbbb" ],
  "zonePreferences": [ 11, 14, 12 ]
}
```

*(used by the app in production; the site sends the same shape, seen in the site bundle)*

- `reservations`: one item per opening time, all on the same location. The app sends one request per day.
- `friendIds`: profile ids of accepted buddies who get the same blocks. The site allows up to 5 *(seen in the site bundle; stated in the Blokmap docs)*. Send `[]` for none.
- `zonePreferences`: zone ids in order of preference, `[]` for "any zone". The site sends at most 6 and keeps the list per location in the browser *(seen in the site bundle)*; the Blokmap docs say "up to 5". The app sends at most 6, only zones usable on that day, and if Blokmap refuses the preference it asks again without one *(used by the app in production)*.

The answer is 201 with an array of reservation rows *(stated in the API description)*, usually still `Pending` or, during the waiting room, `Queued`. The final state arrives later. The site learns of it over the WebSocket and otherwise polls the list every 10 seconds; the app polls the list *(the site's behaviour seen in the site bundle; the app's used by the app in production)*.

### Cancelling

```
DELETE /api/reservations      (cookie)
Content-Type: application/json

["00000000-0000-4000-8000-000000000001", "00000000-0000-4000-8000-000000000002"]
```

- The body is a bare JSON array of reservation id strings, not an object *(seen in the site bundle)*.
- There is no per-reservation route: `DELETE /api/reservations/{id}` answers 405 *(probed without login)*. Without cookies, `DELETE /api/reservations` answers 401 with `blokmapCode` `MissingAccessToken` *(probed without login)*.
- The site lets you delete a reservation in any state as long as its block has not ended, including after it started, after a missed check-in and while checked in. Ended reservations cannot be deleted in the site *(seen in the site bundle; stated in the Blokmap docs)*. The server has the same rule: reservations that have ended can only be deleted by managers of their location *(stated in the API description)*.
- One call deletes reservations of one profile, in any zone, by the profile itself or an admin *(stated in the API description)*.
- The answer is 204 *(stated in the API description)*, and the site ignores the response body. Nobody has watched a real answer yet, so treat any 2xx as success and confirm by reading the list again. The app does this from v2.6 on, and never follows a redirect on a `DELETE` (a 3xx counts as a failure).
- A deleted reservation disappears; there is no `Cancelled` state *(seen in the site bundle)*.
- Send only ids from your own list. Each buddy has rows of their own, and they are not yours to delete.

**Leaving early** ("Ik vertrek vroeger") is the same call. The site takes the contiguous series that contains the block you are checked in to right now, and deletes the blocks of that series that have not started yet. The current block stays *(seen in the site bundle; stated in the Blokmap docs)*.

### Retrying (requeue)

```
POST /api/reservations/requeue      (cookie)

["00000000-0000-4000-8000-000000000003"]
```

Asks Blokmap to process existing reservations again. Same body format as cancel; the site ignores the response and reads the list again *(seen in the site bundle)*. In Blokmap's words: it puts reservations of one profile at one location back in the queue, so they are placed again as one request, to try rejected or missed ones again or to find one seat for a block that switches seats; the answer is 204 *(stated in the API description)*. The app calls it once after the lottery for its own `Rejected` rows *(used by the app in production)*. The site offers it:

- as "Opnieuw proberen" when every reservation of a block is `Rejected`, the block has not ended and the seat counts do not show it full;
- as "Zoek één stoel" for a series that was split over two seats, to look for one seat for the whole series;
- for `Absent` blocks that have not started yet *(all seen in the site bundle)*.

When a reservation cannot be retried, the server answers `ReservationNotRequeueable` *(seen in the site bundle)*. Whether a requeue outside the lottery is processed within seconds is not known.

## Friends (study buddies)

| Request | Body | Known from |
|---|---|---|
| `GET /api/profiles/{me}/friends` | – | *used by the app in production* |
| `GET /api/profiles/{me}/friends/requests` | – | *seen in the site bundle* |
| `POST /api/profiles/{me}/friends/requests` | `{"friendCode": "EXAMPLE2"}` | *seen in the site bundle* |
| `POST /api/profiles/{me}/friends/requests/{requesterId}/accept` | none | *seen in the site bundle* |
| `DELETE /api/profiles/{me}/friends/{friendId}` | none | *seen in the site bundle* |

The friends list is an array of `{ "id", "firstName", "lastName", "avatar", "createdAt", "acceptedAt", "stats" }`. Only entries with an `acceptedAt` value are buddies you can book for; the app filters on that *(used by the app in production)*. The requests call returns `{ "incoming": [...], "outgoing": [...] }`. A student can have at most 3 outgoing requests open *(seen in the site bundle; stated in the Blokmap docs)*. The app only reads the friends list.

## Other student-side routes

These exist in the site bundle; the app does not use them.

| Request | What it does |
|---|---|
| `GET` / `PATCH /api/profiles/{me}/notification-preferences` | Blokmap's own reminder e-mail: `{"reservationReminderEnabled": true, "reservationReminderMinutesBefore": 60}`, minutes between 30 and 360. It applies to reservations made after the change. |
| `GET /api/profiles/{me}/stats` | `{totalReservations, upcomingReservations, completedReservations, totalReservationHours}`. No absence count *(observed with a login on 2026-12-19: exactly these four numbers; missed blocks count as completed)*. |
| `GET /api/profiles/{me}/locations/recent` | Recently used locations, as full location objects. |
| `wss://blokmap.com/api/ws` | The site subscribes to a `Reservations` channel for its own profile (`{"name": "Reservations", "meta": {"profileId": …}}`) and refetches the list on a `ReservationsProcessed` or `ReservationError` event; while the socket is down it polls every 10 seconds. The code also names the channels `Occupancy`, `Blokmap` and `QRCodeScans`; only the last one is used, by a staff page. The socket is not in the API description. Whether cookies authenticate it and what the messages contain beyond that has not been checked. |

Penalties exist in the API description as a record `{id, profile, penaltyType, createdAt}` with one type, `MissedReservation`, and one paginated listing for an institution's managers *(stated in the API description, version 0.4.1)*. There is no route for a student to read their own: a guess at `GET /api/profiles/{me}/penalties` answered 404 *(observed with a login on 2026-12-19)*, and the site has no screen or request for penalties *(seen in the site bundle)*. What this means for students is in [reservations-and-check-in.md](reservations-and-check-in.md#7-penalties-and-blacklists).

## Errors

An error answer has a JSON body like this *(seen in the site bundle; the app reads `blokmapCode` and `message`, used by the app in production)*:

```json
{ "statusCode": 422, "message": "…", "blokmapCode": "ReservationOverlap",
  "info": { "day": "2027-01-12", "startTime": "09:00", "endTime": "12:30" } }
```

The app matches `blokmapCode` on a case-insensitive substring, because the names the server sends have not always matched the bundle's list exactly *(used by the app in production)*. It also honours `Retry-After` (seconds) on 429 *(used by the app in production)*. The codes a student-side client meets are below. A meaning comes from the site's own message where it shows one; otherwise it is *inferred* from the name.

| `blokmapCode` | Meaning | Known from |
|---|---|---|
| `MissingAccessToken`, `InvalidAccessToken` | No or expired access token: refresh and retry once | *seen in the site bundle*; `MissingAccessToken` *probed without login* |
| `NotReservableYet` | Booking for this block has not opened; `info.reservableFrom` says when | *used by the app in production* |
| `NotReservableAnymore` | Too late to book this block | *used by the app in production* |
| `Full` | No seat left | *used by the app in production* |
| `ReservationOverlap`, `ReservationOverlapInternal` | You already have a reservation at that time; the second presumably means the request overlaps itself | *seen in the site bundle*; the app handles `Overlap` |
| `ReservationDuplicate` | You already have this block; `info` has `day`, `startTime`, `endTime` | *seen in the site bundle*; the app handles it |
| `FriendReservationDuplicate` | A buddy already has a reservation then; `info` adds `name` | *seen in the site bundle* |
| `ReservationGroupTooLarge` | Too many buddies in one request | *seen in the site bundle*; the app handles it |
| `FriendNotAccepted` | You can only book for accepted buddies | *seen in the site bundle* |
| `ReservationTooShort`, `ReservationTooLong` | The requested time is too short or too long for the location | *seen in the site bundle*; exact rules not known |
| `ReservationNotRequeueable` | This reservation cannot be retried | *seen in the site bundle* |
| `AuthAclViolation` | On create: you are blocked from this location. The site shows "Je bent buitengesloten voor deze locatie". | *seen in the site bundle* |
| `FriendRequestLimitReached`, `FriendRequestToSelf`, `FriendCodeNotFound` | Friend request refused | *seen in the site bundle* |
| `Forbidden`, `NotFound`, `ValidationError`, `Disabled`, `OutOfBounds` | Generic refusals. The app treats `Forbidden`, `Disabled` and `OutOfBounds` as a refusal of the booking; what triggers `Disabled` and `OutOfBounds` is *inferred* from the names only. | *seen in the site bundle* |

## Being a good citizen

Blokmap is a student initiative, and every request this app sends competes with real people for the same seats and the same server. The rules this project follows, and asks contributors to keep:

- **Read public availability at a modest rate.** The free-seat watcher reads the public seat counts about once a minute and every 10 seconds only in the few minutes around the moment unclaimed reservations lapse. It backs off on errors and honours `Retry-After`. Do not add faster polling, and do not poll blocks the user did not choose.
- **Never probe availability by making reservations.** A reservation is a seat taken from someone else, even if you cancel it a minute later. Read the public counts instead. The app's readiness check only sends a booking request while the block cannot be booked yet, so the server can only refuse it.
- **Never automate check-in.** A student scans a signed code on site (on an entrance screen it changes every minute); a client cannot check in and must not try. Checking in is how a library knows who is really there.
- **Cancel what you will not use.** Cancelling is allowed until the block ends and has no documented penalty. A seat freed an hour ahead gives someone else time to plan around it; a seat freed by a lapsed check-in only comes back after the block has started.
- **Touch only the user's own data**, only on their behalf, and only blokmap.com, auth.blokmap.com and GitHub.
- **Keep the session safe.** One process per cookie file, no refresh of a copied file, no token values in logs.

## Checking that this is still true

Almost everything here can be re-checked without logging in, and all of it without changing anything. Do it after Blokmap ships a visible change, or when the app starts failing in a way the mock does not. The `Last-Modified` header of `https://blokmap.com/` tells when the site was last deployed, and `info.version` in the API description tells the server's version.

### 1. Read the API description

`GET https://blokmap.com/api/openapi.json` needs no login and answers with an OpenAPI 3.1 document: every route, its parameters, the request body and the answer, with all schemas (168 operations and version 0.4.1 on 2026-12-19). `https://blokmap.com/api/scalar` shows the same in a browser. Start here when you need a route, a field name, a status code or the list of values of an enum.

It is generated from the server's code, which makes it the best source for shapes, but trust it only so far:

- **It can run ahead of or behind the site.** It lists a reservation state `Cancelled` that the site does not know, and it lacks the zone field `isQrCodeRotating` that the site already reads.
- **Its login marks are not exact.** It says `GET /locations/{loc}/zones` and `GET /locations/{loc}/opening-times` need the access-token cookie; both answer without one *(probed without login)*.
- **It has mistakes.** The listing of an institution's penalties is filed under `POST /institutions/{id}`, which cannot be right.
- **It says little about rules.** Most routes have no description. What a missed check-in does or when a seat is freed is in the user documentation and the site bundle, not here. Durations are typed as plain strings while the server sends `[seconds, 0]`.
- **It leaves things out**: the WebSocket, and the error codes (`blokmapCode`), which are only in the site bundle.

The staff and admin routes in it are none of this project's business; read only what a student's own client needs.

### 2. Read the site bundle

The site is a Vite single-page app. Its JavaScript is public and split into chunks whose names carry a content hash, so the names change with every deploy. Search by content, never by file name.

1. Fetch `https://blokmap.com/` once. The page references an entry script under `/assets/` (a file like `index-<hash>.js`).
2. Fetch the entry script, collect every `assets/<name>-<hash>.js` it mentions, and fetch those once each. Repeat for chunks that mention further chunks. A few dozen small files is normal; skip third-party chunks such as map and canvas libraries.
3. Put the files in a fresh, empty folder and only search them. Never run them.
4. Search the text for:
   - `"/reservations/requeue"` or `"/token/refresh"`: the chunk with the endpoint map. Compare its routes with this page.
   - `openingTimeStatsIncludes`, `sharedOccupancy`: opening times and seat counts.
   - `isReservationScannable`, `reservationScanPeriodStart`, `reservationScanPeriodEnd`: the zone schema and the check-in window.
   - `"Pending"`, `"Queued"`, `"Absent"`: the reservation states and their schema (`startTime`, `createdAt`, `group`, ...).
   - `zonePreferences`, `friendIds`: the create body.
   - `blokmapCode`, `MissingAccessToken`: the error format and the list of codes.
   - `leaveEarly`, `Ik vertrek vroeger`: the leave-early rule. The Dutch and English text chunks are handy for finding the code that uses a string.

A sketch in Git Bash:

```bash
mkdir bm-bundle && cd bm-bundle     # a fresh, empty folder outside the repo
curl -s https://blokmap.com/ -o index.html
grep -o '/assets/[A-Za-z0-9_.-]*\.js' index.html | sort -u > todo.txt
# fetch each listed file once, then add the assets/... names found inside them to the list
grep -l '"/reservations/requeue"' *.js
```

The schemas are written with a validation library in minified form, so field names are readable but types take some care. Describe what you find in your own words when you update these pages; do not paste bundle code into the repo.

Blokmap's user documentation at `https://docs.blokmap.com` is the source for behaviour (check-in, cancelling, buddies, waiting room). Its pages for students and for location managers describe the rules in plain Dutch. Every page carries a `Last-Modified` header, and its source is public at `github.com/Blokmap/docs`, so the commit list shows what changed and when.

### 3. Harmless requests without a login

Send these from a plain command line (`curl`), never from a browser that is logged in to Blokmap, so no cookie goes along.

- **Public reads** should answer 200 with JSON: `GET /api/locations/{loc}`, `GET /api/locations/{loc}/zones`, `GET /api/locations/{loc}/opening-times?inWeekOf=<date>&openingTimeStatsIncludes[]=stats`. A change in their fields shows up here first.
- **Does a route exist?** A route that needs a login answers **401** with `blokmapCode` `MissingAccessToken` to a request without cookies, as `DELETE /api/reservations` does *(probed without login)*. If you probe a write route this way, send no cookie and an empty array `[]` as the body, so the request carries nothing that could act on anyone's data. A path that exists with another method answers **405**, as `DELETE /api/reservations/{id}` does *(probed without login)*. A path that does not exist at all should answer **404** *(inferred)*.
- The same kind of request settled an open question on 2026-12-19: an unauthenticated `GET /api/locations/{loc}/windows` answers 200, so the release moments are public.

These requests prove that a route exists and how it refuses strangers. They say nothing about what it does for a logged-in user; that is what the bundle and the open questions in [reservations-and-check-in.md](reservations-and-check-in.md#open-questions) are for. Keep it to a handful of requests, and never test a write route with a real login.

### 4. Read-only requests with the owner's login

Some facts only show on real data: what the list of your own reservations returns, when a row turned `Absent`, how long the tokens live. Only the account owner decides to look, and only like this:

- The owner opens the released app first, so the app itself refreshes the session in place. Nothing else may refresh: the refresh token is single-use (see [Refreshing](#refreshing)).
- Read the cookie in memory, send only `blokmap_access_token`, and only `GET` requests on the owner's own profile (`/auth/me`, `/profiles/{me}/…`). Stop at the first 401 instead of refreshing. The access token lasts about 10 minutes, which is enough.
- No copy of the cookie on disk, no token or cookie value on screen or in a log, reservation ids shortened, other people's names left out. Never a `POST`, `PATCH` or `DELETE`, and never anything near check-in.
