<div align="center">

# Ruthless Composer

**A free, fast program for Control4 dealers to set up and look after Control4 systems. On Windows, Mac and Linux.**

[![Latest release](https://img.shields.io/github/v/release/spongebobmoviept-lab/RuthlessComposer?include_prereleases&label=latest&color=eb5e28)](../../releases)
[![Systems](https://img.shields.io/badge/runs%20on-Windows%20%7C%20Mac%20%7C%20Linux-3d444d)](../../releases)
[![Written in Rust](https://img.shields.io/badge/written%20in-Rust-3d444d?logo=rust&logoColor=white)](BUILD.md)

**[Download](../../releases)** · **[Guide](docs/README.md)** · [Coming from Composer?](docs/coming-from-composer.md) · [Report a problem](../../issues/new/choose) · [Known problems](../../issues?q=is%3Aopen+label%3Anotice) · [Build it yourself](BUILD.md)

<img src="docs/pictures/system.png" alt="System Design: the house on the left, a dimmer in the middle, things to add on the right" width="860">

</div>

> **This is an alpha.** Use it on a test system, not in a customer's house. It works on the real controller: a button in here really switches things. Make a backup first (File > Back Up).

> The first downloads are being built and checked right now. They appear under [Releases](../../releases).

## The pages you know

| | |
|---|---|
| [![System Design](docs/pictures/system.png)](docs/system-design.md)<br>**System Design**: the tree, the properties, the items to add | [![Connections](docs/pictures/connections.png)](docs/connections.md)<br>**Connections**: Control/AV, as you know it |
| [![Agents: Advanced Lighting](docs/pictures/agents.png)](docs/agents.md)<br>**Agents: Advanced Lighting**: scenes, loads, levels and rates | [![Programming](docs/pictures/programming.png)](docs/programming.md)<br>**Programming**: events, script, actions |
| [![Media](docs/pictures/media.png)](docs/media.md)<br>**Media**: what every room can watch and listen to | [![Agents: Scheduler](docs/pictures/scheduler.png)](docs/agents.md)<br>**Agents: Scheduler**: what runs when |
| [![Keypads](docs/pictures/keypad.png)](docs/system-design.md)<br>**Keypads**: buttons, colors, what they do | [![Drivers](docs/pictures/drivers.png)](docs/drivers.md)<br>**Drivers**: every driver and its versions |
| [![Agents: Macros](docs/pictures/macros.png)](docs/advanced-programming.md)<br>**Agents: Macros**: and variables, timers, notifications | [![Project settings](docs/pictures/project.png)](docs/system-design.md)<br>**Project settings**: place, time zone, lighting defaults |

## New

| | |
|---|---|
| [![Touch screen and remotes](docs/pictures/touchscreen.png)](docs/navigator.md)<br>**Touch screen and remotes**: work a room as the homeowner does | [![Control any device](docs/pictures/control-receiver.png)](docs/control.md)<br>**Control any device**: double-click it, also a matrix |
| [![Connections as a map](docs/pictures/map.png)](docs/connections.md)<br>**Connections as a map**: follow the cable | [![A script as a chart](docs/pictures/chart.png)](docs/advanced-programming.md)<br>**A script as a chart**: see the yes and the no |
| [![Network](docs/pictures/network.png)](docs/network.md)<br>**Network**: everything in the house, with its web page | [![Plan](docs/pictures/blueprints.png)](docs/plan.md)<br>**Plan**: a whole house on its drawings |

Click a picture to read about it. Everything is in the **[Guide](docs/README.md)**. You know Composer Pro? **[Where is it now?](docs/coming-from-composer.md)**

## What it does

- **System Design, Connections, Media, Agents, Programming**: the same places you know, in one window.
- **Control any device directly**: double-click it. Lights, thermostats, locks, players, amplifiers and matrixes with every input, output and level.
- **Cameras, live.**
- **Touch screen and remotes** drawn on your screen, to try what the customer will see.
- **Drivers**: find, add, update, and see which ones use too much memory.
- **Network**: what is on the network, which devices have a web page, OvrC and UniFi beside it.
- **Backups**, a log of everything it did, and undo.

## Start

| System | File | First start |
|---|---|---|
| Windows 10 and 11 | `...-windows-x86_64.zip` | Unzip all of it, open `composer.exe`. Windows does not know the program yet: **More info**, then **Run anyway** |
| Mac with an M processor | `...-macos-aarch64.dmg` | Drag it to Applications. The first time: right-click it, then **Open** |
| Linux | `...-linux-x86_64.deb` or `.tar.gz` | Install the `.deb`, or unpack the `.tar.gz` and start `composer` |

You need your own Control4 dealer account, or a controller on your network that you are allowed to work on. The program brings no account and goes around no sign-in.

## Updates and notices

The program looks here every hour. When there is a new version it says so once, and **Update** gets it. You choose when to restart. If a new version does not start, the one before comes back by itself.

When something is broken, a short notice appears in the program. All of them are under **Help > Notices**.

You can switch both off under **Help > Check for Updates**.

## Something wrong?

**Help > Report Issue...** in the program. Write what happened. You see the whole report before it goes anywhere: the names of customers, rooms and devices, addresses and passwords are taken out. **Report on GitHub** copies it and opens the form here.

This page is public. Never post a customer's name, an address or a password.

## Changes and licence

Ideas and reports are very welcome. For now only the owner changes the code. The licence is not decided yet: the program is free to download and use, and you may read the source and build it for yourself. Please do not pass on changed versions until there is a licence.

The work of others in this program is listed in [THIRD-PARTY.md](THIRD-PARTY.md).

---

Not made, checked or supported by Control4, Snap One, OvrC or Ubiquiti. Their names belong to them and are only used to say what this program works with.
