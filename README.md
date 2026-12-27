# JX11 Control

Customise and manage the JX-11 Bluetooth ring on Linux: choose what its wheel and buttons do, per
profile and per program, and see its battery and connection at a glance.

The JX-11 is a finger ring sold as a remote for short-video apps and e-readers. It is made for
phones: it has no pointer, and each turn of its wheel or press of a button plays back a canned
finger stroke or tap on an imaginary touchscreen. On a computer those land wherever they happen
to fall on the screen. JX11 Control reads what the ring sends, works out which control was used,
and does what you chose instead.

## What it does

- Maps each ring control to a key combination (held while the ring's button is held), several
  combinations in a row, a mouse button, scrolling by any amount, a shell command, a profile
  switch, or nothing.
- Profiles: whole sets of mappings, switched by hand, from the tray, from a ring control, or
  by the program that has focus (X11).
- Shows the ring's connection and battery, connects, disconnects, pairs and forgets it, and
  warns when the battery is low.
- Takes the ring away from the desktop while it runs, so only your mappings apply, and hands
  it back when paused or stopped.
- A small background service does the work; the settings window is only open when you want it.
- Diagnostics: every report the ring sends, its HID report layout and its Bluetooth services.

## Build and install

```sh
./build.sh                # builds the AppImage and installs it under the applications folder
./build.sh ~/Applications # or name the folder
```

It needs `cargo`, `rsvg-convert` and `appimagetool`. The result is one file of about 5 MB,
`JX11-Control.AppImage`, in a `jx11-control` folder with its launcher and icon. It links to
nothing but the C library; the window uses whatever X11 or Wayland and OpenGL the desktop has.

`packaging/build-appimage.sh` builds `dist/JX11-Control.AppImage` without installing it.

## Use

Start it from the applications menu, or run the AppImage. The window has five pages:

| Page | For |
|---|---|
| Ring | Connection, battery, pairing, whether your mappings are in force |
| Buttons | What each control does, profiles, which programs use which profile |
| Settings | Start at login, tray icon, permissions, the background service |
| Diagnostics | Live reports, the ring's report layout and Bluetooth services |
| Help | How the ring and the app work, and what to do when something is wrong |

On Buttons, use a control on the ring and its row lights up; choose Change to set what it does.
Changes are saved as you make them.

From a terminal:

```
jx11-control                 open the window, starting the service if needed
jx11-control --background    run only the background service (what starts at login)
jx11-control status          how the ring and the service are
jx11-control monitor         print each ring control as it is used, with the raw reports
jx11-control log             print the last things the background service did
jx11-control descriptor      print the ring's HID report layout
jx11-control profile NAME    switch profile
jx11-control pause | resume  hand the ring back to its built-in behaviour, or take it over again
jx11-control start | restart | quit
```

## Permissions

The service needs to read the ring (`/dev/hidraw*`), press keys (`/dev/uinput`) and hold back the
ring's own input. Holding it back works two ways:

- In the kernel, by grabbing the ring's input devices. Works on X11 and Wayland, and needs the
  permission rule below.
- In the X server, by switching the ring's devices off there. Needs no special access, X11 only.
  Used when the first way is not allowed.

Settings has an Install permissions button. It asks for your password and adds one udev rule
(`jx11-control rules` prints it, `jx11-control rules install` installs it) that gives the
person logged in at the computer access to the ring and to `/dev/uinput`.

The rule also tells the desktop to ignore the ring's touchscreen. The ring has no touch
surface, and a desktop that sees a touchscreen appear hides the mouse cursor and takes the
ring's strokes for taps until the app has taken the ring over. With the rule in place, a ring
that is paused or not taken over still works as volume and media keys, and its strokes do
nothing.

## Settings file

`~/.config/jx11-control/config.toml`, plain text and safe to edit or copy to another computer:

```toml
[settings]
device = "JX-"          # rings are found by the start of their Bluetooth name
take_over = true
auto_switch = true
low_battery = 15
swipe_threshold = 0.06

[[profiles]]
name = "Slides"
apps = ["evince", "impress"]

[profiles.map."swipe:up"]
type = "keys"
keys = "pagedown"

[profiles.map."key:000c:00e9"]   # the ring's Volume Up key
type = "scroll"
dir = "up"
amount = 1.5
```

Action types: `nothing`, `keys`, `mouse`, `scroll`, `command`, `profile`.

## Working on it

```sh
cargo test
tools/fake_ring.py up down tap key:e9   # a stand-in ring through /dev/uhid, for work without the real one
```

`docs/ring.md` records what is known about the ring itself. The code is laid out as:

| File | What it holds |
|---|---|
| `src/hid.rs` | HID report descriptor parser and report decoder |
| `src/gesture.rs` | Touch reports to strokes and taps |
| `src/keys.rs` | The one table of keys the app can press |
| `src/config.rs` | Settings, profiles, actions |
| `src/engine.rs` | The background service |
| `src/grab.rs` | Taking the ring away from the desktop |
| `src/uinput.rs` | The virtual keyboard and mouse |
| `src/bluez.rs` | BlueZ over D-Bus |
| `src/ui/` | The settings window |
| `src/ui/theme.rs` | Its colours and type |

The window's look follows Frameling: its Midnight Sketchbook and Paper and Honey colours, and
Nunito, which is in `assets/fonts` with its SIL Open Font License.

## Limits

- One ring at a time.
- Profiles follow the focused program on X11 only.
- The ring's two JieLi vendor channels are listed in Diagnostics and otherwise left alone: no
  settings protocol is known for this ring, and nothing is ever written to them.
