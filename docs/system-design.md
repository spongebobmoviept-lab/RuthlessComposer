[Guide](README.md)

# System Design

The tree of the house on the left, the selected thing in the middle, what you can add on the right.

![A dimmer selected: brightness, rates, presets and colors](pictures/system.png)

## Where is what

| Part | What it does |
|---|---|
| Tree | Sites, floors, rooms, devices. Drag to move. Right-click for everything else |
| **Properties** | The settings of what is selected. For lights with button colors, levels and rates |
| **Summary** | What it is, on one page, to copy as text |
| **List View** | Every device in one list, with how it is **now**. One click shows its controls |
| **Items** (right) | **Locations**, **Discovered**, **My Drivers**, **Search**: drag into the tree, or double-click |

On the project itself: **Project Settings** (place, time zone, temperature), **Information** (owner, dealer, notes), **Lighting Defaults** (how every new dimmer starts), **Allowed Networks**, **Engraving** (every key of the house in one list, and the file for the order).

![List View: every device and how it is now](pictures/listview.png)

## Keypads

![A keypad: each button with its name, colors, size and what it is connected to](pictures/keypad.png)

The keypad is drawn as it hangs on the wall. For each button: its name, its two colors, how high it is, what it is connected to, and **Program this button**.

## The whole house

![Project Settings: where the house is, time zone, temperature](pictures/project.png)

![Lighting Defaults: how every new dimmer and keypad starts](pictures/defaults.png)


| In Composer you did this | Here you do this |
|---|---|
| Drag a room from Items | The same |
| Search tab, then drag the driver in | **Items > Search**, or **Discovered** for what is on the network |
| Click through the devices to see which light is on | **List View** |
| Set the colors on every keypad by hand | **Lighting Defaults** before you add them, **Apply To...** for those that are there |
| Remove a device and add the new one, then connect everything again | Right-click > **Replace Device...**: it keeps connections and programming where the new one fits |

## Examples

**Add a TV that is on the network.** Items > **Discovered** > Scan, pick the TV, select its room in the tree, **Add**. It gets the driver that fits, at the address where it was found.

**Same colors on ten dimmers.** Set one, press **Apply To...**, tick the other nine.

**The sunset comes at the wrong time.** Select the project, **Project Settings**, type the ZIP code. The town, the numbers and the time zone are offered with it.

---

[← Coming from Composer: where is it now?](coming-from-composer.md) &nbsp; · &nbsp; [Control any device →](control.md)
