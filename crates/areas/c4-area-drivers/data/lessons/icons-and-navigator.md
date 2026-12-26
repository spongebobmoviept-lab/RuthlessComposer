# icons-and-navigator
Read this when a driver's button, icon or list entry is missing, blank, old, or should change with a state.

## Pictures
- PNG only; no working way for SVG was found.
- Sizes for the apps: 70, 90, 300, 512, 1024 pixels square, one file for each, such as `www/icons/experience_300.png`. Composer: 16 (small) and 32 (large), at 96 dpi.
- Every size and state must stand in driver.xml and exist in the package. Make the entries with a script and check both sides: one wrong path gives a blank tile without an error.
```xml
<navigator_display_option proxybindingid="5001">
  <display_icons>
    <Icon height="300" width="300">controller://driver/my_driver/icons/experience_300.png</Icon>
    <state id="On"><Icon height="300" width="300">controller://driver/my_driver/icons/on_300.png</Icon></state>
  </display_icons>
</navigator_display_option>
```
- Keep the plain set outside `<state>` as well: with only `<state id="default">` a tile stayed blank in one case.
- Thin shapes on a transparent ground can look like an empty tile: use strong ones.

## Changing the icon
- `C4:SendToProxy(5001, "ICON_CHANGED", {icon="On", icon_description=""}, "NOTIFY")` on a `uibutton`. The description is added to the name ("Lamp: On").
- Send it in `OnDriverLateInit` as well, or the tile shows the wrong state after a restart.
- A picture made at run time: write it into the driver's own folder (`C4:FileSetDir("C4Z")`) and add `?v=<number>` to the address. Make it again at start.
- Screens keep icons for long. The safe way to a new picture is a new file name in the package and in driver.xml, then refresh.
- One driver with a list property "Icon" is better than fifty drivers with one picture each.

## A tile that does not appear
1. New experience buttons start hidden in every room. Composer: the room > Navigator > the menu (Watch, Listen, More...) > Show. Or from the driver:
   `C4:SendToDevice(roomId, "SET_DEVICE_HIDDEN_STATE", {PROXY_GROUP="OrderedWatchList", DEVICE_ID=proxyId, IS_HIDDEN=false})`. Groups: `OrderedWatchList`, `OrderedListenList`, `OrderedLightList`, `OrderedComfortList`, `OrderedSecurityList`, `OrderedBlindList`, `ALL`.
2. Then File > Refresh Navigators.
3. Still missing in Composer's own list: driver.xml has no `<proxies>`. A driver without a real proxy names itself as one (its own file name), or has `<combo>true</combo>`.
4. Compare driver.xml with a readable driver of the same proxy: `combo`, a `name` on the proxy, `controlmethod`. One pool driver was in no list until these matched.
- Hide only what belongs to your driver, and only when asked. People order their menus by hand.

## Experience button
- A tap arrives as `SELECT` in `ReceivedFromProxy`. Compare without looking at capitals.
- The room it was tapped in comes with it; keep it in a variable (such as `LAST_ROOM_SELECTED`) so that programming can use it.
- With a web address in the capabilities the tap opens the page instead.

## Messages on screens
- `SHOW_POPUP {MESSAGE, SHOWOK, DELAY, IMGURL}` and `HIDE_POPUP` to each `uidevice` of the project. Spread them out when there are many screens.

## Not possible
- No proxy of your own design. The screens draw what the proxy knows: choose the nearest one, use its extras, or show a web page.
- No free text or PIN entry in the apps except in proxies that have it.
- Proxies cannot appear or vanish at run time: hide them in the rooms.
