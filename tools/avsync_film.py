import sys, subprocess, wave, statistics
import numpy as np

src = sys.argv[1]
fps = 120.0
subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", src, "-vn", "-ac", "1", "-ar", "48000", "/tmp/avs.wav"], check=True)
subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", src, "-an", "-vf", f"fps={fps},scale=32:18,format=gray", "-f", "rawvideo", "/tmp/avs.raw"], check=True)

w = wave.open("/tmp/avs.wav")
a = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(float)
sr = w.getframerate()
win = int(sr * 0.005)
t = np.arange(win) / sr
rs, rc = np.sin(2 * np.pi * 1000 * t), np.cos(2 * np.pi * 1000 * t)
env = np.array([np.hypot((a[i:i + win] * rs).sum(), (a[i:i + win] * rc).sum()) for i in range(0, len(a) - win, win)])
thr = np.median(env) + 0.3 * (env.max() - np.median(env))
beeps = []
for i in range(1, len(env)):
    if env[i] > thr and env[i - 1] <= thr and (not beeps or i * 0.005 - beeps[-1] > 0.5):
        beeps.append(i * 0.005)

g = np.fromfile("/tmp/avs.raw", dtype=np.uint8).reshape(-1, 18 * 32).mean(axis=1)
lo, hi = np.percentile(g, 10), np.percentile(g, 99)
thr = lo + 0.5 * (hi - lo)
flashes = []
for i in range(1, len(g)):
    if g[i] > thr and g[i - 1] <= thr and (not flashes or i / fps - flashes[-1] > 0.5):
        flashes.append(i / fps)

rows = []
for f in flashes:
    if not beeps:
        break
    b = min(beeps, key=lambda x: abs(x - f))
    if abs(b - f) < 0.5:
        rows.append((f, (b - f) * 1000))
print(f"beeps {len(beeps)} flashes {len(flashes)} pairs {len(rows)}")
for f, o in rows:
    print(f"flash {f:7.3f} s  sound minus picture {o:+5.0f} ms")
if len(rows) >= 4:
    x = np.array([r[0] for r in rows])
    y = np.array([r[1] for r in rows])
    m, c = np.polyfit(x, y, 1)
    print(f"median {statistics.median(y):+.0f} ms, first {y[0]:+.0f} ms, last {y[-1]:+.0f} ms, drift {m:+.2f} ms per s")
    print("PASS" if abs(y).max() <= 40 and abs(m) < 0.5 else "FAIL (limit 40 ms, drift under 0.5 ms per s)")
