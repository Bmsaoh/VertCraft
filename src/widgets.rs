use crate::{arte::*, tema::*};
use eframe::egui::*;

pub fn caixa(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn borda(p: &Painter, r: Rect, raio: u8, c: Color32) {
    p.rect_stroke(r, raio, Stroke::new(1.0_f32, c), StrokeKind::Inside);
}
pub fn texto(p: &Painter, x: f32, y: f32, s: &str, f: FontId, c: Color32) {
    p.text(pos2(x, y), Align2::LEFT_CENTER, s, f, c);
}
pub fn centro(p: &Painter, r: Rect, s: &str, f: FontId, c: Color32) {
    p.text(r.center(), Align2::CENTER_CENTER, s, f, c);
}
pub fn curto(p: &Painter, x: f32, y: f32, w: f32, s: &str, f: FontId, c: Color32) {
    let mut job = text::LayoutJob::simple_singleline(s.to_owned(), f, c);
    job.wrap.max_width = w.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    p.galley(pos2(x, y - g.size().y * 0.5), g, c);
}
pub fn fonte(n: f32) -> FontId {
    FontId::proportional(n)
}
pub fn linha(p: &Painter, a: Pos2, b: Pos2, c: Color32, w: f32) {
    p.line_segment([a, b], Stroke::new(w, c));
}
pub fn icone(p: &Painter, nome: &str, m: Pos2, tam: f32, c: Color32) {
    let escala = tam / 24.0;
    let pt = |x: f32, y: f32| m + vec2(x - 12.0, y - 12.0) * escala;
    let s = Stroke::new((2.0 * escala).max(1.35), c);
    let l = |pontos: &[(i32, i32)]| {
        p.add(Shape::line(
            pontos
                .iter()
                .map(|&(x, y)| pt(x as f32, y as f32))
                .collect(),
            s,
        ));
    };
    let o = |x: f32, y: f32, r: f32| {
        p.circle_stroke(pt(x, y), r * escala, s);
    };
    match nome {
        "mais" => {
            l(&[(4, 12), (20, 12)]);
            l(&[(12, 4), (12, 20)]);
        }
        "x" => {
            l(&[(5, 5), (19, 19)]);
            l(&[(5, 19), (19, 5)]);
        }
        "pasta" => l(&[
            (2, 19),
            (2, 5),
            (8, 5),
            (11, 8),
            (22, 8),
            (22, 19),
            (2, 19),
            (2, 17),
        ]),
        "abrir" => {
            l(&[(3, 19), (1, 5), (9, 5), (11, 8), (20, 8), (20, 11)]);
            l(&[(3, 19), (6, 11), (23, 11), (20, 19), (3, 19)]);
        }
        "seta" => l(&[(5, 8), (12, 15), (19, 8)]),
        "para" => {
            l(&[(3, 12), (21, 12)]);
            l(&[(14, 5), (21, 12), (14, 19)]);
        }
        "ok" => {
            o(12., 12., 9.);
            l(&[(7, 12), (11, 16), (17, 9)]);
        }
        "tempo" => {
            o(12., 12., 9.);
            l(&[(12, 6), (12, 12), (16, 14)]);
        }
        "troca" => {
            l(&[(2, 7), (21, 7), (16, 2)]);
            l(&[(22, 17), (3, 17), (8, 22)]);
        }
        "link" => {
            l(&[
                (10, 8),
                (15, 3),
                (19, 3),
                (22, 6),
                (22, 9),
                (16, 15),
                (13, 15),
            ]);
            l(&[
                (14, 16),
                (9, 21),
                (5, 21),
                (2, 18),
                (2, 15),
                (8, 9),
                (11, 9),
            ]);
            l(&[(8, 16), (16, 8)]);
        }
        "corte" => {
            o(6., 6., 3.);
            o(6., 18., 3.);
            l(&[(8, 8), (20, 20)]);
            l(&[(8, 16), (20, 4)]);
        }
        "efeitos" => {
            l(&[(2, 20), (14, 8), (17, 11), (5, 23), (2, 20)]);
            l(&[(11, 11), (14, 14)]);
            for (x, y) in [(6, 6), (17, 4), (20, 17)] {
                l(&[(x - 3, y), (x + 3, y)]);
                l(&[(x, y - 3), (x, y + 3)]);
            }
        }
        "ajustes" => {
            for (x, y) in [(8, 5), (16, 12), (9, 19)] {
                l(&[(2, y), (x - 3, y)]);
                l(&[(x + 3, y), (22, y)]);
                o(x as f32, y as f32, 2.5);
            }
        }
        "config" => {
            o(12., 12., 3.25);
            let mut pontos = vec![];
            for i in 0..=32 {
                let a = i as f32 * std::f32::consts::TAU / 32.0;
                let r = if i % 4 < 2 { 10.5 } else { 8.4 };
                pontos.push(m + vec2(a.cos(), a.sin()) * (r * escala));
            }
            p.add(Shape::line(pontos, s));
        }
        "iniciar" => {
            p.add(Shape::convex_polygon(
                vec![pt(6., 3.), pt(21., 12.), pt(6., 21.)],
                c,
                Stroke::NONE,
            ));
        }
        "pausa" => {
            p.rect_filled(
                caixa(
                    m.x - 7. * escala,
                    m.y - 8. * escala,
                    5. * escala,
                    16. * escala,
                ),
                1,
                c,
            );
            p.rect_filled(
                caixa(
                    m.x + 2. * escala,
                    m.y - 8. * escala,
                    5. * escala,
                    16. * escala,
                ),
                1,
                c,
            );
        }
        "cheia" => {
            l(&[(3, 9), (3, 3), (9, 3)]);
            l(&[(15, 3), (21, 3), (21, 9)]);
            l(&[(21, 15), (21, 21), (15, 21)]);
            l(&[(9, 21), (3, 21), (3, 15)]);
        }
        "som" | "mudo" => {
            l(&[(3, 9), (3, 15), (7, 15), (12, 20), (12, 4), (7, 9), (3, 9)]);
            if nome == "som" {
                l(&[(15, 9), (17, 12), (15, 15)]);
                l(&[(18, 5), (21, 9), (21, 15), (18, 19)]);
            } else {
                l(&[(16, 9), (22, 15)]);
                l(&[(22, 9), (16, 15)]);
            }
        }
        "desfazer" => {
            l(&[(8, 4), (3, 9), (8, 14)]);
            l(&[(3, 9), (15, 9), (19, 11), (20, 15), (18, 19), (13, 20)]);
        }
        "refazer" => {
            l(&[(16, 4), (21, 9), (16, 14)]);
            l(&[(21, 9), (9, 9), (5, 11), (4, 15), (6, 19), (11, 20)]);
        }
        "repetir" => {
            l(&[(4, 11), (4, 8), (6, 6), (19, 6)]);
            l(&[(15, 2), (19, 6), (15, 10)]);
            l(&[(20, 13), (20, 16), (18, 18), (5, 18)]);
            l(&[(9, 14), (5, 18), (9, 22)]);
        }
        "olho" => {
            o(12., 12., 3.5);
            l(&[
                (2, 12),
                (6, 5),
                (18, 5),
                (22, 12),
                (18, 19),
                (6, 19),
                (2, 12),
            ]);
        }
        "curva" => {
            l(&[(2, 20), (8, 20), (12, 6), (16, 14), (22, 8)]);
            o(12., 6., 2.2);
            o(22., 8., 2.2);
        }
        "parar" => {
            p.rect_filled(Rect::from_center_size(m, Vec2::splat(13.0 * escala)), 2, c);
        }
        "limpar" => {
            l(&[(2, 6), (22, 6)]);
            l(&[(8, 6), (9, 3), (15, 3), (16, 6)]);
            l(&[(5, 7), (6, 21), (18, 21), (19, 7)]);
            l(&[(10, 10), (10, 17)]);
            l(&[(14, 10), (14, 17)]);
        }
        "voltar" => {
            l(&[
                (3, 11),
                (6, 5),
                (12, 3),
                (18, 5),
                (21, 11),
                (20, 17),
                (15, 21),
                (8, 20),
                (6, 18),
            ]);
            l(&[(3, 4), (3, 11), (10, 11)]);
        }
        "download" => {
            l(&[(12, 2), (12, 16)]);
            l(&[(5, 10), (12, 17), (19, 10)]);
            l(&[(3, 16), (3, 21), (21, 21), (21, 16)]);
        }
        "foto" => {
            p.rect_stroke(
                Rect::from_two_pos(pt(2., 3.), pt(22., 21.)),
                3,
                s,
                StrokeKind::Inside,
            );
            l(&[(3, 18), (9, 12), (12, 15), (17, 10), (21, 14)]);
            o(8., 8., 1.5);
        }
        "nota" => {
            l(&[(8, 18), (8, 6), (20, 3), (20, 15)]);
            o(5., 18., 3.);
            o(17., 15., 3.);
        }
        _ => {}
    }
}
#[derive(PartialEq, Clone, Copy)]
pub enum Tipo {
    Acao,
    Normal,
    Leve,
    Parar,
}
pub fn botao(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    r: Rect,
    icone_id: &str,
    label: &str,
    tipo: Tipo,
    habilitado: bool,
) -> Response {
    let id = ui.make_persistent_id(id);
    let mut resp = ui.interact(
        r,
        id,
        if habilitado {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if habilitado {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    let hover = ui
        .ctx()
        .animate_bool_with_time(id.with("cor"), resp.hovered() && habilitado, 0.12);
    let p = ui.painter();
    let (base, ativo, mut tinta) = match tipo {
        Tipo::Acao => (MENTA, cor(0x8AF4D6), TINTA),
        Tipo::Normal => (CAMPO, cor(0x31394C), TEXTO),
        Tipo::Leve => (PAINEL, cor(0x30384B), APOIO),
        Tipo::Parar => (cor(0x32212E), cor(0x4A2937), ERRO),
    };
    if !habilitado {
        tinta = cor(0x8490AA);
    }
    let rr = if resp.is_pointer_button_down_on() {
        r.shrink(1.0)
    } else {
        r
    };
    if tipo != Tipo::Leve || hover > 0.0 {
        let bg = if !habilitado {
            CAMPO
        } else {
            mistura(base, ativo, hover)
        };
        p.rect_filled(rr, 10, bg);
        if matches!(tipo, Tipo::Normal | Tipo::Parar) {
            borda(
                p,
                rr,
                10,
                if tipo == Tipo::Parar {
                    cor(0x5B3547)
                } else {
                    BORDA
                },
            );
        }
    }
    if resp.has_focus() {
        borda(p, r.expand(2.0), 12, LILAS);
    }
    let f = forte(if tipo == Tipo::Acao { 15.0 } else { 14.0 });
    let largura = p
        .layout_no_wrap(label.to_string(), f.clone(), tinta)
        .size()
        .x;
    let extra = if icone_id.is_empty() {
        0.0
    } else if label.is_empty() {
        18.0
    } else {
        26.0
    };
    let x = r.center().x - (largura + extra) / 2.0;
    if extra > 0.0 {
        icone(
            p,
            icone_id,
            pos2(x + 9.0, r.center().y),
            if label.is_empty() { 20.0 } else { 18.0 },
            tinta,
        );
    }
    texto(p, x + extra, r.center().y, label, f, tinta);
    resp
}
/// Seletor de duas opções. As duas ficam sempre à vista; a escolhida
/// ganha fundo menta e texto escuro, sem adivinhar estado.
pub fn alternador(ui: &mut Ui, id: &str, r: Rect, segunda: &mut bool, opcoes: [(&str, &str); 2]) {
    let metade = r.width() / 2.0;
    let lados = [
        caixa(r.left(), r.top(), metade, r.height()),
        caixa(r.left() + metade, r.top(), metade, r.height()),
    ];
    let respostas = [0, 1].map(|i| {
        ui.interact(lados[i], ui.make_persistent_id((id, i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(opcoes[i].1)
    });
    for (i, resp) in respostas.iter().enumerate() {
        if resp.clicked() {
            *segunda = i == 1;
        }
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(ui.make_persistent_id((id, "modo")), *segunda, 0.14);
    let p = ui.painter();
    p.rect_filled(r, 10, CAMPO);
    borda(p, r, 10, BORDA);
    let escolhida = caixa(
        r.left() + 3.0 + (metade - 1.0) * t,
        r.top() + 3.0,
        metade - 5.0,
        r.height() - 6.0,
    );
    p.rect_filled(escolhida, 8, MENTA);
    for i in [0, 1] {
        let ativa = *segunda == (i == 1);
        let tinta = if ativa { TINTA } else { APOIO };
        centro(p, lados[i], opcoes[i].0, forte(14.0), tinta);
        if respostas[i].has_focus() {
            borda(p, lados[i].shrink(2.0), 8, LILAS);
        }
    }
}
/// Vídeo ou áudio no download por link.
pub fn seletor_video_audio(ui: &mut Ui, r: Rect, mp3: &mut bool) {
    alternador(
        ui,
        "download",
        r,
        mp3,
        [
            ("Vídeo · MP4", "Baixar o vídeo em MP4"),
            ("Áudio · MP3", "Baixar só o áudio em MP3"),
        ],
    );
}
pub fn chave(ui: &mut Ui, label: &str, valor: &mut bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    if resp.clicked() {
        *valor = !*valor;
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *valor, 0.14);
    let p = ui.painter();
    texto(p, r.left(), r.center().y, label, forte(14.0), TEXTO);
    let trilho = Rect::from_center_size(pos2(r.right() - 20., r.center().y), vec2(40., 22.));
    p.rect_filled(trilho, 11, mistura(cor(0x47516B), MENTA, t));
    p.circle_filled(
        trilho.left_center() + vec2(11.0 + 18.0 * t, 0.0),
        8.0,
        mistura(TEXTO, TINTA, t),
    );
    if resp.has_focus() {
        borda(p, trilho.expand(3.0), 12, LILAS);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand);
}
pub fn controle(
    ui: &mut Ui,
    nome: &str,
    v: &mut f64,
    min: f64,
    max: f64,
    passo: f64,
    sufixo: &str,
) {
    let (r, linha) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let a = r.left() + 150.0;
    let b = r.right() - 75.0;
    // Só o trilho aceita o toque: clicar no nome ou no valor não muda nada.
    let toque = Rect::from_x_y_ranges(a - 12.0..=b + 12.0, r.y_range());
    let resp = ui.interact(toque, linha.id.with("trilho"), Sense::click_and_drag());
    if let Some(pos) = resp.interact_pointer_pos() {
        let t = ((pos.x - a) / (b - a)).clamp(0.0, 1.0) as f64;
        *v = (((min + t * (max - min)) / passo).round() * passo).clamp(min, max);
    }
    if resp.has_focus() {
        ui.input(|i| {
            if i.key_pressed(Key::ArrowLeft) {
                *v = (*v - passo).max(min);
            }
            if i.key_pressed(Key::ArrowRight) {
                *v = (*v + passo).min(max);
            }
        });
    }
    let x = a + (b - a) * ((*v - min) / (max - min)) as f32;
    let p = ui.painter();
    let y = r.center().y;
    texto(p, r.left(), y, nome, forte(14.0), TEXTO);
    p.rect_filled(caixa(a, y - 2.5, b - a, 5.0), 3, BORDA);
    p.rect_filled(caixa(a, y - 2.5, x - a, 5.0), 3, MENTA);
    p.circle_filled(
        pos2(x, y),
        if resp.hovered() || resp.has_focus() {
            9.0
        } else {
            7.0
        },
        TEXTO,
    );
    let valor = if passo < 1.0 {
        format!("{:.2}", *v).replace('.', ",")
    } else {
        format!("{:.0}", *v)
    };
    p.text(
        r.right_center(),
        Align2::RIGHT_CENTER,
        format!("{valor}{sufixo}"),
        forte(14.0),
        MENTA,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand);
}
/// Trilho arrastável de 0 a 1. Devolve a posição enquanto o dedo ou o
/// mouse está nele.
pub fn trilho(ui: &mut Ui, id: impl std::hash::Hash, r: Rect, fracao: f32) -> Option<f32> {
    let id = ui.make_persistent_id(id);
    let resp = ui
        .interact(r, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let ativo = resp.hovered() || resp.dragged() || resp.has_focus();
    let raio = 5.0 + 2.5 * ui.ctx().animate_bool_with_time(id, ativo, 0.12);
    let (a, b) = (r.left() + 8.0, r.right() - 8.0);
    let nova = resp
        .interact_pointer_pos()
        .map(|pos| ((pos.x - a) / (b - a)).clamp(0.0, 1.0));
    let x = a + (b - a) * nova.unwrap_or(fracao).clamp(0.0, 1.0);
    let y = r.center().y;
    let p = ui.painter();
    p.rect_filled(caixa(a, y - 2.5, b - a, 5.0), 3, BORDA);
    p.rect_filled(caixa(a, y - 2.5, x - a, 5.0), 3, MENTA);
    p.circle_filled(pos2(x, y), raio, TEXTO);
    nova
}
/// Nenhum campo de texto nem botão está com o teclado: os atalhos da
/// tela podem agir sem roubar tecla de ninguém.
pub fn teclado_livre(ui: &Ui) -> bool {
    ui.memory(|m| m.focused().is_none())
}
pub fn acao_modal(ui: &mut Ui, rotulo: &str, ok: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    botao(ui, "confirmar", r, "", rotulo, Tipo::Acao, ok).clicked()
}
