[Guide](README.md)

# Tools and diagnostics

System Manager, Update Manager, C4 ToolBox, logs, reports and backups, all in one list.

![System Diagnostics](pictures/tools.png)


| In Composer you did this | Here you do this |
|---|---|
| Tools > System Diagnostics | The same name |
| Update Manager, as its own window | Tools > **Update Manager** |
| C4 ToolBox, as its own program | Tools > **C4 ToolBox**, every job by its own name |
| Restart the whole controller because one thing hangs | **System Diagnostics > Services**, restart only that one |
| Look for the reason in Director messages | **System Health** says it in a sentence, with what to do |

## The controller

### System Health

Is this controller fine? One plain answer, and the reasons under it.

- **When:** Before you leave a house, or when a customer says that everything is slow.
- **Example:** "Memory: almost full" with the way to the driver that uses it.
- **You get:** Processor, memory, network, services and logs, each with a sentence and, where something is wrong, what to do.

### System Diagnostics: System Info

Which controller this is, which version it runs, and what state it is in.

- **When:** You need the version, the serial facts or the address, or you want to reboot it.
- **Example:** Support asks: which version does this house run? It stands under Versions.
- **You get:** A list of facts, and Save To File makes a report of it. For "is it healthy?" open System Health.

### Controller Performance

How much memory each driver and each program uses.

- **When:** The controller gets slower over days, and you want to know which driver is to blame.
- **Example:** Leave the page open for an hour. A driver whose Change keeps climbing never gives its memory back: update or remove it.
- **You get:** One line on top says whether anything grows. The numbers below only matter when it does.

![Which driver uses how much memory](pictures/memory.png)

### Controller Networking

Which devices the drivers talk to over the network, and what the controller has found there.

- **When:** A driver shows offline although the device is on, or you look for a device that was just plugged in.
- **Example:** Discovered on the Network: a new amplifier shows up with its address, and one click adds it to the project.
- **You get:** The connection of each driver, the programs that are connected, the ports, and what was found. Addresses are changed in Connections > Network.

### Clock and Address

The clock of the controller, its network address, and a snapshot of all its logs.

- **When:** Schedules run at the wrong hour, or the controller needs a fixed address.
- **Example:** The house is in another time zone than you: The Right Time There sets the clock without counting hours.
- **You get:** The time it has, the zone of the project beside it, and boxes to change both. Nothing changes before you press a button.

### Services

The programs that run on the controller: what each one does, and Start, Stop and Restart.

- **When:** One thing hangs (the menus on the TV, the intercom) and a full reboot would be too much.
- **Example:** The on-screen menus are frozen: select navigator and press Restart.
- **You get:** The list with running and stopped, and in words what stands still without each one.

### Logging

The logs the programs on the controller write themselves.

- **When:** Support wants a log, or you look for the reason why something stopped at night.
- **Example:** Pick director, press Read, and press the button in the house that does nothing.
- **You get:** The lines as they come. What the devices and drivers report is in Device Logs.

### Update Manager

Which version the controller and each device runs, what Control4 offers, and the way to the next version.

- **When:** A feature or a driver needs a newer version, or one device stayed behind.
- **Example:** This house runs 3.4.2: Look for Updates shows 3.4.3, says what has to be done first, and starts it.
- **You get:** The version of every device, what is newer, and why an update did not go. The project stays as it is.

### Account Services

The controller and the customer's Control4 account: register with a code, check in, unregister.

- **When:** A new controller, a new owner, or the app does not work away from home.
- **Example:** The customer reads you the 10 digits from their account page: type them here and press Register.
- **You get:** Whether it is registered, whether it reaches Control4, and before you unregister it: which customer and account it belongs to.

![Account Services](pictures/account.png)

### Controller Migration

Moves the project, the connections and the Zigbee network from an old controller to a new one.

- **When:** A controller is replaced by a newer or a bigger one.
- **Example:** An EA-1 becomes a CORE 3: choose both, and the page leads through every step in order.
- **You get:** A plan you see before anything changes, and each step ticked off when it is done.

### Zigbee Health

How well each Zigbee device hears the controller: keypads, dimmers, remotes, locks.

- **When:** A keypad answers late or not at all, or a remote loses its connection in one room.
- **Example:** Press Read Signal and Routes: a keypad at -85 dBm needs a Zigbee device between it and the controller.
- **You get:** For each device its signal, its battery and when it was heard last. The weak ones are marked.

## C4 ToolBox

### All Jobs

Every job of Control4's C4 ToolBox by its own name.

- **When:** You know a job by its name in the C4 ToolBox and look for it here.
- **Example:** Restart Zigbee Devices after a power cut.
- **You get:** The job runs on the controller itself, and what it prints comes up here. What stops or erases something asks first.

![All Jobs: every job of the C4 ToolBox by its own name](pictures/jobs.png)

### Maintenance

Restarts one part of the system, or all of it.

- **When:** Something hangs. Begin with the smallest part that fits.
- **Example:** Keypads do not answer after a power cut: restart the Zigbee devices, not the house.
- **You get:** One button for each part, with what stands still meanwhile. Every one asks first.

![Maintenance: restart the smallest part that fits](pictures/maintenance.png)

### Patches

Small repairs from Control4 between two versions.

- **When:** Control4 tells dealers about a patch, for example a new certificate, or support asks for one.
- **Example:** Select the patch, read about it, and press Install.
- **You get:** What is installed on this controller and what can be. It is not an update: the version stays.

### Export History

What the History agent recorded, as a table for a spreadsheet.

- **When:** The customer wants to know who opened the door last week.
- **Example:** Last 7 days, any severity, Export History.
- **You get:** A .csv file in your downloads folder. Only reads. To only look, use Agents > History.

### This Computer

Whether this computer reaches Control4, OvrC and the internet, the same way this program connects.

- **When:** Sign-in, updates or remote systems do not work, and you want to know whose fault it is.
- **Example:** Everything is green but Drivers: a firewall in this office blocks that one address.
- **You get:** Each address with a tick or the reason.

## Logs

### Device Logs

What the drivers print, all in one place, and a line to run Lua in one of them.

- **When:** A driver does something odd, and its maker asks for its output.
- **Example:** Click a device at the left to see only its lines, type a Lua command and press Enter.
- **You get:** The Lua output of every driver in one place. In Composer this is Tools > Device Logs, and the Lua tab on each driver.

### Variable Watch

Values now, and what they were before.

- **When:** A script depends on a variable and you want to see it change.
- **Example:** Choose Made by Me, pin the variable, and press the button that should change it.
- **You get:** Every variable of the project. System variables belong to a device and cannot be removed, only watched.

![Variable Watch](pictures/watch.png)

### Director Messages

Everything the controller reports, as it happens.

- **When:** You want to see whether a button press or a sensor arrives at all.
- **Example:** Press a button in the house and watch which line comes up.
- **You get:** Live lines with time, device and value. Click a device to see only that one.

## The project

### Backup and Restore

The backups that lie on this computer, each a whole copy of a project.

- **When:** Before any bigger change, and before every update.
- **Example:** Back Up Now, change the lighting, and Restore if the customer liked it better before.
- **You get:** The project, its drivers, sounds and wallpaper in a folder here. Making a backup changes nothing on the controller.

![Detective Suite: every script of the house in plain sentences](pictures/detective.png)

### Detective Suite: compare with a backup

What is different between the controller now and a backup.

- **When:** Something worked last month and does not today.
- **Example:** Choose last month's backup: a line shows that somebody changed the timer from 3 minutes to 1.
- **You get:** Every difference in words. It needs one backup to compare with. Only reads.

### Validate Project

Looks for mistakes in devices, addresses, connections and scripts.

- **When:** Before you hand a house over, or after you removed devices.
- **Example:** "No address: Kitchen TV" with the address the last scan found, and a button to use it.
- **You get:** A list with what is wrong, where, and how to mend it. Looking changes nothing.

![Validate Project: what is wrong, where, and what to do](pictures/validate.png)

### Reports

Lists for the customer, the electrician or your own files.

- **When:** You need a load schedule, a list of modules, or the text of the keypads.
- **Example:** Load Schedule: every light with its room and its dimmer, ready to print.
- **You get:** A table you can save or copy.

![Reports: choose what goes in](pictures/reports.png)

---

[← OvrC](ovrc.md) &nbsp; · &nbsp; [Plan a house →](plan.md)
