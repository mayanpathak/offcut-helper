"""Draws Offcut Helper's icon from Offcut's own mark: a bold white "O" on the
brand's violet rounded square (`--brand-hover` #7c4dee, the wordmark's first
letter in Offcut's top bar). Python standard library only.

Writes into crates/helper-app/assets/: icon-16.png, icon-32.png and
offcut-helper.ico (16, 24, 32, 48, 64, 256), for the tray and the installer.

Run: python tools/make-icon.py
"""
import os
import struct
import zlib

VIOLET = (0x7C, 0x4D, 0xEE)
WHITE = (255, 255, 255)
SS = 4  # supersampling per axis


def coverage_square(x, y, n, radius):
    """Is (x, y) in a rounded square of side n with corner radius?"""
    cx = min(max(x, radius), n - radius)
    cy = min(max(y, radius), n - radius)
    return (x - cx) ** 2 + (y - cy) ** 2 <= radius ** 2


def in_ring(x, y, n):
    """A bold "O": an ellipse a little taller than wide, with a thick stroke."""
    cx, cy = n / 2, n / 2
    ox, oy = n * 0.30, n * 0.34
    ix, iy = n * 0.15, n * 0.20
    outer = ((x - cx) / ox) ** 2 + ((y - cy) / oy) ** 2 <= 1
    inner = ((x - cx) / ix) ** 2 + ((y - cy) / iy) ** 2 <= 1
    return outer and not inner


def render(n):
    radius = n * 0.22
    rows = []
    for py in range(n):
        row = bytearray()
        for px in range(n):
            bg = fg = 0
            for sy in range(SS):
                for sx in range(SS):
                    x = px + (sx + 0.5) / SS
                    y = py + (sy + 0.5) / SS
                    if coverage_square(x, y, n, radius):
                        bg += 1
                        if in_ring(x, y, n):
                            fg += 1
            total = SS * SS
            a = bg / total
            if bg:
                t = fg / bg
                rgb = [round(VIOLET[i] * (1 - t) + WHITE[i] * t) for i in range(3)]
            else:
                rgb = [0, 0, 0]
            row += bytes(rgb + [round(255 * a)])
        rows.append(bytes(row))
    return rows


def png(rows, n):
    raw = b"".join(b"\x00" + r for r in rows)
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def ico(images):
    """An .ico holding PNG images (allowed since Windows Vista)."""
    head = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries = b""
    data = b""
    for n, blob in images:
        dim = 0 if n >= 256 else n
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(blob), offset + len(data))
        data += blob
    return head + entries + data


def main():
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "helper-app", "assets")
    os.makedirs(out, exist_ok=True)
    images = []
    for n in (16, 24, 32, 48, 64, 256):
        blob = png(render(n), n)
        images.append((n, blob))
        if n in (16, 32):
            with open(os.path.join(out, f"icon-{n}.png"), "wb") as fh:
                fh.write(blob)
    with open(os.path.join(out, "offcut-helper.ico"), "wb") as fh:
        fh.write(ico(images))
    print("wrote", ", ".join(f"{n}px" for n, _ in images))


main()
