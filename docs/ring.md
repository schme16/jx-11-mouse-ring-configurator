# The JX-11 ring: what is known

Read from a JX-11 bought in 2026 (firmware 0.0.1), with BlueZ on Linux, plus the maker's
manuals. Rings sold under this name come from more than one factory and firmware batch, so
check a new one with `jx11-control descriptor` and the Diagnostics page.

## Identity

| | |
|---|---|
| Sold as | JX-11, JX-11PRO "multifunction mobile phone ring remote control" |
| Makers (FCC) | Dongguan Jinxu Electronics (2BG83-JX-11, 2BG83-JX-11PRO), Dongguan Xincheng Electronic Technology (2BTEH-JX-11) |
| Radio | Bluetooth 5.3 Low Energy, HID over GATT |
| Chip | JieLi. Device Information says maker `zhuhai_jieli`, model `hid_mouse`, which is the name of an example in JieLi's SDK |
| Name | `JX-11` |
| PnP ID | Bluetooth SIG source, vendor 05AC, product 0220, version 1.1.0. That is an Apple keyboard's id, borrowed so phones accept it |
| Appearance | 0x03C1 (keyboard) |
| Battery | About 40 mAh, USB-C, about an hour to charge |

Linux binds it to `hid-multitouch` and makes three input devices: a touchscreen called
`JX-11` and two called `JX-11 Consumer Control`.

## Report layout

```
Report 1: Touch Screen, 4 bytes
    bit  0  tip switch
    bit  1  in range
    bit  2  confidence
    bit  3  contact id, 5 bits, 0..5
    bit  8  X, 12 bits, 0..1000
    bit 20  Y, 12 bits, 0..1000
Report 2: Consumer Control, 2 bytes, one bit each:
    Power, Menu, Mode Step, VCR Plus, Next Track, Previous Track, Volume Up, Volume Down,
    Mute, Play/Pause, Media Player, Browser, Home, Back, Zoom In, Zoom Out
Report 3: Consumer Control, 2 bytes: one 16-bit usage, 0..0x380
```

Raw descriptor:

```
050c0901a1018503150026800319002a8003751095018100c0050d0904a1018501050d0922a102094215002501
750195018102093281020947810209517505950115002505810205010930750c9501550e653326e80381020931
750c9501550e653326e8038102c0c0050c0901a101850209300940098209a009b509b609e909ea09e209cd0a83
010a96010a23020a24020a2d020a2e021900290115002501750195108102c0
```

The ring has no touch surface. Report 1 carries scripted strokes: the firmware puts an
imaginary finger down, moves it and lifts it, which is what scrolls a phone.

## Bluetooth services

| Service | Characteristic | Access | Value read |
|---|---|---|---|
| Generic Attribute 1801 | Service Changed 2a05 | indicate | |
| Device Information 180a | Maker 2a29 | read | `zhuhai_jieli` |
| | Model 2a24 | read | `hid_mouse` |
| | Serial 2a25 | read | `000000` |
| | Hardware 2a27, Firmware 2a26, Software 2a28 | read | `0.0.1` |
| | System ID 2a23 | read | eight zero bytes |
| | PnP ID 2a50 | read | `01 ac 05 20 02 10 01` |
| Battery 180f | Battery Level 2a19 | read, notify | percentage |
| Human Interface Device 1812 | | | claimed by BlueZ, not listed over D-Bus |
| Vendor ae40 | ae41 | write without response | |
| | ae42 | notify | |
| Vendor ae30 | ae01, ae03 | write without response | |
| | ae02, ae04 | notify | |
| | ae05 | indicate | |
| | ae10 | read, write | `00 00 00 00` |

ae30 with ae01 to ae05 and ae10 is the pass-through data service from JieLi's SDK examples.
No companion app or settings protocol is known for this ring, and nothing has been written to
either vendor service: what a write would do is unknown, and a wrong one could plausibly put
the chip into its update mode.

## What the controls send

Captured from the ring in the mode it starts in. Coordinates are X,Y on the 0..1000 touch
area; Y runs past 1000 on the downward stroke.

| Control | Reports | In the app |
|---|---|---|
| Wheel, one way | Report 1: hover at 500,620, finger down, six points up to 500,0, lift, hover at 500,470. Nine reports in 40 to 300 ms | Stroke up |
| Wheel, the other way | Report 1: hover at 500,350, finger down, seven points down to 500,1200, lift | Stroke down |
| One side key | Report 1: hover at 300,500, finger down at 300,505, five points across to 800,505, lift, hover at 900,500 | Stroke right |
| The other side key | Report 1: the mirror image, 700,505 across to 200,505 | Stroke left |
| A key that taps | Report 1: finger down and up at 500,400, twice, in about 45 ms | Double tap |
| Camera key | Report 3: Volume Down (00ea) then release, and on the next press Volume Up (00e9) then release, in turn | Camera key |

- One wheel notch is one stroke. Spun fast, strokes arrive two or three a second, and a
  stroke can stall for up to half a second part-way before it finishes.
- A report with only the in-range bit set (a hovering finger) comes before and after most
  strokes. It carries no information the app needs.
- The camera key takes turns between the two volume keys so that a phone's volume does not
  drift while it works as a shutter. Press and release arrive together, so how long it was
  held cannot be told.
- Report 2 (the sixteen-key bitmap) has not been seen in use.

## Controls and modes, from the manuals

Which physical key sends which report above, and what the second mode sends, are not yet
checked.

- A wheel, with left and right keys beside it.
- Two modes, switched by holding left and right together for three seconds (blue light on for
  five). Mode 1 is for short videos, reading and media; mode 2 for the camera and slow scrolling.
- A one-second press swaps the wheel between up-and-down and left-and-right strokes (blue
  light on for three).
- Single, double, triple and long presses are told apart by the ring itself and sent as
  different strokes or keys.
- Lights: flashing blue, pairing; red, charging; blue or off on the charger, full.
- It sleeps after about ten minutes without use and reconnects on the next press.

## Behaviour seen on Linux

- Reconnects by itself once trusted; each connection makes a new hidraw node and new input
  devices.
- Left alone, GNOME treats report 1 as a touchscreen, so strokes and taps land on whatever is
  under the mapped point of the screen.
- GNOME hides the mouse cursor whenever a touchscreen is plugged in, and the ring is one each
  time it connects. The cursor comes back on the next movement of a mouse. JX11 Control makes
  that movement itself once it has taken the ring over, which was not enough on the desktop
  it was tried on. Its permission rule sets `LIBINPUT_IGNORE_DEVICE` on the touchscreen, so
  that X and Wayland desktops never see one.
- The link drops in bursts. Twice in one afternoon it dropped three to five times within a
  few minutes, then held for half an hour or more of use. Both bursts began with the first
  use after a long rest: once as the ring woke from sleep, once after nine idle minutes on
  a live connection. The one drop caught in a Bluetooth trace was a supervision timeout
  (reason 0x08): the ring stopped being heard for three seconds. The connection runs at an
  8.75 ms interval with a peripheral latency of 100 and a 3 s timeout, which lets the ring
  sleep through 875 ms at a time. The computer's adapter was a MediaTek MT7922. Whether the
  ring, the adapter or those settings are at fault is not known.
- A script that read every readable characteristic three seconds into each connection was
  running during the first burst and not the second, so it was not the cause.
- The Power bit of report 2 would reach the desktop as the power key. JX11 Control maps it to
  nothing by default.
