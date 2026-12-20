"""Regenerates the logo assets (committed, so this only runs when the design changes).

    python assets/make_assets.py

Needs Pillow. Outputs next to this script:
  logo.png         512x512 logo (README, release page)
  icon.ico         app icon with 16..256 px sizes (PNG-compressed entries)
  setup-logo.bmp   96x96, composited on the standard dialog grey for the installer window
  header-logo.bmp  48x48, composited on white for the header of the suite window
"""

import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
import math

HERE = Path(__file__).resolve().parent
SCALE = 1024  # drawing canvas; everything is drawn once and downsampled
DIALOG_GREY = (240, 240, 240)
WHITE = (255, 255, 255)


def font(size):
    for name in ("segoeuib.ttf", "arialbd.ttf", "DejaVuSans-Bold.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            continue
    return ImageFont.load_default()


def draw_logo(with_text):
    """A red tile with an emergency beacon (dome, rays, base) and optionally 'EM4'."""
    s = SCALE
    # vertical gradient tile, clipped to a rounded square
    tile = Image.new("RGBA", (s, s))
    px = tile.load()
    top, bottom = (222, 44, 40), (140, 14, 20)
    for y in range(s):
        t = y / (s - 1)
        row = tuple(round(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,)
        for x in range(s):
            px[x, y] = row
    mask = Image.new("L", (s, s), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, s - 1, s - 1), radius=int(s * 0.22), fill=255)
    out = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    out.paste(tile, (0, 0), mask)

    d = ImageDraw.Draw(out)
    cx = s // 2
    # shift the whole beacon up when there is no text row below it
    dy = 0 if with_text else 70
    cy = 560 + dy
    r = 200
    # rays
    for angle in (-90, -90 - 38, -90 + 38, -90 - 76, -90 + 76):
        a = math.radians(angle)
        p1 = (cx + math.cos(a) * (r + 55), cy + math.sin(a) * (r + 55))
        p2 = (cx + math.cos(a) * (r + 135), cy + math.sin(a) * (r + 135))
        d.line([p1, p2], fill=(255, 236, 170, 255), width=34)
        for p in (p1, p2):
            d.ellipse((p[0] - 17, p[1] - 17, p[0] + 17, p[1] + 17), fill=(255, 236, 170, 255))
    # dome: upper half disc, then a highlight
    d.pieslice((cx - r, cy - r, cx + r, cy + r), 180, 360, fill=(255, 244, 205, 255))
    d.pieslice((cx - r + 40, cy - r + 40, cx + r - 40, cy + r - 40), 180, 360, fill=(255, 206, 84, 255))
    d.pieslice((cx - r + 95, cy - r + 95, cx + r - 95, cy + r - 95), 180, 360, fill=(255, 244, 205, 255))
    # base
    d.rounded_rectangle((cx - 255, cy - 6, cx + 255, cy + 100), radius=26, fill=(236, 236, 240, 255))
    d.rounded_rectangle((cx - 305, cy + 92, cx + 305, cy + 170), radius=26, fill=(186, 188, 196, 255))
    if with_text:
        f = font(190)
        text = "EM4"
        w = d.textlength(text, font=f)
        d.text((cx - w / 2, 800), text, font=f, fill=(255, 255, 255, 255))
    return out


def resized(img, size):
    return img.resize((size, size), Image.LANCZOS)


def write_ico(path, entries):
    """entries: list of (size, PNG bytes). Writes an ICO with PNG-compressed images."""
    header = struct.pack("<HHH", 0, 1, len(entries))
    directory = b""
    data = b""
    offset = 6 + 16 * len(entries)
    for size, png in entries:
        w = 0 if size >= 256 else size
        directory += struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, len(png), offset + len(data))
        data += png
    path.write_bytes(header + directory + data)


def png_bytes(img):
    buf = io.BytesIO()
    img.save(buf, "PNG", optimize=True)
    return buf.getvalue()


def main():
    full = draw_logo(with_text=True)
    plain = draw_logo(with_text=False)

    resized(full, 512).save(HERE / "logo.png", optimize=True)

    entries = []
    for size in (16, 24, 32, 48, 64, 128, 256):
        source = full if size >= 64 else plain
        entries.append((size, png_bytes(resized(source, size))))
    write_ico(HERE / "icon.ico", entries)

    small = resized(full, 96)
    background = Image.new("RGBA", small.size, DIALOG_GREY + (255,))
    background.alpha_composite(small)
    background.convert("RGB").save(HERE / "setup-logo.bmp")

    header = resized(full, 48)
    white = Image.new("RGBA", header.size, WHITE + (255,))
    white.alpha_composite(header)
    white.convert("RGB").save(HERE / "header-logo.bmp")


if __name__ == "__main__":
    main()
