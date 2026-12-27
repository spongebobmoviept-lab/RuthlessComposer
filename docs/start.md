[Guide](README.md)

# Start here

This program does the work of Composer Pro for Control4 systems, on Windows, Mac and Linux. If you know Composer Pro, the names and the places are the same. If you are looking for something, press **Ctrl+K** (on a Mac Cmd+K) and type its name. These guides name the keys of Windows and Linux; [the Mac keys are here](shortcuts.md#on-a-mac).

![The first window: systems you know on the left, connecting on the right](pictures/start.png)

## 1. Install

| System | What to do |
|---|---|
| Windows | Unzip the whole folder and open `composer.exe`. Windows does not know the program yet: **More info**, then **Run anyway** |
| Mac | Open the `.dmg` and drag Composer to Applications. The first start needs [a few steps](#first-start-on-a-mac) |
| Linux | Install the `.deb` and start Composer from the menu (in a terminal: `c4composer`), or unpack the `.tar.gz` and start `composer` |

### First start on a Mac

The program isn't signed by Apple yet, so your Mac says **"Composer" Not Opened**. Only go on with a copy you downloaded from this page.

1. Press **Done**, not Move to Trash.
2. Open **System Settings**, then **Privacy & Security**, and scroll down to **Security**.
3. Next to "Composer" was blocked, press **Open Anyway**.
4. Press **Open Anyway** once more and enter the password of your Mac.

To remove it, delete the folder (Windows), the app (Mac) or the package (Linux). On Linux your settings, a copy of the program and its log stay in your home folder: `~/.config/c4composer`, `~/.local/share/c4composer` and `~/.local/state/c4composer`. Delete them as well if you want them gone. Your plans are in `~/.local/share/c4d/plan/plans`: keep that folder if you still need them.

## 2. Connect

A controller only answers a computer that has a **dealer certificate**. You get yours once, with your own Control4 dealer sign-in:

1. Open **Remote System** and sign in with your dealer account. The program gets the certificate from Control4. It takes one Composer Pro license, unless this computer has one already.
2. **At the house:** stay on **Local System**, press **Look on this network**, and double-click the controller. Or type its address.
3. **From anywhere else:** pick the customer under **Remote System**. It reaches the house through Control4's relay with your dealer sign-in, no VPN.

Switch on **Look only** when you only want to read. Then nothing can be changed.

## 3. Before you change anything

**File > Back Up** (Ctrl+S). It keeps a copy of the project on this computer. **Edit > Undo** takes back most changes, and **Undo History** shows them all.

> You work on the real house. What you switch in this program switches there too.

## The window

| Where | What it is |
|---|---|
| Left edge | The big pages: System Design, Connections, Media, Agents, Programming, and below the line Navigator, Drivers, Network, OvrC, Tools, Plan |
| Top right | **Find Anything** (Ctrl+K), undo, redo, refresh |
| Bottom right | **Log** (what was just done), errors, AI, your dealer account |
| **?** beside a page's title line | What the page is for, with an example |

## Your first ten minutes

1. Connect with **Look only** on.
2. Open **System Design > List View**: every device and how it is now.
3. Open **Tools > System Health**: is the controller fine?
4. Disconnect, connect again without Look only, and press **File > Back Up**.
5. Double-click a lamp in the tree and switch it.

---

[Coming from Composer: where is it now? →](coming-from-composer.md)
