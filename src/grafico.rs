//! Gráfico da curva de velocidade: tira de quadros com o corte, régua,
//! curva, pontos e agulha.
//!
//! A cor conta a velocidade: lilás é lento, menta é rápido, e a linha
//! tracejada no meio é a velocidade normal. A escala é de razão, então
//! 2x e 0,5x ficam à mesma distância de 1x.

use crate::arte::mistura;
use crate::previa::relogio_fino;
use crate::tema::*;
use crate::widgets::*;
use eframe::egui::{epaint::PathStroke, *};
use std::time::Instant;
use vertcraft::curva::{VEL_MAX, VEL_MIN};
use vertcraft::{Curva, PontoCurva};

/// Raio desenhado e raio que aceita o toque (44 px de alvo).
const RAIO: f32 = 9.0;
const RAIO_TOQUE: f32 = 22.0;
/// Clicar a esta distância da linha cria o ponto em cima dela.
const PERTO_DA_LINHA: f32 = 24.0;
/// Distância em que o ponto gruda numa linha da grade ou na agulha.
const IMA: f32 = 7.0;
/// Menor distância entre pontos, em segundos.
const VAO: f64 = 0.02;
const VELOCIDADES: [(f64, &str); 5] = [
    (4.0, "4x"),
    (2.0, "2x"),
    (1.0, "1x"),
    (0.5, "0,5x"),
    (0.25, "0,25x"),
];
const MORFO: f32 = 0.18;

/// O que o gráfico precisa saber do vídeo.
pub struct Cena<'a> {
    pub duracao: f64,
    pub tempo: f64,
    pub onda: &'a [f32],
    /// Quadros do vídeo espalhados na duração: (instante, imagem).
    pub tira: &'a [(f64, TextureHandle)],
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Arrasto {
    /// Distância entre o cursor e o centro do ponto ao pegar.
    Ponto(Vec2),
    Inicio(f32),
    Fim(f32),
    Agulha,
    Mover(f32, f64),
}

#[derive(Default)]
pub struct Grafico {
    pub selecionado: Option<usize>,
    arrasto: Option<Arrasto>,
    /// Trecho visível; `None` mostra o vídeo inteiro.
    vista: Option<(f64, f64)>,
    /// Curva anterior, para a troca de modelo deslizar até a nova.
    morfo: Option<(Curva, Instant)>,
    /// Quando o último ponto nasceu: o segundo clique de um clique duplo
    /// não pode apagar o ponto que o primeiro criou.
    criado: Option<Instant>,
    /// Lugar do balão enquanto um número dele é editado: o ponto anda, o
    /// campo sob o cursor não.
    balao_fixo: Option<(usize, Pos2)>,
}

/// Número que aceita arrastar e digitar com vírgula.
fn campo_numero<'a>(v: &'a mut f64, passo: f64, sufixo: &'static str) -> DragValue<'a> {
    DragValue::new(v)
        .speed(passo)
        .custom_formatter(move |n, _| format!("{}{sufixo}", numero(n)))
        .custom_parser(|s| {
            let limpo: String = s
                .chars()
                .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.'))
                .collect();
            limpo.replace(',', ".").parse().ok()
        })
}

pub fn numero(v: f64) -> String {
    let texto = format!("{v:.2}");
    let texto = texto.trim_end_matches('0').trim_end_matches('.');
    texto.replace('.', ",")
}

/// Altura de uma velocidade no gráfico, de 0 (mais lenta) a 1.
fn altura(v: f64) -> f32 {
    ((v / VEL_MIN).ln() / (VEL_MAX / VEL_MIN).ln()) as f32
}

fn velocidade(altura: f32) -> f64 {
    VEL_MIN * (VEL_MAX / VEL_MIN).powf(altura.clamp(0.0, 1.0) as f64)
}

pub fn cor_da_velocidade(v: f64) -> Color32 {
    cor_da_altura(altura(v))
}

fn cor_da_altura(a: f32) -> Color32 {
    mistura(LILAS, MENTA, a.clamp(0.0, 1.0))
}

/// Traço da curva colorido pela altura de cada ponto.
fn traco(largura: f32, alfa: f32, topo: f32, base: f32) -> PathStroke {
    PathStroke::new_uv(largura, move |_, pos| {
        cor_da_altura((base - pos.y) / (base - topo)).gamma_multiply(alfa)
    })
}

/// Miniatura da curva para os cartões de modelo.
pub fn miniatura(p: &Painter, r: Rect, curva: &Curva, duracao: f64, forte: bool) {
    let y = |v: f64| r.bottom() - r.height() * altura(v);
    let pontos: Vec<Pos2> = (0..=40)
        .map(|i| {
            let x = i as f32 / 40.0;
            let v = curva.velocidade_em(x as f64 * duracao);
            pos2(r.left() + r.width() * x, y(v))
        })
        .collect();
    let meio = y(1.0);
    linha(
        p,
        pos2(r.left(), meio),
        pos2(r.right(), meio),
        cor(0x353E57),
        1.0,
    );
    let alfa = if forte { 1.0 } else { 0.85 };
    p.add(Shape::line(pontos, traco(2.2, alfa, r.top(), r.bottom())));
}

/// Áreas do gráfico e conversão entre tela e valores.
struct Mapa {
    tira: Rect,
    regua: Rect,
    /// Onde os pontos podem estar; o fundo passa um pouco dela.
    area: Rect,
    fundo: Rect,
    vista: (f64, f64),
    duracao: f64,
}

impl Mapa {
    fn novo(r: Rect, duracao: f64, vista: (f64, f64)) -> Self {
        let (a, b) = (r.left() + 52.0, r.right() - 20.0);
        let tira = Rect::from_min_max(pos2(a, r.top() + 10.0), pos2(b, r.top() + 46.0));
        let regua = Rect::from_min_max(pos2(a, tira.bottom()), pos2(b, tira.bottom() + 22.0));
        let fundo = Rect::from_min_max(
            pos2(a - 12.0, regua.bottom()),
            pos2(b + 12.0, r.bottom() - 8.0),
        );
        let area = Rect::from_min_max(pos2(a, fundo.top() + 14.0), pos2(b, fundo.bottom() - 14.0));
        Self {
            tira,
            regua,
            area,
            fundo,
            vista,
            duracao,
        }
    }
    fn x(&self, t: f64) -> f32 {
        let f = (t - self.vista.0) / (self.vista.1 - self.vista.0);
        self.area.left() + self.area.width() * f as f32
    }
    fn tempo(&self, x: f32) -> f64 {
        let f = (x - self.area.left()) / self.area.width();
        let t = self.vista.0 + (self.vista.1 - self.vista.0) * f as f64;
        t.clamp(0.0, self.duracao)
    }
    fn y(&self, v: f64) -> f32 {
        self.area.bottom() - self.area.height() * altura(v)
    }
    fn velocidade(&self, y: f32) -> f64 {
        velocidade((self.area.bottom() - y) / self.area.height())
    }
    fn pos(&self, p: &PontoCurva) -> Pos2 {
        pos2(self.x(p.tempo), self.y(p.velocidade))
    }
    fn visivel(&self, x: f32) -> bool {
        (self.area.left() - 1.0..=self.area.right() + 1.0).contains(&x)
    }
}

impl Grafico {
    pub fn arrastando(&self) -> bool {
        self.arrasto.is_some()
    }

    /// Chamar antes de trocar a curva inteira (modelo, desfazer).
    pub fn animar_desde(&mut self, curva: &Curva) {
        self.morfo = Some((curva.clone(), Instant::now()));
        self.selecionado = None;
    }

    /// Apaga o ponto selecionado; as pontas voltam a 1x.
    pub fn apagar(&mut self, curva: &mut Curva) {
        let Some(i) = self.selecionado else { return };
        if i == 0 || i + 1 >= curva.pontos.len() {
            if let Some(p) = curva.pontos.get_mut(i) {
                p.velocidade = 1.0;
            }
        } else {
            curva.pontos.remove(i);
            self.selecionado = None;
        }
    }

    /// Move o ponto `i` respeitando os vizinhos. As pontas não andam no
    /// tempo.
    pub fn mover(curva: &mut Curva, i: usize, tempo: f64, velocidade: f64) {
        let n = curva.pontos.len();
        if i >= n {
            return;
        }
        if i > 0 && i + 1 < n {
            let (a, b) = (curva.pontos[i - 1].tempo, curva.pontos[i + 1].tempo);
            let meio = (a + b) / 2.0;
            let (min, max) = ((a + VAO).min(meio), (b - VAO).max(meio));
            curva.pontos[i].tempo = ((tempo * 1000.0).round() / 1000.0).clamp(min, max);
        }
        curva.pontos[i].velocidade = ((velocidade * 100.0).round() / 100.0).clamp(VEL_MIN, VEL_MAX);
    }

    /// Cria um ponto e devolve o índice; perto demais de um vizinho,
    /// devolve o vizinho.
    pub fn criar(curva: &mut Curva, tempo: f64, velocidade: f64) -> usize {
        if let Some(i) = curva
            .pontos
            .iter()
            .position(|p| (p.tempo - tempo).abs() < VAO)
        {
            return i;
        }
        let i = curva.pontos.partition_point(|p| p.tempo < tempo);
        curva.pontos.insert(i, PontoCurva { tempo, velocidade });
        Self::mover(curva, i, tempo, velocidade);
        i
    }

    /// Desenha e trata o gráfico. Devolve para onde a prévia deve ir,
    /// quando a pessoa mexe na agulha ou no corte.
    pub fn desenhar(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        curva: &mut Curva,
        corte: &mut (f64, f64),
        cena: &Cena,
    ) -> Option<f64> {
        let vista = self.vista.unwrap_or((0.0, cena.duracao));
        let mut m = Mapa::novo(r, cena.duracao, vista);
        let corpo = ui.interact(m.fundo, ui.id().with("curva"), Sense::click_and_drag());
        let topo = ui.interact(
            Rect::from_min_max(m.tira.min, m.regua.max).expand2(vec2(12.0, 0.0)),
            ui.id().with("tira"),
            Sense::click_and_drag(),
        );
        self.zoom(ui, &corpo, &topo, &mut m);
        let buscar = self.interagir(ui, &corpo, &topo, &m, curva, corte, cena.tempo);
        self.pintar(ui, r, &m, curva, *corte, cena, &corpo);
        self.balao(ui, &m, curva);
        if self.vista.is_some() {
            let b = caixa(m.fundo.right() - 86.0, m.fundo.bottom() - 36.0, 80.0, 30.0);
            if botao(ui, "ver-tudo", b, "", "Ver tudo", Tipo::Normal, true)
                .on_hover_text("Volta a mostrar o vídeo inteiro")
                .clicked()
            {
                self.vista = None;
            }
        }
        buscar
    }

    /// Roda do mouse amplia no cursor; roda horizontal ou Shift desliza.
    fn zoom(&mut self, ui: &Ui, corpo: &Response, topo: &Response, m: &mut Mapa) {
        let Some(pos) = corpo.hover_pos().or(topo.hover_pos()) else {
            return;
        };
        let (roda, pinca) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
        let (a, b) = m.vista;
        let largura = b - a;
        let fator = (roda.y as f64 * -0.004).exp() / pinca as f64;
        let desliza = -roda.x as f64 / m.area.width() as f64 * largura;
        if (fator - 1.0).abs() < 1e-6 && desliza.abs() < 1e-9 {
            return;
        }
        let nova = (largura * fator).clamp((m.duracao / 200.0).max(0.4), m.duracao);
        let ancora = m.tempo(pos.x);
        let x = (ancora - a) / largura;
        let inicio = (ancora - nova * x + desliza).clamp(0.0, m.duracao - nova);
        m.vista = (inicio, inicio + nova);
        self.vista = (nova < m.duracao * 0.999).then_some(m.vista);
    }

    #[allow(clippy::too_many_arguments)]
    fn interagir(
        &mut self,
        ui: &Ui,
        corpo: &Response,
        topo: &Response,
        m: &Mapa,
        curva: &mut Curva,
        corte: &mut (f64, f64),
        agulha: f64,
    ) -> Option<f64> {
        let (pos, apertou, segurando, solto, meio) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.modifiers.shift,
                i.pointer.button_down(PointerButton::Middle),
            )
        });
        let buscar = pos.and_then(|pos| {
            // Toque rápido aperta e solta no mesmo quadro: conta igual.
            let em = |r: &Response| apertou && (r.is_pointer_button_down_on() || r.clicked());
            self.gesto(
                corpo,
                m,
                curva,
                corte,
                agulha,
                pos,
                (em(corpo), em(topo)),
                solto,
                meio,
            )
        });
        // O arrasto acaba quando o botão sobe, e só por isso: sair da
        // janela com o botão apertado não larga o ponto. O quadro em que
        // ele sobe ainda vale, com a última posição.
        if !segurando && !meio {
            self.arrasto = None;
        }
        buscar
    }

    #[allow(clippy::too_many_arguments)]
    fn gesto(
        &mut self,
        corpo: &Response,
        m: &Mapa,
        curva: &mut Curva,
        corte: &mut (f64, f64),
        agulha: f64,
        pos: Pos2,
        (no_corpo, no_topo): (bool, bool),
        solto: bool,
        meio: bool,
    ) -> Option<f64> {
        if no_corpo {
            let (i, novo) = match self.ponto_em(m, curva, pos) {
                Some(i) => (i, false),
                None => {
                    let (t, v) = self.lugar_do_novo(m, curva, pos);
                    (Self::criar(curva, t, v), true)
                }
            };
            self.selecionado = Some(i);
            self.criado = novo.then(Instant::now);
            self.arrasto = Some(Arrasto::Ponto(m.pos(&curva.pontos[i]) - pos));
        }
        if no_topo {
            let (xi, xf) = (m.x(corte.0), m.x(corte.1));
            // O punho fica do lado de fora do trecho.
            let (di, df) = (pos.x - (xi - 6.0), pos.x - (xf + 6.0));
            let na_tira = m.tira.expand(4.0).y_range().contains(pos.y);
            self.arrasto = Some(if na_tira && di.abs() < 12.0 && di.abs() <= df.abs() {
                Arrasto::Inicio(xi - pos.x)
            } else if na_tira && df.abs() < 12.0 {
                Arrasto::Fim(xf - pos.x)
            } else {
                Arrasto::Agulha
            });
        }
        if meio && self.arrasto.is_none() && corpo.contains_pointer() {
            self.arrasto = Some(Arrasto::Mover(pos.x, m.vista.0));
        }
        if corpo.secondary_clicked() || corpo.double_clicked() {
            let recente = self
                .criado
                .is_some_and(|c| c.elapsed().as_millis() < 700 && corpo.double_clicked());
            if let Some(i) = self.ponto_em(m, curva, pos).filter(|_| !recente) {
                self.selecionado = Some(i);
                self.arrasto = None;
                self.apagar(curva);
            }
        }
        match self.arrasto? {
            Arrasto::Ponto(desvio) => {
                let i = self.selecionado?;
                let alvo = pos + desvio;
                // Parado em cima do ponto não muda nada: selecionar não é
                // editar.
                if (alvo - m.pos(curva.pontos.get(i)?)).length() < 0.5 {
                    return None;
                }
                let (mut t, mut v) = (m.tempo(alvo.x), m.velocidade(alvo.y));
                if !solto {
                    if let Some((linha, _)) = VELOCIDADES
                        .iter()
                        .find(|(linha, _)| (m.y(*linha) - alvo.y).abs() < IMA)
                    {
                        v = *linha;
                    }
                    if let Some(ima) = [agulha, corte.0, corte.1]
                        .into_iter()
                        .find(|t| (m.x(*t) - alvo.x).abs() < IMA)
                    {
                        t = ima;
                    }
                }
                Self::mover(curva, i, t, v);
                None
            }
            Arrasto::Inicio(desvio) => {
                corte.0 = m.tempo(pos.x + desvio).min(corte.1 - 0.1).max(0.0);
                Some(corte.0)
            }
            Arrasto::Fim(desvio) => {
                corte.1 = m.tempo(pos.x + desvio).max(corte.0 + 0.1).min(m.duracao);
                Some(corte.1)
            }
            Arrasto::Agulha => Some(m.tempo(pos.x)),
            Arrasto::Mover(x, inicio) => {
                let largura = m.vista.1 - m.vista.0;
                let andou = (pos.x - x) as f64 / m.area.width() as f64 * largura;
                let novo = (inicio - andou).clamp(0.0, m.duracao - largura);
                self.vista = self.vista.map(|_| (novo, novo + largura));
                None
            }
        }
    }

    /// Ponto mais perto do cursor, dentro do alvo de toque.
    fn ponto_em(&self, m: &Mapa, curva: &Curva, pos: Pos2) -> Option<usize> {
        curva
            .pontos
            .iter()
            .enumerate()
            .map(|(i, p)| (i, m.pos(p)))
            .filter(|(_, p)| m.visivel(p.x))
            .map(|(i, p)| (i, p.distance(pos)))
            .filter(|(_, d)| *d <= RAIO_TOQUE)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Onde nasce um ponto clicado em `pos`: em cima da linha quando o
    /// clique é perto dela, senão exatamente no cursor.
    fn lugar_do_novo(&self, m: &Mapa, curva: &Curva, pos: Pos2) -> (f64, f64) {
        let t = m.tempo(pos.x);
        let na_linha = curva.velocidade_em(t);
        if (m.y(na_linha) - pos.y).abs() <= PERTO_DA_LINHA {
            (t, na_linha)
        } else {
            (t, m.velocidade(pos.y))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pintar(
        &mut self,
        ui: &Ui,
        r: Rect,
        m: &Mapa,
        curva: &Curva,
        corte: (f64, f64),
        cena: &Cena,
        corpo: &Response,
    ) {
        let p = ui.painter().with_clip_rect(r);
        p.rect_filled(r, 14, cor(0x0B0E16));
        borda(&p, r, 14, BORDA);
        self.pintar_tira(&p, m, corte, cena);
        pintar_regua(&p, m);
        let dentro = ui.painter().with_clip_rect(m.fundo);
        dentro.rect_filled(m.fundo, 8, cor(0x111522));

        // Som ao fundo, discreto: ajuda a pôr o ponto na batida.
        let base = m.fundo.bottom();
        let largura = m.area.width();
        if !cena.onda.is_empty() {
            let n = cena.onda.len();
            for i in 0..(largura / 3.0) as usize {
                let x = m.area.left() + i as f32 * 3.0;
                let k = (m.tempo(x) / cena.duracao * n as f64) as usize;
                let h = cena.onda[k.min(n - 1)] * m.fundo.height() * 0.34;
                dentro.rect_filled(caixa(x, base - h, 2.0, h), 0, cor(0x232C42));
            }
        }
        let passo = passo_da_regua(m);
        for i in (m.vista.0 / passo).ceil() as i64..=(m.vista.1 / passo).floor() as i64 {
            let x = m.x(i as f64 * passo);
            linha(
                &dentro,
                pos2(x, m.fundo.top()),
                pos2(x, m.fundo.bottom()),
                cor(0x191F30),
                1.0,
            );
        }
        for (v, rotulo) in VELOCIDADES {
            let y = m.y(v);
            let normal = v == 1.0;
            if normal {
                let mut x = m.fundo.left();
                while x < m.fundo.right() {
                    linha(&dentro, pos2(x, y), pos2(x + 6.0, y), cor(0x5A6788), 1.4);
                    x += 11.0;
                }
            } else {
                linha(
                    &dentro,
                    pos2(m.fundo.left(), y),
                    pos2(m.fundo.right(), y),
                    cor(0x20283B),
                    1.0,
                );
            }
            p.text(
                pos2(m.fundo.left() - 7.0, y),
                Align2::RIGHT_CENTER,
                rotulo,
                if normal { forte(12.0) } else { fonte(12.0) },
                if normal { TEXTO } else { APOIO },
            );
        }

        let mut linha_curva = Vec::new();
        let morfo = self.morfo.as_ref().and_then(|(velha, desde)| {
            let x = desde.elapsed().as_secs_f32() / MORFO;
            (x < 1.0).then(|| (velha, 1.0 - (1.0 - x).powi(3)))
        });
        let passos = (largura / 2.0).ceil() as usize;
        for i in 0..=passos {
            let x = m.area.left() + largura * i as f32 / passos as f32;
            let t = m.tempo(x);
            let mut y = m.y(curva.velocidade_em(t));
            if let Some((velha, k)) = &morfo {
                y = lerp(m.y(velha.velocidade_em(t))..=y, *k);
            }
            linha_curva.push(pos2(x, y));
        }
        if morfo.is_some() {
            ui.ctx().request_repaint();
        } else {
            self.morfo = None;
        }
        // Luz entre a curva e a velocidade normal: some no 1x e cresce
        // com a distância, para cima menta e para baixo lilás.
        let meio = m.y(1.0);
        let mut luz = Mesh::default();
        for pos in &linha_curva {
            let a = (m.area.bottom() - pos.y) / m.area.height();
            let forca = ((a - 0.5).abs() * 2.0).sqrt() * 0.42;
            luz.colored_vertex(*pos, cor_da_altura(a).gamma_multiply(forca));
            luz.colored_vertex(pos2(pos.x, meio), cor_da_altura(a).gamma_multiply(0.02));
        }
        for i in 0..linha_curva.len().saturating_sub(1) as u32 {
            luz.add_triangle(i * 2, i * 2 + 1, i * 2 + 2);
            luz.add_triangle(i * 2 + 1, i * 2 + 2, i * 2 + 3);
        }
        dentro.add(Shape::mesh(luz));
        let (topo, fim) = (m.area.top(), m.area.bottom());
        for (largura, alfa) in [(11.0, 0.10), (6.0, 0.20), (3.0, 1.0)] {
            dentro.add(Shape::line(
                linha_curva.clone(),
                traco(largura, alfa, topo, fim),
            ));
        }
        // Fora do corte: escurecido, porque não vai para o arquivo.
        let sombra = Color32::from_black_alpha(150);
        for (a, b) in [
            (m.fundo.left(), m.x(corte.0)),
            (m.x(corte.1), m.fundo.right()),
        ] {
            let faixa = Rect::from_x_y_ranges(a..=b, m.fundo.y_range());
            if b > a && (corte.0 > 0.0 || corte.1 < m.duracao) {
                dentro.rect_filled(faixa, 0, sombra);
            }
        }

        if curva.pontos.len() == 2 && curva.neutra() && self.selecionado.is_none() {
            // Entre as linhas de 2x e 4x, para nenhuma riscar o texto.
            let y = (m.y(2.0) + m.y(4.0)) / 2.0;
            dentro.text(
                pos2(m.fundo.center().x, y),
                Align2::CENTER_CENTER,
                "Clique para criar um ponto e arraste: para cima acelera, para baixo freia.",
                fonte(14.0),
                APOIO,
            );
        }
        let p = ui.painter().with_clip_rect(r);
        self.pintar_agulha(&p, m, curva, cena.tempo);
        self.pintar_pontos(ui, &p, m, curva, corpo);
        if let Some((a, b)) = self.vista {
            // Posição da ampliação dentro do vídeo inteiro.
            let y = r.bottom() - 5.0;
            let x = |t: f64| m.area.left() + largura * (t / m.duracao) as f32;
            p.rect_filled(caixa(m.area.left(), y, largura, 3.0), 1, cor(0x20283B));
            p.rect_filled(caixa(x(a), y, x(b) - x(a), 3.0), 1, cor(0x5A6788));
        }
    }

    fn pintar_tira(&self, p: &Painter, m: &Mapa, corte: (f64, f64), cena: &Cena) {
        let dentro = p.with_clip_rect(m.tira);
        p.rect_filled(m.tira, 5, cor(0x1A2132));
        if let Some((_, primeira)) = cena.tira.first() {
            let tam = primeira.size_vec2();
            let largura = (m.tira.height() * tam.x / tam.y).max(12.0);
            let mut x = m.tira.left();
            while x < m.tira.right() {
                let t = m.tempo(x + largura / 2.0);
                let perto = cena
                    .tira
                    .iter()
                    .min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs()));
                if let Some((_, textura)) = perto {
                    dentro.image(
                        textura.id(),
                        caixa(x, m.tira.top(), largura, m.tira.height()),
                        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                        Color32::from_gray(200),
                    );
                }
                x += largura;
            }
        }
        let (a, b) = (m.x(corte.0), m.x(corte.1));
        for (de, ate) in [(m.tira.left(), a), (b, m.tira.right())] {
            if ate > de {
                let faixa = Rect::from_x_y_ranges(de..=ate, m.tira.y_range());
                dentro.rect_filled(faixa, 0, Color32::from_black_alpha(175));
            }
        }
        let trecho = Rect::from_x_y_ranges(a..=b, m.tira.y_range());
        let moldura = p.with_clip_rect(m.tira.expand2(vec2(14.0, 3.0)));
        moldura.rect_stroke(
            trecho.expand(1.0),
            2,
            Stroke::new(2.0_f32, MENTA),
            StrokeKind::Outside,
        );
        for (x, lado) in [(a, -1.0), (b, 1.0)] {
            if m.visivel(x) {
                let punho = Rect::from_center_size(
                    pos2(x + 6.0 * lado, m.tira.center().y),
                    vec2(12.0, m.tira.height() + 6.0),
                );
                moldura.rect_filled(punho, 4, MENTA);
                let c = punho.center();
                linha(&moldura, c - vec2(0.0, 6.0), c + vec2(0.0, 6.0), TINTA, 2.0);
            }
        }
    }

    fn pintar_agulha(&self, p: &Painter, m: &Mapa, curva: &Curva, tempo: f64) {
        let x = m.x(tempo);
        if !m.visivel(x) {
            return;
        }
        let topo = m.tira.top() - 4.0;
        linha(
            p,
            pos2(x, topo),
            pos2(x, m.fundo.bottom()),
            Color32::from_black_alpha(120),
            4.0,
        );
        linha(p, pos2(x, topo), pos2(x, m.fundo.bottom()), TEXTO, 2.0);
        p.add(Shape::convex_polygon(
            vec![
                pos2(x - 6.0, topo - 3.0),
                pos2(x + 6.0, topo - 3.0),
                pos2(x + 6.0, topo + 3.0),
                pos2(x, topo + 9.0),
                pos2(x - 6.0, topo + 3.0),
            ],
            TEXTO,
            Stroke::NONE,
        ));
        let v = curva.velocidade_em(tempo);
        let pos = pos2(x, m.y(v));
        let c = cor_da_velocidade(v);
        p.circle_filled(pos, 9.0, c.gamma_multiply(0.25));
        p.circle_filled(pos, 4.5, TEXTO);
    }

    fn pintar_pontos(&self, ui: &Ui, p: &Painter, m: &Mapa, curva: &Curva, corpo: &Response) {
        let cursor = corpo.hover_pos();
        let pairando = cursor.and_then(|pos| self.ponto_em(m, curva, pos));
        let pegando = matches!(self.arrasto, Some(Arrasto::Ponto(_)));
        if let (Some(pos), None, false) = (cursor, pairando, self.arrastando()) {
            // Prévia de onde o ponto vai nascer.
            let (t, v) = self.lugar_do_novo(m, curva, pos);
            let c = pos2(m.x(t), m.y(v));
            p.circle_filled(c, RAIO, cor(0x111522));
            p.circle_stroke(c, RAIO, Stroke::new(1.8_f32, cor_da_velocidade(v)));
            icone(p, "mais", c, 10.0, TEXTO);
            let rotulo = format!("{}x", numero(v));
            let g = p.layout_no_wrap(rotulo, forte(12.0), TEXTO);
            let lado = if c.x + 70.0 > m.area.right() {
                -16.0 - g.size().x
            } else {
                16.0
            };
            p.galley(pos2(c.x + lado, c.y - 22.0), g, TEXTO);
        }
        if let Some(sel) = self.selecionado.and_then(|i| curva.pontos.get(i)) {
            let c = m.pos(sel);
            if m.visivel(c.x) {
                let guia = cor_da_velocidade(sel.velocidade).gamma_multiply(0.35);
                linha(
                    p,
                    pos2(c.x, m.area.top()),
                    pos2(c.x, m.fundo.bottom()),
                    guia,
                    1.0,
                );
                linha(p, pos2(m.fundo.left(), c.y), c, guia, 1.0);
            }
        }
        for (i, ponto) in curva.pontos.iter().enumerate() {
            let c = m.pos(ponto);
            if !m.visivel(c.x) {
                continue;
            }
            let selecionado = self.selecionado == Some(i);
            let alvo = selecionado || pairando == Some(i);
            let k = ui
                .ctx()
                .animate_bool_with_time(ui.id().with(("ponto", i)), alvo, 0.1);
            let tinta = cor_da_velocidade(ponto.velocidade);
            p.circle_filled(c, RAIO + 9.0 * k, tinta.gamma_multiply(0.22 * k));
            p.circle_filled(c, RAIO + 1.5 * k + 1.5, cor(0x0B0E16));
            p.circle_filled(c, RAIO + 1.5 * k, if selecionado { TEXTO } else { tinta });
            let miolo = if selecionado { tinta } else { cor(0x111522) };
            p.circle_filled(c, 4.0 + 1.5 * k, miolo);
        }
        if cursor.is_some() || pegando {
            ui.ctx().set_cursor_icon(if pegando {
                CursorIcon::Grabbing
            } else if pairando.is_some() {
                CursorIcon::Grab
            } else {
                CursorIcon::Crosshair
            });
        }
    }

    /// Valor do ponto selecionado e o botão de apagar, ao lado dele.
    fn balao(&mut self, ui: &mut Ui, m: &Mapa, curva: &mut Curva) {
        let Some((i, ponto)) = self
            .selecionado
            .and_then(|i| curva.pontos.get(i).map(|p| (i, *p)))
        else {
            return;
        };
        let c = m.pos(&ponto);
        if !m.visivel(c.x) {
            return;
        }
        let ponta = i == 0 || i + 1 == curva.pontos.len();
        let tinta = cor_da_velocidade(ponto.velocidade);
        let tam = vec2(if ponta { 142.0 } else { 174.0 }, 34.0);
        let mut min = pos2(c.x - tam.x / 2.0, c.y - tam.y - 20.0);
        if min.y < m.fundo.top() + 2.0 {
            // Sem espaço em cima: vai para o lado, sem cobrir o ponto.
            let direita = c.x + 24.0 + tam.x < m.fundo.right();
            min.x = if direita {
                c.x + 24.0
            } else {
                c.x - 24.0 - tam.x
            };
            min.y = m.fundo.top() + 2.0;
        }
        let teto = (m.fundo.right() - tam.x - 2.0).max(m.fundo.left());
        min.x = min.x.clamp(m.fundo.left() + 2.0, teto);
        if let Some((_, fixo)) = self.balao_fixo.filter(|(k, _)| *k == i) {
            min = fixo;
        }
        let r = Rect::from_min_size(min, tam);
        // Nada atravessa o balão: clicar nele não cria ponto atrás.
        ui.interact(r, ui.id().with("balao"), Sense::click_and_drag());
        let p = ui.painter().clone();
        p.rect_filled(r, 9, cor(0x262E43));
        borda(&p, r, 9, cor(0x3D4864));
        let campos = caixa(r.left() + 5.0, r.top() + 3.0, 134.0, 28.0);
        let mut filho = ui.new_child(
            UiBuilder::new()
                .id_salt("campos-do-ponto")
                .max_rect(campos)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let estilo = filho.style_mut();
        estilo.spacing.interact_size = vec2(64.0, 28.0);
        estilo.spacing.item_spacing.x = 4.0;
        estilo.spacing.button_padding = vec2(4.0, 3.0);
        estilo.visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        estilo.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        let (mut t, mut v) = (ponto.tempo, ponto.velocidade);
        filho.visuals_mut().override_text_color = Some(tinta);
        let rv = filho
            .add(campo_numero(&mut v, 0.01, "x"))
            .on_hover_text("Velocidade. Arraste ou clique para digitar.");
        filho.visuals_mut().override_text_color = Some(TEXTO);
        let rt = filho
            .add_enabled(!ponta, campo_numero(&mut t, 0.02, " s"))
            .on_hover_text("Instante no vídeo original. Arraste ou clique para digitar.")
            .on_disabled_hover_text("As pontas do vídeo só mudam de velocidade.");
        let editando = [&rv, &rt].iter().any(|r| r.dragged() || r.has_focus());
        self.balao_fixo = editando.then_some((i, min));
        if (t, v) != (ponto.tempo, ponto.velocidade) {
            Self::mover(curva, i, t, v);
        }
        if !ponta {
            let b = caixa(r.right() - 33.0, r.top() + 2.0, 30.0, 30.0);
            if botao(ui, "apagar-ponto", b, "limpar", "", Tipo::Leve, true)
                .on_hover_text("Apagar este ponto (Delete ou botão direito)")
                .clicked()
            {
                self.apagar(curva);
            }
        }
    }
}

/// Intervalo entre os números da régua, em segundos.
fn passo_da_regua(m: &Mapa) -> f64 {
    let visivel = m.vista.1 - m.vista.0;
    let ideal = visivel / (m.area.width() as f64 / 84.0);
    [
        0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
    ]
    .into_iter()
    .find(|s| *s >= ideal)
    .unwrap_or(7200.0)
}

fn pintar_regua(p: &Painter, m: &Mapa) {
    let passo = passo_da_regua(m);
    let menor = passo / 5.0;
    let primeiro = (m.vista.0 / menor).ceil() as i64;
    let ultimo = (m.vista.1 / menor + 1e-6).floor() as i64;
    for i in primeiro..=ultimo {
        let t = i as f64 * menor;
        let x = m.x(t);
        let cheio = i % 5 == 0;
        let h = if cheio { 6.0 } else { 3.0 };
        linha(
            p,
            pos2(x, m.regua.bottom() - h),
            pos2(x, m.regua.bottom()),
            cor(0x46516E),
            1.0,
        );
        if cheio && x < m.area.right() - 12.0 {
            let rotulo = if passo < 1.0 {
                relogio_fino(t)
            } else {
                crate::previa::relogio(t + 0.001)
            };
            p.text(
                pos2(x + 4.0, m.regua.center().y),
                Align2::LEFT_CENTER,
                rotulo,
                fonte(11.0),
                APOIO,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        min: pos2(10.0, 10.0),
        max: pos2(810.0, 310.0),
    };

    struct Mesa {
        ctx: Context,
        grafico: Grafico,
        curva: Curva,
        corte: (f64, f64),
        buscas: Vec<f64>,
        relogio: f64,
    }

    impl Mesa {
        fn nova() -> Self {
            let ctx = Context::default();
            aplicar(&ctx);
            let mut mesa = Self {
                ctx,
                grafico: Grafico::default(),
                curva: Curva::reta(10.0),
                corte: (0.0, 10.0),
                buscas: Vec::new(),
                relogio: 0.0,
            };
            mesa.quadro(vec![]);
            mesa
        }

        fn quadro(&mut self, events: Vec<Event>) {
            self.relogio += 0.02;
            let entrada = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(820.0, 320.0))),
                time: Some(self.relogio),
                events,
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            let _ = ctx.run(entrada, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let cena = Cena {
                        duracao: 10.0,
                        tempo: 9.0,
                        onda: &[],
                        tira: &[],
                    };
                    let (curva, corte) = (&mut self.curva, &mut self.corte);
                    self.buscas
                        .extend(self.grafico.desenhar(ui, AREA, curva, corte, &cena));
                });
            });
        }

        fn mapa(&self) -> Mapa {
            Mapa::novo(AREA, 10.0, self.grafico.vista.unwrap_or((0.0, 10.0)))
        }

        fn em(&self, t: f64, v: f64) -> Pos2 {
            let m = self.mapa();
            pos2(m.x(t), m.y(v))
        }

        fn botao(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
            self.quadro(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }

        fn arrastar(&mut self, caminho: &[Pos2]) {
            // Um quadro com o cursor em cima, como acontece de verdade.
            self.quadro(vec![Event::PointerMoved(caminho[0])]);
            self.botao(caminho[0], PointerButton::Primary, true);
            for pos in &caminho[1..] {
                self.quadro(vec![Event::PointerMoved(*pos)]);
            }
            let fim = caminho[caminho.len() - 1];
            self.botao(fim, PointerButton::Primary, false);
            self.relogio += 1.0;
        }
    }

    #[test]
    fn clicar_cria_o_ponto_no_lugar_e_seleciona() {
        let mut mesa = Mesa::nova();
        // Longe da linha: exatamente onde clicou.
        mesa.arrastar(&[mesa.em(4.0, 3.0)]);
        assert_eq!(mesa.curva.pontos.len(), 3);
        let p = mesa.curva.pontos[1];
        assert!(
            (p.tempo - 4.0).abs() < 0.02 && (p.velocidade - 3.0).abs() < 0.05,
            "{p:?}"
        );
        assert_eq!(mesa.grafico.selecionado, Some(1));
        // Perto da linha: em cima dela, sem mudar a curva.
        let mut mesa = Mesa::nova();
        let perto = mesa.em(6.0, 1.0) + vec2(0.0, 11.0);
        mesa.arrastar(&[perto]);
        assert_eq!(mesa.curva.pontos.len(), 3);
        assert!(mesa.curva.neutra());
    }

    #[test]
    fn criar_e_arrastar_no_mesmo_gesto_sem_pular() {
        let mut mesa = Mesa::nova();
        let (a, b) = (mesa.em(3.0, 1.0), mesa.em(5.0, 2.6));
        mesa.arrastar(&[a, a + (b - a) * 0.5, b]);
        let p = mesa.curva.pontos[1];
        assert!(
            (p.tempo - 5.0).abs() < 0.03 && (p.velocidade - 2.6).abs() < 0.05,
            "{p:?}"
        );
        // Pegar fora do centro mantém a distância: nada pula.
        let fora = b + vec2(9.0, 6.0);
        mesa.arrastar(&[fora]);
        assert_eq!(mesa.curva.pontos[1], p);
        assert_eq!(mesa.curva.pontos.len(), 3);
    }

    #[test]
    fn sair_da_janela_nao_larga_o_ponto() {
        let mut mesa = Mesa::nova();
        let a = mesa.em(5.0, 1.0);
        mesa.quadro(vec![Event::PointerMoved(a)]);
        mesa.botao(a, PointerButton::Primary, true);
        mesa.quadro(vec![Event::PointerMoved(mesa.em(5.0, 2.5))]);
        mesa.quadro(vec![Event::PointerGone]);
        mesa.quadro(vec![]);
        let volta = mesa.em(6.0, 3.0);
        mesa.quadro(vec![Event::PointerMoved(volta)]);
        let p = mesa.curva.pontos[1];
        assert!(
            (p.tempo - 6.0).abs() < 0.03 && (p.velocidade - 3.0).abs() < 0.05,
            "{p:?}"
        );
        // Acima do topo, a velocidade para no máximo.
        mesa.quadro(vec![Event::PointerMoved(pos2(volta.x, -400.0))]);
        assert_eq!(mesa.curva.pontos[1].velocidade, VEL_MAX);
        mesa.botao(volta, PointerButton::Primary, false);
        assert!(!mesa.grafico.arrastando());
    }

    #[test]
    fn ponto_nao_passa_do_vizinho_e_ponta_nao_anda_no_tempo() {
        let mut mesa = Mesa::nova();
        mesa.arrastar(&[mesa.em(3.0, 2.0)]);
        mesa.arrastar(&[mesa.em(6.0, 0.5)]);
        mesa.arrastar(&[mesa.em(3.0, 2.0), mesa.em(9.0, 2.0)]);
        let t: Vec<f64> = mesa.curva.pontos.iter().map(|p| p.tempo).collect();
        assert!(t.windows(2).all(|p| p[1] - p[0] >= VAO - 1e-9), "{t:?}");
        assert_eq!(mesa.curva.pontos.len(), 4);
        mesa.arrastar(&[mesa.em(0.0, 1.0), mesa.em(2.0, 3.0)]);
        assert_eq!(mesa.curva.pontos[0].tempo, 0.0);
        assert!((mesa.curva.pontos[0].velocidade - 3.0).abs() < 0.05);
    }

    #[test]
    fn apagar_por_botao_direito_e_clique_duplo() {
        let mut mesa = Mesa::nova();
        let alvo = mesa.em(4.0, 3.0);
        mesa.arrastar(&[alvo]);
        mesa.botao(alvo, PointerButton::Secondary, true);
        mesa.botao(alvo, PointerButton::Secondary, false);
        assert_eq!(mesa.curva.pontos.len(), 2);
        assert_eq!(mesa.grafico.selecionado, None);
        // Clique duplo no vazio cria um ponto só, e ele fica.
        for _ in 0..2 {
            mesa.botao(alvo, PointerButton::Primary, true);
            mesa.botao(alvo, PointerButton::Primary, false);
        }
        assert_eq!(mesa.curva.pontos.len(), 3);
        // As pontas não somem: voltam para 1x.
        mesa.curva.pontos[0].velocidade = 2.0;
        let ponta = mesa.em(0.0, 2.0);
        mesa.botao(ponta, PointerButton::Secondary, true);
        mesa.botao(ponta, PointerButton::Secondary, false);
        assert_eq!(mesa.curva.pontos[0].velocidade, 1.0);
    }

    #[test]
    fn gruda_na_grade_e_shift_solta() {
        let mut mesa = Mesa::nova();
        let quase = mesa.em(4.0, 2.0) + vec2(0.0, 5.0);
        mesa.arrastar(&[mesa.em(4.0, 1.0), quase]);
        assert_eq!(mesa.curva.pontos[1].velocidade, 2.0);
    }

    #[test]
    fn corte_e_agulha_na_tira() {
        let mut mesa = Mesa::nova();
        let m = mesa.mapa();
        let y = m.tira.center().y;
        mesa.arrastar(&[pos2(m.x(0.0) - 6.0, y), pos2(m.x(2.0) - 6.0, y)]);
        assert!((mesa.corte.0 - 2.0).abs() < 0.03, "{:?}", mesa.corte);
        mesa.arrastar(&[pos2(m.x(10.0) + 6.0, y), pos2(m.x(1.0), y)]);
        assert!((mesa.corte.1 - 2.1).abs() < 0.03, "{:?}", mesa.corte);
        mesa.buscas.clear();
        mesa.arrastar(&[pos2(m.x(6.0), m.regua.center().y), pos2(m.x(7.0), y)]);
        assert!((mesa.buscas.last().unwrap() - 7.0).abs() < 0.02);
        assert!(mesa.curva.neutra(), "mexer na tira não edita a curva");
    }

    #[test]
    fn roda_amplia_no_cursor_e_volta_a_ver_tudo() {
        let mut mesa = Mesa::nova();
        let alvo = mesa.em(8.0, 1.0);
        let roda = |y: f32| Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, y),
            modifiers: Modifiers::NONE,
        };
        mesa.quadro(vec![Event::PointerMoved(alvo)]);
        mesa.quadro(vec![roda(300.0)]);
        for _ in 0..30 {
            mesa.quadro(vec![]);
        }
        assert!(mesa.grafico.vista.is_some());
        assert!((mesa.mapa().tempo(alvo.x) - 8.0).abs() < 0.05);
        mesa.quadro(vec![roda(-900.0)]);
        for _ in 0..30 {
            mesa.quadro(vec![]);
        }
        assert!(!mesa.grafico.vista.is_some());
    }

    #[test]
    fn clicar_no_balao_nao_cria_ponto_e_a_lixeira_apaga() {
        let mut mesa = Mesa::nova();
        let ponto = mesa.em(5.0, 0.5);
        mesa.arrastar(&[ponto]);
        mesa.quadro(vec![]);
        // Na borda de baixo do balão, fora dos números.
        let balao = ponto - vec2(0.0, 37.0);
        mesa.arrastar(&[balao + vec2(0.0, 15.5)]);
        assert_eq!(mesa.curva.pontos.len(), 3);
        mesa.arrastar(&[balao + vec2(70.0, 0.0)]);
        assert_eq!(mesa.curva.pontos.len(), 2);
    }

    #[test]
    fn toque_no_mesmo_quadro_cria_ponto_e_soltar_usa_a_ultima_posicao() {
        let mut mesa = Mesa::nova();
        let evento = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let a = mesa.em(4.0, 3.0);
        mesa.quadro(vec![Event::PointerMoved(a)]);
        mesa.quadro(vec![evento(a, true), evento(a, false)]);
        assert_eq!(mesa.curva.pontos.len(), 3);
        assert!(!mesa.grafico.arrastando());
        mesa.relogio += 1.0;
        let b = mesa.em(6.0, 0.4);
        mesa.quadro(vec![Event::PointerMoved(a), evento(a, true)]);
        mesa.quadro(vec![Event::PointerMoved(b), evento(b, false)]);
        let p = mesa.curva.pontos[1];
        assert!(
            (p.tempo - 6.0).abs() < 0.03 && (p.velocidade - 0.4).abs() < 0.03,
            "{p:?}"
        );
    }
}
