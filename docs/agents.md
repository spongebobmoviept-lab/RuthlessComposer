[Guide](README.md)

# Agents

All agents in one list: lighting scenes, schedules, announcements, notifications, macros, timers, variables, wake and sleep, history and the others.

![Advanced Lighting: a scene, its lights and levels](pictures/agents.png)

![Scheduler: when it runs next, and its script below](pictures/scheduler.png)


| In Composer you did this | Here you do this |
|---|---|
| View > Agents, then Add | **Agents** (left edge) > **Add...** |
| Advanced Lighting | The same name. **Get Light Brightness** takes the levels the lights have now |
| Scheduler | **Scheduler** > **Add scheduled event** |
| Remember which script uses a scene | **Open in Programming** |

## Examples

**A dinner scene.** Set the lights in the room as you like them. **Advanced Lighting** > **Add scene**, **Add Loads**, tick the lights, **Get Light Brightness**. Press **Activate** to try it.

**A message when the garage stays open.** **Push Notification** > **Add push notification**, write the text, and send it from a timer that starts when the door opens.

![Push Notification: the text, and what sends it](pictures/push.png)

**Buttons of your own on the touch screen.** **Custom Buttons** > **Add Menu**.

![Custom Buttons: a menu, its rooms and its buttons](pictures/buttons.png)

Variables, timers and macros are in [Advanced programming](advanced-programming.md).

**Every weekday at 7.** **Scheduler** > **Add scheduled event**. A new one starts at 7:00 AM on weekdays and is off until you switch it on.

---

[← Media](media.md) &nbsp; · &nbsp; [Programming →](programming.md)
