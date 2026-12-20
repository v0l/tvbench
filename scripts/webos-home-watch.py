import glob
import select
import struct
import subprocess
import sys
import time

code, app, log = int(sys.argv[1]), sys.argv[2], sys.argv[3]
size = struct.calcsize("<IIHHi")
last = 0.0


def note(text):
    with open(log, "a") as f:
        f.write("%.2f %s\n" % (time.time(), text))


def launch(reason):
    out = subprocess.run(
        ["luna-send", "-n", "1", "-f", "luna://com.webos.applicationManager/launch",
         '{"id":"%s"}' % app],
        stdin=subprocess.DEVNULL, capture_output=True, text=True)
    note("launch %s rc=%d %s" % (reason, out.returncode, " ".join(out.stdout.split())))


files = []
for path in glob.glob("/dev/input/event*"):
    try:
        files.append(open(path, "rb", buffering=0))
    except OSError:
        pass
note("watching %d devices" % len(files))
while True:
    ready, _, _ = select.select(files, [], [])
    for f in ready:
        try:
            data = f.read(size)
        except OSError:
            continue
        if len(data) != size:
            continue
        _, _, kind, key, value = struct.unpack("<IIHHi", data)
        if kind == 1 and key == code and value == 1 and time.time() - last > 0.5:
            last = time.time()
            note("home key")
            launch("now")
            for delay in (0.3, 0.7, 1.5):
                time.sleep(delay)
                launch("after %.1fs" % delay)
