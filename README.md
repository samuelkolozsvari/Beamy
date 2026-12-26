# Beamy

Simple DMX lighting control for one universe. Patch your lamps, design scenes, and play them live.

It works with the **Eurolite USB-DMX512 PRO MK2** interface.

## Install

Download the installer for your system from the [latest release](https://github.com/samuelkolozsvari/Beamy/releases/latest).

- **macOS 11 or later:** open the `.dmg` and drag Beamy to Applications. The app has no Apple certificate, so macOS blocks it the first time. Open it once, then go to System Settings > Privacy & Security and click "Open Anyway".
- **Windows 10 or later (64-bit):** run the setup `.exe`. If SmartScreen appears, click "More info", then "Run anyway". When Windows Firewall asks, allow private networks, so phones and Companion can reach Beamy. Windows normally installs the driver of the USB interface by itself. If Beamy shows "No interface", install the [FTDI VCP driver](https://ftdichip.com/drivers/vcp-drivers/).

## Use

1. **Patch:** add your lamps at the DMX address shown on each lamp. Drag a lamp to move it.
2. **Design:** select lamps, pick a colour and brightness, and save the look as a scene. A scene controls only the lamps that were selected.
3. **Live:** click a scene to turn it on, and again to turn it off. "Arrange" lets you move the buttons.

- **Groups:** in "Arrange", drag buttons together until they touch. Joined scenes take turns: turning one on turns the others off. Scenes with a gap between them run at the same time.
- **Priority:** when scenes that are on share a lamp, it shows the one with the highest priority. The other stays on and takes over when that one goes off. With the same priority, the scene with fewer lamps wins, then the latest. Right-click a scene and choose "Edit scene..." to change it.
- **Fade:** the time on the left counts for all scenes. Right-click a scene and choose "Edit scene..." to give it its own.
- **Live mode** (top left on Design and Live) keeps your design work off the lamps. You can still make, load and save scenes on Design. The lamps only show what you play on Live, on your phone or with Companion.
- **Different lamps in one scene:** select several lamps and set each one under "Brightness of each lamp". The Brightness fader on top sets them all to the same level.
- **Exact values:** click a number to type it: brightness, master, or red, green and blue from 0 to 255.
- **Effects** for colour lamps are on Design: Rainbow, Colour fade, Pulse, Wave, Chase, Sparkle and Fire. They are saved with the scene.
- **Copy settings** and **Paste settings** move a look between lamps of the same type. They are also in the right-click menu of a lamp.

Beamy keeps the computer awake while it is open. Closing the lid of a laptop still puts it to sleep.

Open and save projects under **Settings**. Changes are saved by themselves. `examples/Small stage.beamy` is a project to try.

## Web control and Companion

**Settings** shows the address of the web control, for example `http://192.168.1.20:8765`. Open it on a phone to switch scenes.

For [Bitfocus Companion](https://bitfocus.io/companion), right-click a scene and choose "Copy Companion address". Add the connection "Generic: HTTP Requests" and give a button the action "GET" with that address.

| Address | What it does |
| --- | --- |
| `/scene/<id>/toggle`, `/on`, `/off` | Switches a scene |
| `/blackout/toggle`, `/on`, `/off` | Switches the blackout |
| `/scenes` | Lists the scenes and which are on, as JSON |

There is no password. Anyone on the same network can use these addresses. You can turn web control off in Settings.

## Build

You need [Rust](https://rustup.rs).

```sh
cargo run --release
```

`packaging/macos.sh` builds the macOS installer. Pushing a tag such as `v1.0.0` builds both installers and publishes a release.
