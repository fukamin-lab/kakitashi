# SPDX-License-Identifier: Apache-2.0
"""Recreate S1 artificial pages on Windows. Only needed to change the corpus."""
from pathlib import Path
import io
import gzip
import random
import tarfile
from PIL import Image, ImageDraw, ImageFont
import numpy as np
pages = {}
random.seed(7)
W, H = (1000, 9000)
F = 'C:/Windows/Fonts/'
jp = ImageFont.truetype(F + 'YuGothR.ttc', 16)
jpb = ImageFont.truetype(F + 'YuGothB.ttc', 24)
mono = ImageFont.truetype(F + 'consola.ttf', 15)
src = '画面を縦に長く撮るときは前の画面と重なる部分を探して新しい行だけを足していく設計の確認用に作った文章でありスクロール量は一定とは限らない'

def words(n):
    return ''.join((random.choice(src) for _ in range(n)))

def new(c=255):
    im = Image.new('L', (W, H), c)
    return (im, ImageDraw.Draw(im))

def save(n, im):
    pages[n] = im.tobytes()

im, d = new()
y = 20
while y < H:
    if random.random() < 0.08:
        d.text((60, y + 14), words(16), font=jpb, fill=10)
        y += 60
    else:
        d.text((60, y), words(random.randint(15, 54)), font=jp, fill=40)
        y += 27
save('article', im)

im, d = new(30)
y = 4
pool = ['    }', '', '    let x = y;', '        return None;', '    if a {']
while y < H:
    s = random.choice(pool) if random.random() < 0.6 else ' ' * 4 * random.randint(0, 4) + ''.join((random.choice('abcdefgh_(){}.;= ') for _ in range(random.randint(8, 60))))
    d.text((40, y), s, font=mono, fill=210)
    y += 20
save('code', im)

im, d = new()
for i, y in enumerate(range(0, H, 32)):
    d.line((0, y, W, y), fill=215)
    for x, t in ((20, 'りんご'), (200, '東京'), (420, '出荷済み'), (640, str(random.randint(1000, 9999)))):
        d.text((x, y + 6), t, font=jp, fill=40)
save('table', im)

im, d = new()
for y in range(0, H, 32):
    d.line((0, y, W, y), fill=215)
    d.text((20, y + 6), '同じ行の内容  出荷済み  1000', font=jp, fill=40)
save('samerows', im)

im, d = new(240)
y = 20
while y < H:
    n = random.randint(1, 4)
    me = random.random() < 0.4
    x = 420 if me else 80
    h = n * 26 + 18
    d.rounded_rectangle((x, y, x + 500, y + h), 14, fill=205 if me else 255)
    if not me:
        d.ellipse((24, y, 64, y + 40), fill=random.randint(90, 200))
    for k in range(n):
        d.text((x + 14, y + 8 + k * 26), words(random.randint(4, 28)), font=jp, fill=30)
    y += h + random.choice([8, 8, 24])
save('chat', im)

im, d = new()
y = 20
while y < H:
    for _ in range(5):
        d.text((60, y), words(40), font=jp, fill=40)
        y += 27
    y += random.randint(400, 700)
save('sparse', im)

r = np.random.default_rng(3)
a = r.normal(size=(H // 30 + 2, W // 25 + 2))
b = np.asarray(Image.fromarray(((a - a.min()) / (a.max() - a.min()) * 255).astype(np.uint8)).resize((W, H), Image.BICUBIC))
save('photo', Image.fromarray(b))

out = Path(__file__).resolve().parents[1] / 'crates/features/src/scroll/pages.tar.gz'
with out.open('wb') as f, gzip.GzipFile(fileobj=f, mode='wb', mtime=0) as packed, tarfile.open(fileobj=packed, mode='w') as archive:
    for name, raw in pages.items():
        entry = tarfile.TarInfo(name + '.raw')
        entry.size = len(raw)
        archive.addfile(entry, io.BytesIO(raw))
