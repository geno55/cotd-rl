"""Contact sheet: python -I sheet.py OUTDIR OUT.png CX CY W H name1 name2 ... (crop box centered at CX,CY, 3x zoom, labels)."""
import sys, os
from PIL import Image, ImageDraw

d, out, cx, cy, w, h = sys.argv[1], sys.argv[2], *map(int, sys.argv[3:7])
names = sys.argv[7:]
Z = 3
tiles = []
for n in names:
    p = os.path.join(d, n + ".png")
    if not os.path.exists(p):
        continue
    im = Image.open(p).convert("RGB")
    box = (max(0, cx - w // 2), max(0, cy - h // 2), min(256, cx + w // 2), min(240, cy + h // 2))
    t = im.crop(box).resize(((box[2] - box[0]) * Z, (box[3] - box[1]) * Z), Image.NEAREST)
    canvas = Image.new("RGB", (t.width, t.height + 14), "white")
    canvas.paste(t, (0, 14))
    ImageDraw.Draw(canvas).text((2, 1), n, fill="black")
    tiles.append(canvas)
cols = min(5, len(tiles))
rows = (len(tiles) + cols - 1) // cols
tw, th = tiles[0].size
sheet = Image.new("RGB", (cols * tw, rows * th), "gray")
for i, t in enumerate(tiles):
    sheet.paste(t, ((i % cols) * tw, (i // cols) * th))
sheet.save(out)
