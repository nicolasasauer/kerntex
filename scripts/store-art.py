#!/usr/bin/env python3
"""Store artwork for Partner Center, from the logo and the Store screenshots.

    python scripts/store-art.py

Writes to docs/store/art/:
  poster-1440x2160.png   9:16 poster art (main logo on Windows 11, needed on Xbox)
  boxart-2160x2160.png   1:1 box art
  hero-3840x2160.png     16:9 hero art (top of the listing; must not contain the title)

Needs Pillow. Colours are the logo's: navy #1f2a5c, cream #fbf7ef, gold #ffc94d.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "store" / "art"
LOGO = Image.open(ROOT / "assets" / "logo.png").convert("RGBA")
SHOTS = ROOT / "docs" / "store"

NAVY = (31, 42, 92)
NAVY_DEEP = (18, 24, 54)
CREAM = (251, 247, 239)
GOLD = (255, 201, 77)


def font(size, bold=True):
    for name in (["segoeuib.ttf", "seguisb.ttf"] if bold else ["segoeui.ttf"]):
        p = Path("C:/Windows/Fonts") / name
        if p.exists():
            return ImageFont.truetype(str(p), size)
    return ImageFont.load_default(size)


def gradient(w, h, top=NAVY, bottom=NAVY_DEEP):
    """Vertical navy gradient."""
    col = Image.new("RGB", (1, h))
    for y in range(h):
        t = y / max(h - 1, 1)
        col.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)))
    return col.resize((w, h)).convert("RGBA")


def rounded(img, radius):
    mask = Image.new("L", img.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, *img.size), radius, fill=255)
    out = img.convert("RGBA")
    out.putalpha(mask)
    return out


def paste_with_shadow(canvas, img, xy, radius=24, blur=60, offset=(0, 30), alpha=150):
    """A screenshot as a rounded window with a soft shadow."""
    win = rounded(img, radius)
    pad = blur * 3
    shadow = Image.new("RGBA", (win.width + 2 * pad, win.height + 2 * pad), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle((pad, pad, pad + win.width, pad + win.height), radius, fill=(0, 0, 0, alpha))
    shadow = shadow.filter(ImageFilter.GaussianBlur(blur))
    canvas.alpha_composite(shadow, (xy[0] - pad + offset[0], xy[1] - pad + offset[1]))
    # A thin light outline so the dark screenshot stands off the navy.
    edge = Image.new("RGBA", win.size, (0, 0, 0, 0))
    ImageDraw.Draw(edge).rounded_rectangle((0, 0, win.width - 1, win.height - 1), radius, outline=(255, 255, 255, 60), width=3)
    canvas.alpha_composite(win, xy)
    canvas.alpha_composite(edge, xy)


def shot(name, width):
    img = Image.open(SHOTS / name).convert("RGB")
    return img.resize((width, round(img.height * width / img.width)), Image.LANCZOS)


def centered_text(draw, cx, y, text, fnt, fill):
    w = draw.textlength(text, font=fnt)
    draw.text((cx - w / 2, y), text, font=fnt, fill=fill)


def poster():
    W, H = 1440, 2160
    c = gradient(W, H)
    logo = LOGO.resize((620, 620), Image.LANCZOS)
    c.alpha_composite(logo, ((W - 620) // 2, 230))
    d = ImageDraw.Draw(c)
    centered_text(d, W / 2, 920, "KernTeX", font(170), CREAM)
    centered_text(d, W / 2, 1130, "LaTeX & Typst Editor", font(78, bold=False), GOLD)
    # The editor, cropped at the bottom edge like a window rising into view.
    s = shot("2-editor-dark.png", 1240)
    paste_with_shadow(c, s, ((W - s.width) // 2, 1380))
    return c.convert("RGB")


def boxart():
    S = 2160
    c = Image.new("RGBA", (S, S), NAVY + (255,))
    # The logo's own background is this navy, so its rounded corners disappear.
    logo = LOGO.resize((1700, 1700), Image.LANCZOS)
    c.alpha_composite(logo, ((S - 1700) // 2, (S - 1700) // 2))
    return c.convert("RGB")


def hero():
    W, H = 3840, 2160
    c = gradient(W, H)
    # Gold glow behind the windows.
    glow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse((W * 0.30, H * 0.15, W * 0.95, H * 1.05), fill=GOLD + (70,))
    c.alpha_composite(glow.filter(ImageFilter.GaussianBlur(260)))
    # Light editor behind, dark editor in front; no product title (Store rule).
    light = shot("1-editor-light.png", 2300)
    dark = shot("2-editor-dark.png", 2500)
    paste_with_shadow(c, light, (560, 180), radius=30)
    paste_with_shadow(c, dark, (1180, 620), radius=30, blur=80, alpha=190)
    return c.convert("RGB")


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    for name, make in (("poster-1440x2160.png", poster), ("boxart-2160x2160.png", boxart), ("hero-3840x2160.png", hero)):
        make().save(OUT / name, optimize=True)
        print(OUT / name)
