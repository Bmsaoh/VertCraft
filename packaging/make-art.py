#!/usr/bin/env python3
"""Gera ícone, banner e social preview do VertCraft a partir da identidade do app.
Sem nomes pessoais nos metadados: PNGs salvos sem texto embutido."""
from PIL import Image, ImageDraw, ImageFont
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
ASSETS.mkdir(exist_ok=True)
BG = (16, 18, 22); PANEL = (23, 26, 33)
ACCENT = (45, 212, 168)
VIOLET = (139, 92, 246); TEXT = (232, 234, 240); MUTED = (148, 155, 170)
BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
REG = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"

def draw_icon(size):
    # Logo oficial (Aurora): V solto mint e roxo,
    # sem caixa, sem borda, fundo transparente. Mesma geometria e
    # degradês de `arte::marca` no app — janela, pacotes e README
    # mostram exatamente a mesma marca. A antiga (V dentro de
    # quadrado arredondado escuro com borda verde) não volta.
    import numpy as np
    s = size * 4  # supersampling
    yy, xx = np.mgrid[0:s, 0:s]
    a = (xx + 0.5) / s
    b = (yy + 0.5) / s
    dy = (b - 0.125) / 0.78
    dentro = (dy >= 0.0) & (dy <= 1.0)
    esquerda = a - 0.37 * dy
    direita = a + 0.37 * dy
    roxo = dentro & (direita >= 0.72) & (direita <= 0.98) & (a >= 0.02 + 0.37 * dy)
    mint = dentro & ~roxo & (esquerda >= 0.02) & (esquerda <= 0.28) & (a < 0.76 - 0.37 * dy)
    def mistura(c1, c2, t):
        return tuple(int(round(c1[i] + (c2[i] - c1[i]) * float(t))) for i in range(3))
    rgba = np.zeros((s, s, 4), dtype=np.uint8)
    for mascara, c1, c2 in [(mint, (0x65, 0xF4, 0xC9), (0x21, 0xC7, 0xB4)),
                            (roxo, (0xAE, 0x9C, 0xFF), (0x76, 0x55, 0xED))]:
        ys, xs = np.nonzero(mascara)
        for y, x in zip(ys, xs):
            rgba[y, x] = (*mistura(c1, c2, dy[y, x]), 255)
    img = Image.fromarray(rgba, "RGBA")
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
