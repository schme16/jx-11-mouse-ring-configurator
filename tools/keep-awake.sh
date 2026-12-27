#!/bin/sh
# A trial for the ring dropping its connection while in use.
#
# The ring asks the computer for a link on which it may sleep through up to 100 beats (0.9 s)
# whenever it has nothing to send, and which counts as lost after 3 s of silence. Each time a
# JX ring connects, this asks it to answer every beat instead (latency 0) and allows 5 s.
# Nothing is stored: stop this with Ctrl+C and the ring's next connection is as before.
# The ring uses more battery while it is connected this way.
#
# Usage: sudo tools/keep-awake.sh
# Needs hcitool (the bluez package). "jx11-control log" shows whether the ring still drops.
[ "$(id -u)" = 0 ] || { echo "Run it with sudo: changing a Bluetooth link needs it." >&2; exit 1; }
command -v hcitool >/dev/null || { echo "hcitool not found (it comes with the bluez package)." >&2; exit 1; }
echo "Watching for the ring. Ctrl+C stops."
last=
while :; do
    dev=
    for u in /sys/bus/hid/devices/*/uevent; do
        if grep -qs '^HID_NAME=JX-' "$u"; then dev=$u; fi
    done
    if [ -z "$dev" ]; then
        last=
    elif [ "$dev" != "$last" ]; then
        addr=$(sed -n 's/^HID_UNIQ=//p' "$dev" | tr a-f A-F)
        handle=$(hcitool con | awk -v a="$addr" '$2 == "LE" && $3 == a { print $5 }')
        if [ -n "$handle" ]; then
            sleep 3 # let the computer finish setting the connection up
            # hcitool gives up after a few seconds and reports a timeout; the change still
            # goes through about ten seconds after it is asked for.
            hcitool lecup --handle "$handle" --min 6 --max 6 --latency 0 --timeout 500 >/dev/null 2>&1
            echo "$(date '+%H:%M:%S') ring connected: asked it to stay awake between presses"
            last=$dev
        fi
    fi
    sleep 2
done
