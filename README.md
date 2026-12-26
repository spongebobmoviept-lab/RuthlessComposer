<p align="center"><a href="../../releases"><img src="docs/pictures/banner.png" width="100%" alt="Ruthless Composer: program Control4 from the computer you like. Windows, Mac and Linux."></a></p>

<p align="center">
  <b><a href="../../releases">Download</a></b> &nbsp;·&nbsp;
  <b><a href="docs/README.md">Guide</a></b> &nbsp;·&nbsp;
  <a href="docs/coming-from-composer.md">Coming from Composer Pro</a> &nbsp;·&nbsp;
  <a href="../../issues/new/choose">Report a bug</a>
</p>

Ruthless Composer is a free program for setting up and servicing Control4 systems. It has the pages you already know, in the places you expect them, and it runs on a Mac or Linux as well as Windows.

It also puts an end to the pile of extra programs. Diagnostics, updates, device logs, a network scanner, live cameras and your OvrC account are all in the same window.

> **This is an alpha.** It works on the live controller, so what you click really happens. Start with a test system, and make a backup first: **File > Back Up**.

> **Downloads are on the way.** The first ones are being tested right now and will show up under [Releases](../../releases).

## The pages you already know

| | |
|---|---|
| [![System Design](docs/pictures/system.png)](docs/system-design.md)<br>**System Design**: rooms, devices and their properties | [![Connections](docs/pictures/connections.png)](docs/connections.md)<br>**Connections**: what is plugged into what |
| [![Agents: Advanced Lighting](docs/pictures/agents.png)](docs/agents.md)<br>**Agents: Advanced Lighting**: scenes, loads, levels and rates | [![Programming](docs/pictures/programming.png)](docs/programming.md)<br>**Programming**: events, scripts and actions |
| [![Media](docs/pictures/media.png)](docs/media.md)<br>**Media**: what each room can watch and hear | [![Agents: Scheduler](docs/pictures/scheduler.png)](docs/agents.md)<br>**Agents: Scheduler**: what runs, and when |
| [![Keypads](docs/pictures/keypad.png)](docs/system-design.md)<br>**Keypads**: every button, its colors and its job | [![Drivers](docs/pictures/drivers.png)](docs/drivers.md)<br>**Drivers**: what is installed, what is out of date |
| [![Agents: Macros](docs/pictures/macros.png)](docs/advanced-programming.md)<br>**Agents: Macros**: with variables, timers and notifications | [![Project settings](docs/pictures/project.png)](docs/system-design.md)<br>**Project settings**: location, time zone, lighting defaults |

## What Composer Pro doesn't have

| | |
|---|---|
| [![Remotes](docs/pictures/room.png)](docs/navigator.md)<br>**Remotes**: try a room without leaving your chair | [![Control any device](docs/pictures/control-receiver.png)](docs/control.md)<br>**Control any device**: even a full audio matrix |
| [![Connections as a map](docs/pictures/map.png)](docs/connections.md)<br>**Connections as a map**: follow the signal, box to box | [![A script as a chart](docs/pictures/chart.png)](docs/advanced-programming.md)<br>**A script as a chart**: see where yes and no lead |
| [![Network](docs/pictures/network.png)](docs/network.md)<br>**Network**: every device in the house, and its web page | [![Plan](docs/pictures/blueprints.png)](docs/plan.md)<br>**Plan**: design the house on its blueprints |

## Get started

1. **Install it.**

   | Your computer | Download | Then |
   |---|---|---|
   | Windows 10 or 11 | `windows-x86_64.zip` | Unzip the whole folder and open `composer.exe`. If Windows warns you, choose **More info**, then **Run anyway** |
   | Mac with Apple silicon | `macos-aarch64.dmg` | Drag it to Applications. The first time, right-click it and choose **Open** |
   | Linux | `linux-x86_64.deb` or `.tar.gz` | Install the package, or unpack it and run `composer` |

2. **Sign in** with your own Control4 dealer account, under **Remote System**.
3. **Connect** to a system on your network, or to one of your customers from anywhere.

No system at hand? Open **Plan > Look at the example house** and click around. Nothing in it is real.

The [Guide](docs/README.md) explains every page, with pictures and examples. If you're looking for something from Composer Pro, the [where-is-it-now list](docs/coming-from-composer.md) has it by name.

## Who can use it

**Dealers and installers**, today. A controller only accepts changes from a computer with a dealer certificate, and the program gets yours when you sign in.

**Homeowners**, not yet. We think you should be able to work on the system in your own house, and that's what we want to build next. Until then the network tools, the planner and the guides work without a dealer account.

## Updates

The program checks for a new version every hour and tells you once. Click **Update**, and restart when it suits you. If a new version won't start, the previous one comes back by itself.

If something is broken in the version you have, you'll see a short notice. Both can be switched off under **Help > Check for Updates**.

## Found a bug?

Choose **Help > Report Issue...** in the program and say what happened. It removes customer names, room names, addresses and passwords, and shows you the whole report before you post it. You can also [write one here](../../issues/new/choose).

Reports are public, so please leave out anything about a customer.

## Build it yourself

All of the source is here. [BUILD.md](BUILD.md) has the steps for Windows, Mac and Linux.

Bug reports and ideas are very welcome. For now, only the owner makes changes to the code. The license hasn't been chosen yet: you're free to use the program, read the source and build it for yourself, but please don't publish your own version until there is one. The libraries it uses are listed in [THIRD-PARTY.md](THIRD-PARTY.md).

---

<sub>Ruthless Composer is an independent project. It isn't made, approved or supported by Control4 or Snap One. Control4, Composer and OvrC are trademarks of their owners.</sub>
