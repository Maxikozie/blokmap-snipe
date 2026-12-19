# Docs

Background for contributors: how Blokmap works from a student's point of view, how this app talks to it, and how the app is built. The app's own README is one folder up; this folder is for people who want to change the code. How to build, test and send a change is in [CONTRIBUTING.md](../CONTRIBUTING.md).

**This is unofficial.** Blokmap is a third-party service. Nobody at Blokmap wrote or reviewed these pages. Everything here was worked out from the public website (its JavaScript bundle), Blokmap's public API description, Blokmap's public user documentation, a few harmless requests without a login, read-only requests on the account owner's own data, and what the released app does every day. Blokmap can change any of it without notice, and the app has no contract with them. When the live site and these pages disagree, the live site is right and these pages need fixing.

**Last verified: 2026-12-19** (site deploy of 2026-12-18, API description version 0.4.1, user documentation of 2026-12-08).

## Blokmap's own public sources

| Source | Where | What it gives |
|---|---|---|
| API description (OpenAPI 3.1) | `https://blokmap.com/api/openapi.json`, readable in a browser at `https://blokmap.com/api/scalar` | Every route with its parameters, request body and answer, generated from the server's code. The quickest way to check a route or a field. Its limits are listed in [blokmap-api.md](blokmap-api.md#1-read-the-api-description). |
| User documentation | `https://docs.blokmap.com` (source: `github.com/Blokmap/docs`) | The rules in plain Dutch, for students and for location managers. |
| Site bundle | `https://blokmap.com/` and its `/assets/*.js` | What the website really sends and how it reads the answers. |
| Shared server libraries | `github.com/Blokmap/adapters` | Building blocks of Blokmap's server (sign-in tokens, error types, telemetry). The server itself is not public. |

## Pages

| Page | What it is for |
|---|---|
| [blokmap-api.md](blokmap-api.md) | The HTTP API as a student-side client sees it: base URLs, the session and its single-use refresh token, locations, opening times and seat counts, zones, your own reservations, creating, cancelling and retrying them, friends, error codes. Ends with how to check that it is still true, and with the rules for being a good citizen. Read this before touching `app/src/api.rs`. |
| [reservations-and-check-in.md](reservations-and-check-in.md) | The life of a reservation: the opening moment, the waiting room and the lottery, the six states, contiguous series, the check-in window, what a missed check-in does, penalties and blacklists, buddies, cancelling and leaving early. Ends with the questions only the live server can answer. Read this before touching the engine, the watcher or anything about check-in. |
| [architecture.md](architecture.md) | How the app is put together: the modules in `app/src` and what each owns, the threads and what may block where, the named pipe and `backend::dispatch`, the command-line flags, the scheduled tasks, the files in the data folder, the Incheckwacht's release rule, and the test harness with its environment variables. Read this first when you open the code. Unlike the other pages it describes this project's code, not Blokmap. |
| [feature-ideas.md](feature-ideas.md) | Ideas that came out of the research: what v2.6 builds, what could come later and why it waited, and what this project will not build. |
| `banner.svg` | The image at the top of the main README. |

## How claims are marked

The API and reservation pages say for every statement how it is known:

- **used by the app in production**: the released app sends or reads this against the live server, and it works.
- **seen in the site bundle**: the blokmap.com front end contains the call, the field or the rule. That shows what the site does, not what the server enforces.
- **stated in the Blokmap docs**: Blokmap's own public user documentation says so.
- **stated in the API description**: Blokmap's public OpenAPI document says so. It describes the server, but it is generated and not always exact.
- **probed without login**: a harmless request without any cookie gave this answer.
- **observed with a login**: a read-only request (`GET`) on the account owner's own data gave this answer. Dates are given; names and ids are left out.
- **inferred**: a conclusion from the above that nobody has confirmed. Treat it as a guess.

Unknowns are listed as open questions, not filled in.

## Ground rules that come from these pages

- The app only talks to blokmap.com, auth.blokmap.com and GitHub (including GitHub's download host for release files). Inside the in-app login, Blokmap's own page may send the user on to their sign-in provider, as in a browser. The privacy section of the main README promises that.
- The app never checks in for anyone and never makes a reservation to find out whether there is room.
- Never let a copy of a real cookie file go through a token refresh: the refresh token is single-use, so the copy would log the real app out.
- During development, run the exe only through the test scripts, against `app/test/mock.cjs`, with scheduled task names that start with `BlokmapReserverenTEST`.
