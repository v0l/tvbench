#!/usr/bin/env python3
import fcntl
import os
import struct
import sys
import time

KEYS = {
    "Esc": 1, "Escape": 1, "Back": 14, "Backspace": 14, "Tab": 15,
    "Enter": 28, "Return": 28, "Space": 57, "Home": 102, "Up": 103,
    "PageUp": 104, "Left": 105, "Right": 106, "End": 107, "Down": 108,
    "PageDown": 109, "Delete": 111, "Menu": 139, "Slash": 53,
    "F3": 61, "Red": 398,
}
for i, c in enumerate("qwertyuiop"):
    KEYS[c] = 16 + i
for i, c in enumerate("asdfghjkl"):
    KEYS[c] = 30 + i
for i, c in enumerate("zxcvbnm"):
    KEYS[c] = 44 + i
for i, c in enumerate("1234567890"):
    KEYS[c] = 2 + i

EV_SYN, EV_KEY = 0, 1
UI_SET_EVBIT = 0x40045564
UI_SET_KEYBIT = 0x40045565
UI_DEV_CREATE = 0x5501
UI_DEV_DESTROY = 0x5502
BUS_USB = 3


def emit(fd, etype, code, value):
    os.write(fd, struct.pack("llHHi", 0, 0, etype, code, value))


def press(fd, code, hold):
    emit(fd, EV_KEY, code, 1)
    emit(fd, EV_SYN, 0, 0)
    time.sleep(hold)
    emit(fd, EV_KEY, code, 0)
    emit(fd, EV_SYN, 0, 0)


def main():
    args = sys.argv[1:]
    if not args or args[0] in ("-h", "--help"):
        print("usage: uinput_keys.py DELAY_SECONDS KEY [KEY...]  (a number as a key waits that long)")
        return 2
    delay = float(args[0])
    names = args[1:]
    for n in names:
        if n not in KEYS and not n.replace(".", "", 1).isdigit():
            print("unknown key " + n, file=sys.stderr)
            return 2
    fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
    fcntl.ioctl(fd, UI_SET_EVBIT, EV_KEY)
    for code in set(KEYS.values()):
        fcntl.ioctl(fd, UI_SET_KEYBIT, code)
    setup = struct.pack("80sHHHHi", b"tvbench-injector", BUS_USB, 0x1234, 0x5678, 1, 0)
    setup += b"\0" * (4 * 64 * 4)
    os.write(fd, setup)
    fcntl.ioctl(fd, UI_DEV_CREATE)
    try:
        time.sleep(float(os.environ.get("INJECT_SETTLE", "4.5")))
        for n in names:
            if n not in KEYS:
                time.sleep(float(n))
                continue
            press(fd, KEYS[n], 0.05)
            time.sleep(delay)
    finally:
        time.sleep(0.3)
        fcntl.ioctl(fd, UI_DEV_DESTROY)
        os.close(fd)
    return 0


if __name__ == "__main__":
    sys.exit(main())
