[Guide](README.md)

# Programming

As in Composer: the event on the left, the script in the middle, the action on the right. You can also say it in your own words.

![Events on the left, the script in the middle, actions on the right](pictures/programming.png)

**By hand**

1. **Device Events**: pick a device, then its event.
2. **Device Actions**: pick a device, then what it should do. Conditionals and loops have their own tabs.
3. **Add to Script**, or drag it to its place.

You can also **type a line** above the script: `turn on kitchen lights`, `if night`, `delay 10 s`.

![With nothing selected, the page asks what you want to do](pictures/ownwords.png)

**In your own words** (needs an AI, see [Work with an AI](ai.md)): write *"When the front door is unlocked after sunset, turn on the hall lights and turn them off again after 5 minutes"* and press **Draft It**. You see the script first. Nothing is in the house until you take it.

| In Composer you did this | Here you do this |
|---|---|
| Double-click an action to add it | The same |
| Search every event for a light that goes on by itself | **Edit > Find in Project...** and type the name of the light |
| Execute | **Execute**, on the script or one line of it |
| Change one device in twenty scripts | **Find and Replace** |
| Print or explain a script | **View > Script as Chart** |

## Example

**Lights off when everybody leaves.** Events: the front door lock, *Locked*. Actions: the room, *Turn the room off*, then the lights, *Off*. Try it with **Execute** before you leave.

---

[← Agents](agents.md) &nbsp; · &nbsp; [Advanced programming →](advanced-programming.md)
