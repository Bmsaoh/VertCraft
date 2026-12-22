//! Paisagem desenhada uma vez, na CPU. Sem rede, fotografia ou shader adicional.
use crate::tema::*;
use eframe::egui::*;

pub fn mistura(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let canal = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(
        canal(a.r(), b.r()),
        canal(a.g(), b.g()),
        canal(a.b(), b.b()),
    )
}
fn rand(n: u32) -> f32 {
    let mut k = n.wrapping_mul(2654435761);
    k = (k ^ (k >> 16)).wrapping_mul(2246822519);
    (k ^ (k >> 13)) as f32 / u32::MAX as f32
}
fn ruido(x: f32, seed: u32) -> f32 {
    let i = x.floor() as i32;
    let r = |i: i32| rand((i + 10000) as u32 + seed * 137) - 0.5;
    r(i) + (r(i + 1) - r(i)) * x.fract().abs()
}
fn altura(x: f32, camada: u32) -> f32 {
    let s = camada;
    let dist = (x - 0.61).abs();
    let k = s as f32;
    0.55 + 0.047 * k - dist * (0.24 + 0.175 * k)
        + 0.14 * ruido(x * 11.0, s)
        + 0.08 * ruido(x * 24.0, s + 5)
        + 0.035 * ruido(x * 53.0, s + 19)
        + 0.019 * ruido(x * 104.0, s + 22)
        + 0.009 * ruido(x * 300.0, s + 25)
}
fn pinheiro(img: &mut ColorImage, xx: i32, base: i32, h: i32, c: Color32, seed: u32) {
    let [w, hh] = img.size;
    for j in 0..h {
        let y = base - h + j;
        if y < 0 || y >= hh as i32 {
            continue;
        }
        let t = j as f32 / h as f32;
        let b = 0.38 + 0.48 * (t * 8.0).fract() + rand(j as u32 + seed) * 0.24;
        let r = (0.14 * b * t * h as f32) as i32;
        for x in xx - r..=xx + r {
            if x >= 0 && x < w as i32 {
                img[(x as usize, y as usize)] = c;
            }
        }
    }
}
pub fn vale(ctx: &Context, paleta: usize) -> TextureHandle {
    let (w, h) = if paleta == 0 { (1600, 450) } else { (360, 240) };
    let mut img = ColorImage::new([w, h], FUNDO);
    let (topo, meio, fim, lua, camadas) = match paleta {
        1 => (
            0x4b4285,
            0xf77a69,
            0xffca79,
            0xfff5be,
            [0xf5926b, 0xd4646e, 0x8a3d63, 0x442751, 0x221933],
        ),
        2 => (
            0x13567b,
            0x64dcc6,
            0xf0ffc7,
            0xf5ffe6,
            [0x78d3bf, 0x42a59e, 0x1e757d, 0x134157, 0x0b2335],
        ),
        _ => (
            0x17183e,
            0x7851cf,
            0xffacb7,
            0xffedda,
            [0xb574d4, 0x7852b0, 0x443c91, 0x212862, 0x10162e],
        ),
    };
    let sol = if paleta == 0 { 0.595 } else { 0.58 };
    let horizonte = 0.735;
    let proporcao = w as f32 / h as f32;
    for i in 0..w {
        let x = i as f32 / w as f32;
        let dx = (x - sol) * proporcao;
        let borda = (0.8 - dx.abs() * 0.54).clamp(0.0, 1.0);
        let cristas: [f32; 5] = std::array::from_fn(|k| altura(x, k as u32));
        let gleam = if paleta == 0 { cor(0x45ebed) } else { cor(fim) };
        for j in 0..h {
            let y = j as f32 / h as f32;
            let distancia = (dx * dx + (y - 0.415).powi(2)).sqrt();
            let mut c = mistura(cor(topo), cor(meio), y * 1.9);
            c = mistura(c, cor(fim), ((y - 0.23) * 2.5).max(0.0) * borda);
            c = mistura(c, cor(fim), 0.34 * (1.0 - distancia / 0.52).max(0.0));
            if distancia < 0.205 {
                c = mistura(cor(lua), cor(fim), (y - 0.22) * 1.86);
            }
            if distancia > 0.205 && y < 0.44 && rand((j * w + i) as u32) > 0.99914 {
                c = mistura(c, TEXTO, 0.7);
            }
            if y < horizonte {
                for (k, crista) in cristas.iter().enumerate() {
                    if y >= *crista {
                        c = mistura(cor(camadas[k]), cor(meio), 0.32 * (y - crista) * 3.0);
                        c = mistura(c, gleam, (x - 0.71) * 1.3 * (4 - k) as f32 * 0.52);
                    }
                }
            } else {
                let d = (y - horizonte) / (1.0 - horizonte);
                let fase = rand(j as u32 + 91);
                let r = (dx + (rand(j as u32 + 431) - 0.5) * 0.135).abs();
                c = mistura(cor(camadas[2]), cor(camadas[4]), d);
                c = mistura(c, cor(meio), 0.4 * borda);
                c = mistura(c, gleam, (x - 0.67) * (1.0 - d) * 3.0);
                c = mistura(c, cor(fim), (1.0 - r * 2.4 - d * 0.6) * (0.5 + fase * 0.55));
                if r < 0.035 + fase * 0.17 && fase > 0.66 {
                    c = mistura(c, cor(lua), 0.67 - d * 0.42);
                }
                c = mistura(c, cor(fim), 0.2 * ruido(x * 42.0, j as u32));
            }
            img[(i, j)] = c;
        }
    }
    // Dois promontórios com silhuetas de coníferas.
    for lado in 0..2 {
        let tom = if paleta == 0 && lado == 1 {
            cor(0x0D192A)
        } else {
            cor(camadas[4])
        };
        for i in 0..w {
            let x = i as f32 / w as f32;
            let d = if lado == 0 { 0.515 - x } else { x - 0.688 };
            if d < 0.0 {
                continue;
            }
            let base = (h as f32 * (0.789 + d * 0.89 + 0.035 * ruido(14.0 * x, 4))) as i32;
            let solo = (h as f32 * (0.786 - d * 0.83 + 0.048 * ruido(17.0 * x, 6))) as i32;
            for j in solo.max(0)..base.min(h as i32) {
                img[(i, j as usize)] = tom;
            }
            if i % (if paleta == 0 { 5 } else { 3 }) == 0 {
                let tam = (h as f32 * (0.03 + d * 1.55) * (rand(i as u32) * 0.91 + 0.2)) as i32;
                pinheiro(&mut img, i as i32, solo + 5, tam, tom, i as u32);
            }
        }
    }
    if paleta == 0 {
        for i in 0..w {
            let u = (i as f32 / w as f32 / 0.45).clamp(0.0, 1.0);
            for j in 0..h {
                let c = img[(i, j)];
                img[(i, j)] = mistura(cor(0x191D32), c, u * u * (3.0 - 2.0 * u));
            }
        }
    }
    ctx.load_texture(format!("vale{paleta}"), img, TextureOptions::LINEAR)
}

pub fn degradê(p: &Painter, r: Rect, a: Color32, b: Color32) {
    let mut m = Mesh::default();
    for (pos, c) in [
        (r.left_top(), a),
        (r.right_top(), b),
        (r.right_bottom(), b),
        (r.left_bottom(), a),
    ] {
        m.colored_vertex(pos, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

// Mesmo desenho na janela, na barra da marca e nas exportações PNG.
pub fn marca(n: usize) -> ColorImage {
    let mut pixels = ColorImage::new([n, n], Color32::TRANSPARENT);
    for y in 0..n {
        for x in 0..n {
            let mut soma = [0u32; 4];
            for v in 0..4 {
                for u in 0..4 {
                    let a = (x as f32 + (u as f32 + 0.5) * 0.25) / n as f32;
                    let b = (y as f32 + (v as f32 + 0.5) * 0.25) / n as f32;
                    let dy = (b - 0.125) / 0.78;
                    if !(0.0..=1.0).contains(&dy) {
                        continue;
                    }
                    let esquerda = a - 0.37 * dy;
                    let direita = a + 0.37 * dy;
                    let c = if (0.72..=0.98).contains(&direita) && a >= 0.02 + 0.37 * dy {
                        mistura(cor(0xAE9CFF), cor(0x7655ED), dy)
                    } else if (0.02..=0.28).contains(&esquerda) && a < 0.72 - 0.37 * dy + 0.04 {
                        mistura(cor(0x65F4C9), cor(0x21C7B4), dy)
                    } else {
                        continue;
                    };
                    for (t, z) in soma.iter_mut().zip(c.to_array()) {
                        *t += z as u32;
                    }
                }
            }
            let [r, g, b, a] = soma.map(|z| (z / 16) as u8);
            pixels[(x, y)] = Color32::from_rgba_premultiplied(r, g, b, a);
        }
    }
    pixels
}
pub fn bytes(img: &ColorImage) -> Vec<u8> {
    img.pixels
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect()
}
pub fn salvar(img: &ColorImage, dest: &std::path::Path) -> image::ImageResult<()> {
    image::save_buffer(
        dest,
        &bytes(img),
        img.width() as u32,
        img.height() as u32,
        image::ColorType::Rgba8,
    )
}
