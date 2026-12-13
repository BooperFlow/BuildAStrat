#!/usr/bin/env python3
"""Генерирует иконку BuildAStrat (без сторонних библиотек).

Выход: assets/icon/icon_{16,32,64}.rgba (иконка окна), icon_256.png (ярлык Linux),
buildastrat.ico (exe под Windows). Запуск: python3 tools/make_icon.py
"""
import math, struct, zlib, os

OUT = os.path.join(os.path.dirname(__file__), "..", "assets", "icon")
SQ3 = math.sqrt(3)
GOLD, GOLD_D = (214, 180, 110), (150, 120, 66)
NAVY = [(22, 48, 86), (30, 66, 114), (26, 57, 100), (34, 74, 126), (24, 52, 92), (38, 82, 136)]
STONE, SHADOW = (244, 238, 222), (160, 148, 124)


def in_hex(x, y, r):
    ax, ay = abs(x), abs(y)
    return ax <= r * SQ3 / 2 and ay <= r - ax / SQ3


def in_tri(p, a, b, c):
    def s(p1, p2, p3):
        return (p1[0] - p3[0]) * (p2[1] - p3[1]) - (p2[0] - p3[0]) * (p1[1] - p3[1])
    d1, d2, d3 = s(p, a, b), s(p, b, c), s(p, c, a)
    neg = d1 < 0 or d2 < 0 or d3 < 0
    pos = d1 > 0 or d2 > 0 or d3 > 0
    return not (neg and pos)


def sample(x, y):
    """x, y в долях размера, центр (0,0). Возвращает RGBA или None."""
    if not in_hex(x, y, 0.49):
        return None
    if not in_hex(x, y, 0.42):
        return GOLD if in_hex(x, y, 0.47) else GOLD_D
    # мэрия
    if in_tri((x, y), (-0.27, -0.03), (0.0, -0.2), (0.27, -0.03)):
        return STONE
    if -0.29 <= x <= 0.29 and 0.17 <= y <= 0.23:
        return STONE
    if -0.23 <= x <= 0.23 and -0.03 <= y <= 0.17:
        col = int((x + 0.23) / 0.46 * 7)
        return SHADOW if col % 2 == 1 and y > 0.0 else STONE
    a = math.degrees(math.atan2(y, x)) % 360
    k = int(((a + 30) % 360) // 60)
    c = NAVY[k]
    # тонкие спицы между маленькими клетками
    edge = abs(((a + 30) % 60) - 0) < 1.2 or abs(((a + 30) % 60) - 60) < 1.2
    return tuple(min(255, v + 25) for v in c) if edge else c


def render(n, ss=6):
    px = bytearray()
    for j in range(n):
        for i in range(n):
            acc = [0, 0, 0, 0]
            for sj in range(ss):
                for si in range(ss):
                    x = (i + (si + 0.5) / ss) / n - 0.5
                    y = (j + (sj + 0.5) / ss) / n - 0.5
                    c = sample(x, y)
                    if c:
                        acc[0] += c[0]; acc[1] += c[1]; acc[2] += c[2]; acc[3] += 255
            cnt = ss * ss
            a = acc[3] / cnt
            if a > 0:
                w = acc[3] / 255
                px += bytes([int(acc[0] / w), int(acc[1] / w), int(acc[2] / w), int(a)])
            else:
                px += bytes(4)
    return bytes(px)


def png(n, rgba):
    raw = b"".join(b"\x00" + rgba[y * n * 4:(y + 1) * n * 4] for y in range(n))
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def main():
    os.makedirs(OUT, exist_ok=True)
    imgs = {n: render(n) for n in (16, 32, 48, 64, 256)}
    for n in (16, 32, 64):
        open(os.path.join(OUT, f"icon_{n}.rgba"), "wb").write(imgs[n])
    open(os.path.join(OUT, "icon_256.png"), "wb").write(png(256, imgs[256]))
    sizes = (16, 32, 48, 64, 256)
    pngs = [png(n, imgs[n]) for n in sizes]
    head = struct.pack("<HHH", 0, 1, len(sizes))
    off = 6 + 16 * len(sizes)
    dirs, data = b"", b""
    for n, p in zip(sizes, pngs):
        dirs += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(p), off + len(data))
        data += p
    open(os.path.join(OUT, "buildastrat.ico"), "wb").write(head + dirs + data)


if __name__ == "__main__":
    main()
