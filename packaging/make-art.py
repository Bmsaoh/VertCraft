#!/usr/bin/env python3
"""Gera ícone, banner e social preview do VertCraft a partir da identidade do app.
Sem nomes pessoais nos metadados: PNGs salvos sem texto embutido."""
from PIL import Image, ImageDraw, ImageFont
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
ASSETS.mkdir(exist_ok=True)
BG = (16, 18, 22); PANEL = (23, 26, 33)
ACCENT = (45, 212, 168); ACCENT_DARK = (13, 60, 48)
VIOLET = (139, 92, 246); TEXT = (232, 234, 240); MUTED = (148, 155, 170)
BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
REG = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"

def draw_icon(size):
    s = size * 4  # supersampling
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    m = int(s * 0.04)
    d.rounded_rectangle([m, m, s - m, s - m], radius=int(s * 0.24),
                        fill=ACCENT_DARK, outline=ACCENT, width=max(2, int(s * 0.02)))
    w = max(3, int(s * 0.11))
    top = s * 0.28; bot = s * 0.76; cx = s / 2
    d.line([(s * 0.26, top), (cx, bot)], fill=ACCENT, width=w)
    d.line([(cx, bot), (s * 0.74, top)], fill=VIOLET, width=w)
    r = w // 2
    for x, y, c in [(s * 0.26, top, ACCENT), (cx, bot, ACCENT), (s * 0.74, top, VIOLET)]:
        d.ellipse([x - r, y - r, x + r, y + r], fill=c)
    return img.resize((size, size), Image.LANCZOS)

for size in (16, 24, 32, 48, 64, 128, 256, 512):
    draw_icon(size).save(ASSETS / f"icon-{size}.png")
draw_icon(256).save(ASSETS / "vertcraft.png")
draw_icon(256).save(ASSETS / "vertcraft.ico",
                    sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])

def canvas(w, h, title_size, sub_size):
    img = Image.new("RGB", (w, h), BG)
    d = ImageDraw.Draw(img)
    # faixa inferior em gradiente simples accent -> violet
    for x in range(w):
        t = x / w
        c = tuple(int(ACCENT[i] + (VIOLET[i] - ACCENT[i]) * t) for i in range(3))
        d.line([(x, h - 10), (x, h)], fill=c)
    icon = draw_icon(int(h * 0.52))
    ix = int(w * 0.07); iy = (h - icon.height) // 2
    img.paste(icon, (ix, iy), icon)
    tx = ix + icon.width + int(w * 0.045)
    title = ImageFont.truetype(BOLD, title_size)
    sub = ImageFont.truetype(REG, sub_size)
    small = ImageFont.truetype(REG, int(sub_size * 0.82))
    ty = h // 2 - int(title_size * 1.15)
    d.text((tx, ty), "VertCraft", font=title, fill=TEXT)
    d.text((tx, ty + int(title_size * 1.25)), "Drop. Convert. Done.", font=sub, fill=ACCENT)
    d.text((tx, ty + int(title_size * 1.25) + int(sub_size * 1.5)),
           "Conversor e downloader de mídia em Rust", font=small, fill=MUTED)
    return img

canvas(1280, 400, 92, 40).save(ASSETS / "banner.png")
canvas(1280, 640, 110, 46).save(ASSETS / "social-preview.png")
print("arte gerada em", ASSETS)
