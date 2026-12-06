import sys, glob
from PIL import Image

def pic_time(path):
    im = Image.open(path).convert("L")
    w, h = im.size
    fit = min(w / 1280.0, h / 720.0)
    ox, oy = (w - 1280 * fit) / 2, (h - 720 * fit) / 2
    n = 0
    for bit in range(16):
        x = int(ox + (bit * 40 + 20) * fit)
        y = int(oy + (60 + 20) * fit)
        if im.getpixel((x, y)) > 128:
            n |= 1 << bit
    return n / 25.0

for f in sorted(glob.glob(sys.argv[1] + "/*.png")):
    print(f.split("/")[-1], "%.2f" % pic_time(f))
