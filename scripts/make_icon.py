#!/usr/bin/env python3
"""Generate the Tetrad app icon (rounded blue tile with four quadrant tiles).

Requires Pillow and macOS `iconutil` when producing the .icns. The generated
assets/AppIcon.icns and assets/icon-1024.png are checked in so builders do not
need Pillow; run this only when changing the icon:

    python3 scripts/make_icon.py            # writes assets/icon-1024.png + assets/AppIcon.icns
    python3 scripts/make_icon.py OUT.iconset  # writes an iconset instead
"""

import os
import shutil
import subprocess
import sys
import tempfile

try:
    from PIL import Image, ImageDraw, ImageFilter
except Exception as exc:  # pragma: no cover - only used manually
    raise SystemExit(
        "Pillow is required to regenerate the icon: pip install pillow"
    ) from exc

SIZE = 1024
SCALE = 2


def lerp(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def make_icon():
    s = SIZE * SCALE
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))

    # Soft drop shadow under the rounded tile
    shadow = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow)
    body = (100 * SCALE, 100 * SCALE, 924 * SCALE, 924 * SCALE)
    radius = 188 * SCALE
    sd.rounded_rectangle(
        (body[0], body[1] + 16 * SCALE, body[2], body[3] + 16 * SCALE),
        radius=radius,
        fill=(6, 28, 62, 95),
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(22 * SCALE))
    img.alpha_composite(shadow)

    # Diagonal blue gradient clipped to the rounded tile
    top = (16, 122, 232)
    bottom = (0, 74, 158)
    grad = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    gd = ImageDraw.Draw(grad)
    for y in range(s):
        t = y / (s - 1)
        gd.line([(0, y), (s, y)], fill=lerp(top, bottom, t) + (255,))
    mask = Image.new("L", (s, s), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle(body, radius=radius, fill=255)
    tile = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    tile.paste(grad, (0, 0), mask)
    img.alpha_composite(tile)

    # Subtle inner top highlight
    hl = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    hd = ImageDraw.Draw(hl)
    hd.rounded_rectangle(
        body, radius=radius, outline=(255, 255, 255, 46), width=6 * SCALE
    )
    img.alpha_composite(hl)

    # Four quadrant tiles with progressive translucent white
    inner_margin = 72 * SCALE
    gap = 36 * SCALE
    cell = (body[2] - body[0] - 2 * inner_margin - gap) // 2
    start_x = body[0] + inner_margin
    start_y = body[1] + inner_margin
    cell_radius = 64 * SCALE
    alphas = [255, 238, 216, 188]
    d = ImageDraw.Draw(img)
    idx = 0
    for iy in range(2):
        for ix in range(2):
            x0 = start_x + ix * (cell + gap)
            y0 = start_y + iy * (cell + gap)
            d.rounded_rectangle(
                (x0, y0, x0 + cell, y0 + cell),
                radius=cell_radius,
                fill=(255, 255, 255, alphas[idx]),
            )
            idx += 1

    return img.resize((SIZE, SIZE), Image.LANCZOS)


def write_iconset(out_dir):
    os.makedirs(out_dir, exist_ok=True)
    base = make_icon()
    for px in (16, 32, 128, 256, 512):
        base.resize((px, px), Image.LANCZOS).save(
            os.path.join(out_dir, f"icon_{px}x{px}.png")
        )
        base.resize((px * 2, px * 2), Image.LANCZOS).save(
            os.path.join(out_dir, f"icon_{px}x{px}@2x.png")
        )


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    assets = os.path.join(root, "assets")
    os.makedirs(assets, exist_ok=True)
    base = make_icon()
    base.save(os.path.join(assets, "icon-1024.png"))

    tmp = tempfile.mkdtemp(prefix="tetrad-iconset-")
    try:
        iconset = os.path.join(tmp, "AppIcon.iconset")
        write_iconset(iconset)
        if len(sys.argv) > 1:
            dest = sys.argv[1]
            if os.path.exists(dest):
                shutil.rmtree(dest)
            shutil.copytree(iconset, dest)
            print(dest)
            return
        icns = os.path.join(assets, "AppIcon.icns")
        subprocess.run(["iconutil", "-c", "icns", iconset, "-o", icns], check=True)
        print(icns)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
