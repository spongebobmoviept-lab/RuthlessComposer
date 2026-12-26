[Guide](README.md)

# Advanced programming

Conditions, loops, variables, timers and macros. Every picture is from the **Example House** that comes with the program (**Plan > Look at the example house**), so you can open the same scripts yourself.

## If and else

![When Away changes: if somebody is home do this, else do that](pictures/ifelse.png)

Read it from the top: *when the variable Away changes, if Away is False, start the scene Welcome; else, remember that the house is empty, wait a second, and set the counter back to 0.*

1. Left: pick the event, here **Variables > Away**.
2. Right: pick what you want to ask about, then the tab **Conditionals**, then the condition.
3. **Add to Script**. What belongs inside the condition is indented under it: drag it there, or **Edit > Move Into the One Above**.
4. Select the condition and press **Else** for the other case.

## The same script as a chart

![Chart: Yes goes one way, No the other](pictures/chart.png)

Press **Chart** above the script. Good for finding a mistake, or for showing a customer what happens.

## And, or

![A warning: away and at least three doors, or ten doors](pictures/andor.png)

*If nobody is home and at least 3 doors were opened, or if 10 doors were opened: send a message.* Select a condition and press **And** or **Or** above the script, then add the next one.

## Loops

Pick a device or a variable on the right, then the tab **Loops**. What is inside is repeated while the condition is true.

> Always put a **Delay** in a loop. **Break** leaves the loop, **Stop** ends the whole script. Other scripts go on.

## Variables

![Variables: what you made yourself, and its value now](pictures/variables.png)

Something the house should remember: is somebody home, how many doors, the last message. **Agents > Variables > Add variable**, then choose the kind: yes or no, a number, or text. In a script you can set it, add, subtract, multiply, or take the value of another one. **Tools > Variable Watch** shows how they change while you press buttons.

## Timers

![Timer: how long, and what happens at the end](pictures/timer.png)

*Turn the hall light off 3 minutes after the last motion.* The motion sensor's script starts the timer. The timer's own script turns the light off. Motion again starts it from the beginning.

## Macros

![Macros: one script with a name, and everything that uses it](pictures/macros.png)

One script with a name, used in many places. Here a keypad in the entry, a keypad beside the bed, and a button on the touch screen all run **House Asleep**. Change it once, and it is changed everywhere. **Used in Programming** shows who runs it.

## Work with long scripts

![The Edit menu in Programming](pictures/editmenu.png)

| You want to | Do this |
|---|---|
| Put a note into a script | **Comment**, or Ctrl+J |
| Try one line | Select it, then **Execute** |
| Switch a line or an event off for a while | **Edit > Disable Item** or **Disable Event** |
| Copy a script to another event | **Copy All**, go there, **Paste** |
| Change one device everywhere | **Find and Replace...**, Ctrl+R |
| Find who switches a light | **Find in Project...**, Ctrl+Shift+F |
| Take back a mistake | **Undo**, Ctrl+Z |

---

[← Programming](programming.md) &nbsp; · &nbsp; [Navigator and touch screen →](navigator.md)
