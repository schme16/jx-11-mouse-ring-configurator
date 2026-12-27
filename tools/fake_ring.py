#!/usr/bin/env python3
"""A stand-in ring for working on the app without the real one.

Makes a Bluetooth-looking HID device with the JX-11's report layout through /dev/uhid (needs
write access to it: the plugdev group on Ubuntu) and plays ring controls into it.

    tools/fake_ring.py [--name JXTEST-1] up down tap key:e9 hold:cd wait:0.5 ...

Words: up, down, left, right (a stroke), tap, key:HEX (a consumer key press and release),
hold:HEX (pressed for half a second), wait:SECONDS. With no words it reads them from stdin,
one line at a time, until end of input.

The device is a real input device while it exists, and the desktop will act on its taps and
strokes unless something has taken it over. Give it a name the app is set to look for
(Settings, "Ring names start with") and wait for the takeover before sending anything.
"""
import os, struct, sys, time

DESC = bytes.fromhex(
    "050c0901a1018503150026800319002a8003751095018100c0050d0904a1018501050d0922a102094215002501"
    "750195018102093281020947810209517505950115002505810205010930750c9501550e653326e80381020931"
    "750c9501550e653326e8038102c0c0050c0901a101850209300940098209a009b509b609e909ea09e209cd0a83"
    "010a96010a23020a24020a2d020a2e021900290115002501750195108102c0"
)
BITMAP = [0x30, 0x40, 0x82, 0xA0, 0xB5, 0xB6, 0xE9, 0xEA, 0xE2, 0xCD, 0x183, 0x196, 0x223, 0x224, 0x22D, 0x22E]
UHID_DESTROY, UHID_CREATE2, UHID_INPUT2 = 1, 11, 12


class Ring:
    def __init__(self, name):
        self.fd = os.open("/dev/uhid", os.O_RDWR)
        req = struct.pack("<128s64s64sHHIIII", name.encode(), b"fa:ke:00:00:00:00", b"00:00:00:00:fa:ce", len(DESC), 5, 0x05AC, 0x0220, 0x0110, 0)
        os.write(self.fd, struct.pack("<I", UHID_CREATE2) + req + DESC)

    def send(self, report):
        os.write(self.fd, struct.pack("<IH", UHID_INPUT2, len(report)) + bytes(report))

    def touch(self, down, x, y):
        xi, yi = round(x * 1000), round(y * 1000)
        self.send([1, 7 if down else 0, xi & 0xFF, (xi >> 8) | ((yi & 0xF) << 4), yi >> 4])

    def stroke(self, x0, y0, x1, y1, steps=8, step_s=0.012):
        for i in range(steps + 1):
            t = i / steps
            self.touch(True, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)
            time.sleep(step_s)
        self.touch(False, x1, y1)

    def key(self, usage, held_s=0.03):
        if usage in BITMAP:
            bits = 1 << BITMAP.index(usage)
            self.send([2, bits & 0xFF, bits >> 8])
            time.sleep(held_s)
            self.send([2, 0, 0])
        else:
            self.send([3, usage & 0xFF, usage >> 8])
            time.sleep(held_s)
            self.send([3, 0, 0])

    def play(self, word):
        if word == "up":
            self.stroke(0.5, 0.7, 0.5, 0.3)
        elif word == "down":
            self.stroke(0.5, 0.3, 0.5, 0.7)
        elif word == "left":
            self.stroke(0.7, 0.5, 0.3, 0.5)
        elif word == "right":
            self.stroke(0.3, 0.5, 0.7, 0.5)
        elif word == "tap":
            self.touch(True, 0.5, 0.5)
            time.sleep(0.03)
            self.touch(False, 0.5, 0.5)
        elif word.startswith("key:"):
            self.key(int(word[4:], 16))
        elif word.startswith("hold:"):
            self.key(int(word[5:], 16), 0.5)
        elif word.startswith("wait:"):
            time.sleep(float(word[5:]))
        else:
            print("unknown word:", word, file=sys.stderr)
        time.sleep(0.05)

    def close(self):
        os.write(self.fd, struct.pack("<I", UHID_DESTROY))
        os.close(self.fd)


def main():
    args = sys.argv[1:]
    name = "JXTEST-1"
    if args[:1] == ["--name"]:
        name, args = args[1], args[2:]
    ring = Ring(name)
    try:
        if args:
            for word in args:
                ring.play(word)
        else:
            for line in sys.stdin:
                for word in line.split():
                    ring.play(word)
    finally:
        ring.close()


if __name__ == "__main__":
    main()
