# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

## What gets signed

Only `Blokmap.Reserveren.exe`, the single file attached to each [release](../../releases). It is built by the [`Release bouwen`](.github/workflows/release.yml) workflow on a GitHub-hosted runner, straight from the source in this repository at the release tag. Nothing built on a personal computer is ever signed. Every release also carries `SHA256SUMS.txt`, so you can check that your exe is the published one.

Each signing request is approved by hand on SignPath before the signed exe is attached to the release.

## Team roles

This is a one-person project.

| Role | Members |
| --- | --- |
| Committers and reviewers | [Maxikozie](https://github.com/Maxikozie) |
| Approvers | [Maxikozie](https://github.com/Maxikozie) |

All members use multi-factor authentication on GitHub and SignPath.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

What it does connect to, and why:

- **blokmap.com**: to log you in (inside the app, on the real Blokmap site) and to make the reservations you planned. Your login cookies and settings are stored only on your own PC, in `%LOCALAPPDATA%\BlokmapReserveren`, and are sent only to blokmap.com. *Uitloggen* deletes them.
- **GitHub** (api.github.com and github.com): when the window opens, the app asks which version is the latest release of this project. No personal data is sent. If you click *Bijwerken*, it downloads the new exe from this repository's release and checks its SHA-256 before using it. You can turn the version check off under *Hoe werkt het?* → *Niet meer zoeken naar nieuwe versies*.

The app has no analytics, telemetry or advertising, and does not send data anywhere else.

## Changes to your system

The app has no installer. It writes only to `%LOCALAPPDATA%\BlokmapReserveren`, and, when you choose *Automatisch*, adds a Windows scheduled task (`BlokmapReserveren`) that starts it shortly before booking opens. *Annuleren* removes that task. To remove the app completely: cancel any plan, delete the exe and delete `%LOCALAPPDATA%\BlokmapReserveren`.
