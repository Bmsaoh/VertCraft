//! Editor rápido: um vídeo, a curva de velocidade e o corte, com a
//! prévia tocando o resultado enquanto se mexe.
//!
//! Tudo o que muda (curva, corte, tom) entra na prévia na hora e num
//! único passo de desfazer por gesto. Fechar guarda a edição no vídeo.

use crate::grafico::{cor_da_velocidade, miniatura, numero, Cena, Grafico};
use crate::previa::{relogio_fino, Previa};
use crate::resumo::Resumo;
use crate::tema::*;
use crate::widgets::*;
use eframe::egui::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vertcraft::preview::{forma_de_onda, miniaturas, Quadro};
use vertcraft::{Curva, EditOptions, PontoCurva};

/// Quadros na tira do gráfico.
const QUADROS_TIRA: usize = 16;
/// Teclas repetidas dentro deste tempo viram um passo só no desfazer.
const PAUSA_DESFAZER: Duration = Duration::from_millis(350);

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Acao {
    Nada,
    Exportar,
    Fechar,
}

#[derive(Clone, PartialEq, Debug)]
struct Edicao {
    curva: Curva,
    corte: (f64, f64),
}

enum Chegada {
    Onda(Vec<f32>),
    Quadro(Quadro),
}

pub struct Editor {
    pub item_id: u64,
    nome: String,
    /// 0 até a prévia abrir e informar a duração.
    duracao: f64,
    atual: Edicao,
    /// Como a edição estava ao abrir.
    inicial: Edicao,
    /// Último estado registrado no desfazer.
    registrada: Edicao,
    mudou_em: Option<Instant>,
    desfazer: Vec<Edicao>,
    refazer: Vec<Edicao>,
    aplicada: Option<Edicao>,
    /// Ajustes da Edição rápida (mudo, trilha) que o editor preserva.
    base: EditOptions,
    grafico: Grafico,
    pub previa: Previa,
    repetir: bool,
    chegadas: Receiver<Chegada>,
    onda: Vec<f32>,
    tira: Vec<(f64, TextureHandle)>,
    fechado: Arc<AtomicBool>,
}

impl Editor {
    pub fn abrir(
        ctx: &Context,
        item_id: u64,
        caminho: PathBuf,
        leve: bool,
        edicao: Option<&EditOptions>,
    ) -> Self {
        let nome = caminho
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (tx, chegadas) = channel();
        let fechado = Arc::new(AtomicBool::new(false));
        let (parar, repintar) = (Arc::clone(&fechado), ctx.clone());
        let arquivo = caminho.clone();
        std::thread::spawn(move || {
            miniaturas(&arquivo, QUADROS_TIRA, 128, |q| {
                let _ = tx.send(Chegada::Quadro(q));
                repintar.request_repaint();
                !parar.load(Ordering::Relaxed)
            });
            let _ = tx.send(Chegada::Onda(forma_de_onda(&arquivo, 1200)));
            repintar.request_repaint();
        });
        let base = edicao.cloned().unwrap_or_default();
        let atual = Edicao {
            curva: base.curva.clone().unwrap_or_else(|| Curva::reta(1.0)),
            corte: (
                base.trim_start.unwrap_or(0.0),
                base.trim_end.unwrap_or(f64::INFINITY),
            ),
        };
        Self {
            item_id,
            nome,
            duracao: 0.0,
            inicial: atual.clone(),
            registrada: atual.clone(),
            atual,
            mudou_em: None,
            desfazer: Vec::new(),
            refazer: Vec::new(),
            aplicada: None,
            base,
            grafico: Grafico::default(),
            previa: Previa::abrir(ctx, caminho, leve),
            repetir: true,
            chegadas,
            onda: Vec::new(),
            tira: Vec::new(),
            fechado,
        }
    }

    /// A duração chega com a prévia; aí a edição ganha seus limites.
    fn definir_duracao(&mut self, duracao: f64) {
        self.duracao = duracao;
        let nova = self.base.curva.is_none();
        let e = &mut self.atual;
        if nova {
            let pitch = e.curva.pitch_acompanha;
            e.curva = Curva::reta(duracao);
            e.curva.pitch_acompanha = pitch;
        } else {
            e.curva = e.curva.clone().normalizada(duracao);
        }
        e.corte.1 = e.corte.1.min(duracao);
        e.corte.0 = e.corte.0.clamp(0.0, (e.corte.1 - 0.1).max(0.0));
        self.registrada = self.atual.clone();
        self.inicial = self.atual.clone();
    }

    /// Edição para guardar no item; `None` quando nada mudou no vídeo.
    pub fn edicao(&self) -> Option<EditOptions> {
        if self.duracao <= 0.0 || self.atual == self.inicial {
            return self.base.is_active().then(|| self.base.clone());
        }
        let Edicao { curva, corte } = &self.atual;
        let inicio = (corte.0 > 0.01).then_some(corte.0);
        let fim = (corte.1 < self.duracao - 0.01).then_some(corte.1);
        let edicao = EditOptions {
            trim_start: inicio,
            trim_end: fim,
            // No editor o corte é o que se vê: quadro exato.
            precise: self.base.precise || inicio.is_some() || fim.is_some(),
            curva: (!curva.neutra()).then(|| curva.clone()),
            ..self.base.clone()
        };
        edicao.is_active().then_some(edicao)
    }

    fn duracao_final(&self) -> f64 {
        let (a, b) = self.atual.corte;
        self.atual.curva.duracao_saida(a, b)
    }

    fn trocar(&mut self, nova: Edicao) {
        self.grafico.animar_desde(&self.atual.curva);
        self.atual = nova;
    }

    /// Um passo de desfazer por gesto: guarda o estado anterior quando a
    /// pessoa solta o mouse, ou quando para de teclar.
    fn registrar(&mut self, ui: &Ui) {
        if self.atual == self.registrada {
            self.mudou_em = None;
            return;
        }
        if self.mudou_em.is_none() || self.aplicada.as_ref() != Some(&self.atual) {
            self.mudou_em = Some(Instant::now());
        }
        let (segurando, soltou) = ui.input(|i| (i.pointer.any_down(), i.pointer.any_released()));
        let parou = self.mudou_em.is_some_and(|m| m.elapsed() >= PAUSA_DESFAZER);
        if soltou || (!segurando && parou) {
            self.registrar_ja();
        }
    }

    fn registrar_ja(&mut self) {
        if self.atual != self.registrada {
            self.desfazer.push(self.registrada.clone());
            if self.desfazer.len() > 200 {
                self.desfazer.remove(0);
            }
            self.refazer.clear();
            self.registrada = self.atual.clone();
        }
        self.mudou_em = None;
    }

    fn voltar(&mut self) {
        self.registrar_ja();
        if let Some(antes) = self.desfazer.pop() {
            self.refazer.push(self.registrada.clone());
            self.registrada = antes.clone();
            self.trocar(antes);
        }
    }

    fn avancar(&mut self) {
        self.registrar_ja();
        if let Some(depois) = self.refazer.pop() {
            self.desfazer.push(self.registrada.clone());
            self.registrada = depois.clone();
            self.trocar(depois);
        }
    }

    /// Aplica um modelo no trecho que vai ser exportado.
    fn aplicar_modelo(&mut self, fracoes: &[(f64, f64)]) {
        self.registrar_ja();
        let nova = Edicao {
            curva: self.modelo(fracoes),
            corte: self.atual.corte,
        };
        self.trocar(nova);
        self.registrar_ja();
    }

    fn modelo(&self, fracoes: &[(f64, f64)]) -> Curva {
        let (a, b) = self.atual.corte;
        Curva {
            pontos: fracoes
                .iter()
                .map(|(f, v)| PontoCurva {
                    tempo: a + (b - a) * f,
                    velocidade: *v,
                })
                .collect(),
            pitch_acompanha: self.atual.curva.pitch_acompanha,
        }
        .normalizada(self.duracao)
    }

    fn receber(&mut self, ctx: &Context) {
        while let Ok(chegada) = self.chegadas.try_recv() {
            match chegada {
                Chegada::Onda(onda) => self.onda = onda,
                Chegada::Quadro(q) => {
                    let tam = [q.largura as usize, q.altura as usize];
                    let imagem = ColorImage::from_rgba_unmultiplied(tam, &q.rgba);
                    let nome = format!("tira-{}", self.tira.len());
                    let textura = ctx.load_texture(nome, imagem, TextureOptions::LINEAR);
                    self.tira.push((q.tempo, textura));
                }
            }
        }
        self.previa.atualizar(ctx);
        if self.duracao <= 0.0 {
            if let Some(d) = self.previa.duracao() {
                self.definir_duracao(d);
            }
        }
    }

    fn sincronizar_previa(&mut self) {
        if self.duracao > 0.0 && self.aplicada.as_ref() != Some(&self.atual) {
            let (a, b) = self.atual.corte;
            self.previa.definir_janela(a, b);
            self.previa.definir_curva(Some(self.atual.curva.clone()));
            self.aplicada = Some(self.atual.clone());
        }
        if self.repetir && self.previa.terminou() {
            self.previa.recomecar();
        }
    }

    fn atalhos(&mut self, ui: &Ui) {
        if !teclado_livre(ui) || self.duracao <= 0.0 {
            return;
        }
        let tecla = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        let refazer = tecla(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || tecla(Modifiers::COMMAND, Key::Y);
        if refazer {
            self.avancar();
        } else if tecla(Modifiers::COMMAND, Key::Z) {
            self.voltar();
        }
        if let Some(i) = self.grafico.selecionado {
            if tecla(Modifiers::NONE, Key::Delete) || tecla(Modifiers::NONE, Key::Backspace) {
                self.grafico.apagar(&mut self.atual.curva);
            }
            if tecla(Modifiers::NONE, Key::Escape) {
                self.grafico.selecionado = None;
            }
            if let Some(p) = self.atual.curva.pontos.get(i).copied() {
                let (mut t, mut v) = (p.tempo, p.velocidade);
                for (k, dt, dv) in [
                    (Key::ArrowLeft, -0.05, 0.0),
                    (Key::ArrowRight, 0.05, 0.0),
                    (Key::ArrowUp, 0.0, 0.05),
                    (Key::ArrowDown, 0.0, -0.05),
                ] {
                    // Com Shift anda dez vezes mais.
                    let grande = tecla(Modifiers::SHIFT, k);
                    if grande || tecla(Modifiers::NONE, k) {
                        let vezes = if grande { 10.0 } else { 1.0 };
                        t += dt * vezes;
                        v += dv * vezes;
                    }
                }
                if (t, v) != (p.tempo, p.velocidade) {
                    Grafico::mover(&mut self.atual.curva, i, t, v);
                }
            }
        }
        self.previa.atalhos(ui);
    }

    /// `resumo`: tudo que vai entrar no arquivo, com o que vem de fora do
    /// editor e a prévia não mostra.
    pub fn desenhar(&mut self, ui: &mut Ui, area: Rect, resumo: &Resumo) -> Acao {
        self.receber(ui.ctx());
        self.atalhos(ui);
        let topo = caixa(area.left(), area.top(), area.width(), 40.);
        let acao = self.cabecalho(ui, topo, resumo).unwrap_or(Acao::Nada);
        let corpo = Rect::from_min_max(pos2(area.left(), topo.bottom() + 8.), area.max);
        let a = Areas::novas(corpo, self.previa.aspecto().unwrap_or(1.6));

        ui.painter().rect_filled(a.palco, 12, cor(0x0A0D14));
        self.previa.desenhar_palco(ui, a.palco.shrink(4.));
        if ui
            .interact(a.palco, ui.id().with("palco"), Sense::click())
            .clicked()
        {
            self.previa.alternar();
        }
        self.modelos(ui, a.modelos, a.colunas);
        self.transporte(ui, a.tocar);
        self.ajustes(ui, a.ajustes);
        if self.duracao > 0.0 {
            let cena = Cena {
                duracao: self.duracao,
                tempo: self.previa.tempo(),
                onda: &self.onda,
                tira: &self.tira,
            };
            let Edicao { curva, corte } = &mut self.atual;
            if let Some(t) = self.grafico.desenhar(ui, a.grafico, curva, corte, &cena) {
                self.previa.buscar(t);
            }
        } else {
            ui.painter().rect_filled(a.grafico, 14, cor(0x0B0E16));
            borda(ui.painter(), a.grafico, 14, BORDA);
            let texto = if self.previa.erro.is_some() || self.previa.aspecto().is_some() {
                "Não consegui ler a duração deste vídeo, então não há curva para editar."
            } else {
                "Lendo o vídeo…"
            };
            centro(ui.painter(), a.grafico, texto, fonte(14.), APOIO);
        }

        self.registrar(ui);
        self.sincronizar_previa();
        if self.mudou_em.is_some() {
            ui.ctx().request_repaint_after(PAUSA_DESFAZER);
        }
        acao
    }

    fn cabecalho(&mut self, ui: &mut Ui, r: Rect, resumo: &Resumo) -> Option<Acao> {
        let p = ui.painter().clone();
        let y = r.center().y;
        let mut acao = None;
        let sair = caixa(r.right() - 36., y - 18., 36., 36.);
        if botao(ui, "sair", sair, "x", "", Tipo::Leve, true)
            .on_hover_text("Fechar. A edição fica guardada neste vídeo.")
            .clicked()
        {
            acao = Some(Acao::Fechar);
        }
        let exportar = caixa(sair.left() - 138., y - 19., 128., 38.);
        let pronto = self.duracao > 0.0;
        if botao(
            ui,
            "exportar",
            exportar,
            "download",
            "Exportar",
            Tipo::Acao,
            pronto,
        )
        .on_hover_text(format!("Exporta só este vídeo. {}", resumo.completo()))
        .clicked()
        {
            acao = Some(Acao::Exportar);
        }
        let mut direita = exportar.left() - 16.;
        if pronto {
            // Duração de antes e de depois: a conta que todo mundo faz.
            let depois = p.layout_no_wrap(
                relogio_fino(self.duracao_final() / resumo.velocidade.unwrap_or(1.0)),
                forte(16.),
                MENTA,
            );
            let antes = p.layout_no_wrap(relogio_fino(self.duracao), fonte(14.), APOIO);
            let x = direita - depois.size().x;
            let meio = |g: &Arc<Galley>| y - g.size().y / 2.;
            let seta = pos2(x - 15., y);
            let xa = x - 30. - antes.size().x;
            icone(&p, "para", seta, 13., APOIO);
            let (yd, ya) = (meio(&depois), meio(&antes));
            p.galley(pos2(x, yd), depois, MENTA);
            p.galley(pos2(xa, ya), antes, APOIO);
            let faixa = Rect::from_min_max(pos2(xa, r.top()), pos2(direita, r.bottom()));
            ui.interact(faixa, ui.id().with("duracoes"), Sense::hover())
                .on_hover_text("Duração original e duração final");
            direita = xa - 16.;
        }
        texto(&p, r.left(), y, "Editor rápido", titulo(20.), TEXTO);
        let x = r.left() + 152.;
        let fora = resumo.alem_da_edicao();
        if fora.is_empty() {
            curto(&p, x, y + 1., direita - x, &self.nome, fonte(14.), APOIO);
            return acao;
        }
        curto(&p, x, y - 8., direita - x, &self.nome, fonte(13.), APOIO);
        let fora = format!("Também entra: {fora}");
        curto(&p, x, y + 10., direita - x, &fora, forte(13.), LILAS);
        ui.interact(
            Rect::from_min_max(pos2(x, y), pos2(direita, r.bottom())),
            ui.id().with("tambem"),
            Sense::hover(),
        )
        .on_hover_text(format!(
            "{}\n\nA prévia mostra só o gráfico e o corte.",
            resumo.completo()
        ));
        acao
    }

    fn modelos(&mut self, ui: &mut Ui, r: Rect, colunas: usize) {
        let n = Curva::presets().len();
        let linhas = n.div_ceil(colunas) as f32;
        let vao = 6.;
        let w = (r.width() - vao * (colunas - 1) as f32) / colunas as f32;
        let h = ((r.height() - vao * (linhas - 1.)) / linhas).min(76.);
        for (i, (nome, fracoes)) in Curva::presets().iter().enumerate() {
            let c = caixa(
                r.left() + (w + vao) * (i % colunas) as f32,
                r.top() + (h + vao) * (i / colunas) as f32,
                w,
                h,
            );
            let id = ui.id().with(("modelo", i));
            let sentido = if self.duracao > 0.0 {
                Sense::click()
            } else {
                Sense::hover()
            };
            let resp = ui
                .interact(c, id, sentido)
                .on_hover_cursor(CursorIcon::PointingHand);
            let ativo = self.duracao > 0.0 && self.modelo(fracoes) == self.atual.curva;
            let k = ui
                .ctx()
                .animate_bool_with_time(id, resp.hovered() || resp.has_focus(), 0.12);
            let p = ui.painter().with_clip_rect(c);
            p.rect_filled(c, 9, crate::arte::mistura(cor(0x1B2130), cor(0x28314A), k));
            if ativo {
                borda(&p, c, 9, MENTA);
            } else if resp.has_focus() {
                borda(&p, c, 9, LILAS);
            }
            let curva = Curva {
                pontos: fracoes
                    .iter()
                    .map(|(tempo, velocidade)| PontoCurva {
                        tempo: *tempo,
                        velocidade: *velocidade,
                    })
                    .collect(),
                pitch_acompanha: false,
            };
            let tinta = if ativo { MENTA } else { TEXTO };
            if h >= 56. {
                let desenho = caixa(c.left() + 12., c.top() + 9., w - 24., h - 36.);
                miniatura(&p, desenho, &curva, 1.0, ativo);
                let y = c.bottom() - 13.;
                curto(&p, c.left() + 12., y, w - 20., nome, forte(12.5), tinta);
            } else {
                let larg = (w * 0.22).min(34.);
                let desenho = caixa(c.left() + 8., c.top() + 8., larg, h - 16.);
                miniatura(&p, desenho, &curva, 1.0, ativo);
                let x = desenho.right() + 7.;
                curto(
                    &p,
                    x,
                    c.center().y,
                    c.right() - x - 4.,
                    nome,
                    forte(12.),
                    tinta,
                );
            }
            if resp.clicked() {
                self.aplicar_modelo(fracoes);
            }
        }
    }

    fn transporte(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let y = r.center().y;
        let pronto = self.duracao > 0.0;
        let tocando = self.previa.tocando();
        let b = caixa(r.left(), y - 19., 46., 38.);
        let nome = if tocando { "pausa" } else { "iniciar" };
        if botao(ui, "tocar", b, nome, "", Tipo::Acao, pronto)
            .on_hover_text("Tocar ou pausar (Espaço)")
            .clicked()
        {
            self.previa.alternar();
        }
        let b = caixa(b.right() + 6., y - 18., 36., 36.);
        let resp = botao(ui, "repetir", b, "repetir", "", Tipo::Leve, pronto);
        if self.repetir {
            icone(&p, "repetir", b.center(), 20., MENTA);
        }
        if resp
            .on_hover_text(if self.repetir {
                "Repetindo o trecho. Clique para tocar uma vez só."
            } else {
                "Tocar em repetição"
            })
            .clicked()
        {
            self.repetir = !self.repetir;
        }
        let x = b.right() + 10.;
        let t = p.layout_no_wrap(relogio_fino(self.previa.tempo()), forte(15.), TEXTO);
        p.galley(pos2(x, y - t.size().y / 2.), t, TEXTO);
        // Velocidade neste instante, na cor da curva.
        let v = if pronto {
            self.atual.curva.velocidade_em(self.previa.tempo())
        } else {
            1.0
        };
        let ficha = caixa(x + 64., y - 14., 62., 28.);
        let tinta = cor_da_velocidade(v);
        p.rect_filled(ficha, 14, tinta.gamma_multiply(0.18));
        centro(&p, ficha, &format!("{}x", numero(v)), forte(14.), tinta);
        self.previa
            .desenhar_volume(ui, caixa(ficha.right() + 12., y - 18., 126., 36.));
    }

    fn ajustes(&mut self, ui: &mut Ui, r: Rect) {
        let y = r.center().y;
        let pronto = self.duracao > 0.0;
        let tom = caixa(r.right() - 270., y - 18., 270., 36.);
        alternador(
            ui,
            "tom",
            tom,
            &mut self.atual.curva.pitch_acompanha,
            [
                ("Tom normal", "A voz mantém o tom; só o ritmo muda."),
                (
                    "Tom acompanha",
                    "Acelerar afina e desacelerar engrossa, como fita.",
                ),
            ],
        );
        let mudou = self.mudou_em.is_some();
        let mut x = r.left();
        for (nome, dica, ativo) in [
            (
                "desfazer",
                "Desfazer (Ctrl+Z)",
                mudou || !self.desfazer.is_empty(),
            ),
            (
                "refazer",
                "Refazer (Ctrl+Y)",
                !mudou && !self.refazer.is_empty(),
            ),
        ] {
            let b = caixa(x, y - 18., 36., 36.);
            if botao(ui, nome, b, nome, "", Tipo::Leve, ativo)
                .on_hover_text(dica)
                .clicked()
            {
                if nome == "desfazer" {
                    self.voltar();
                } else {
                    self.avancar();
                }
            }
            x += 40.;
        }
        let limpa = Edicao {
            curva: Curva {
                pitch_acompanha: self.atual.curva.pitch_acompanha,
                ..Curva::reta(self.duracao)
            },
            corte: (0.0, self.duracao),
        };
        let b = caixa(x + 2., y - 18., 92., 36.);
        if botao(
            ui,
            "zerar",
            b,
            "",
            "Restaurar",
            Tipo::Normal,
            pronto && self.atual != limpa,
        )
        .on_hover_text("Volta à velocidade normal e ao vídeo inteiro. Dá para desfazer.")
        .clicked()
        {
            self.registrar_ja();
            self.trocar(limpa);
            self.registrar_ja();
        }
    }
}

/// Onde cada parte do editor fica.
struct Areas {
    palco: Rect,
    modelos: Rect,
    colunas: usize,
    tocar: Rect,
    ajustes: Rect,
    grafico: Rect,
}

impl Areas {
    /// Vídeo em pé ganha uma coluna da altura toda; deitado, fica em cima
    /// do gráfico. Nos dois casos o gráfico leva perto da metade da tela.
    fn novas(corpo: Rect, aspecto: f32) -> Self {
        const V: f32 = 8.;
        if aspecto < 0.85 {
            let w = (corpo.height() * aspecto).clamp(180., corpo.width() * 0.4);
            let palco = Rect::from_min_size(corpo.min, vec2(w, corpo.height()));
            let d = Rect::from_min_max(pos2(palco.right() + 10., corpo.top()), corpo.max);
            let linha = |y: f32, h: f32| caixa(d.left(), y, d.width(), h);
            let modelos = linha(d.top(), if d.height() > 600. { 134. } else { 82. });
            let tocar = linha(modelos.bottom() + V, 40.);
            let ajustes = linha(tocar.bottom() + V, 36.);
            return Self {
                palco,
                modelos,
                colunas: 4,
                tocar,
                ajustes,
                grafico: Rect::from_min_max(pos2(d.left(), ajustes.bottom() + V), d.max),
            };
        }
        let grafico_h = ((corpo.height() - 40. - 2. * V) * 0.5).clamp(232., 440.);
        let grafico = Rect::from_min_max(pos2(corpo.left(), corpo.bottom() - grafico_h), corpo.max);
        let barra = caixa(corpo.left(), grafico.top() - V - 40., corpo.width(), 40.);
        let lado = 316_f32.min(corpo.width() * 0.4);
        let corte = corpo.right() - lado;
        let base = barra.top() - V;
        Self {
            palco: Rect::from_min_max(corpo.min, pos2(corte - 10., base)),
            modelos: Rect::from_min_max(pos2(corte, corpo.top()), pos2(corpo.right(), base)),
            colunas: 2,
            tocar: caixa(barra.left(), barra.top(), 364., 40.),
            ajustes: Rect::from_min_max(pos2(barra.right() - 460., barra.top()), barra.max),
            grafico,
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.fechado.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(edicao: Option<&EditOptions>) -> (Context, Editor) {
        let ctx = Context::default();
        aplicar(&ctx);
        let arquivo = PathBuf::from("nao-existe.mp4");
        let mut editor = Editor::abrir(&ctx, 7, arquivo, true, edicao);
        editor.definir_duracao(12.0);
        (ctx, editor)
    }

    fn quadro(ctx: &Context, editor: &mut Editor, tam: Vec2, events: Vec<Event>) -> Acao {
        let entrada = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, tam)),
            events,
            ..Default::default()
        };
        let mut acao = Acao::Nada;
        let _ = ctx.run(entrada, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                acao = editor.desenhar(ui, ctx.screen_rect().shrink(26.), &Resumo::default());
            });
        });
        acao
    }

    fn tecla(key: Key, modifiers: Modifiers) -> Vec<Event> {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]
    }

    #[test]
    fn sem_mudanca_nao_ha_edicao_e_modelo_vira_edicao() {
        let (_, mut e) = editor(None);
        assert_eq!(e.edicao(), None);
        e.aplicar_modelo(&[(0.0, 2.0), (1.0, 2.0)]);
        let edicao = e.edicao().unwrap();
        assert_eq!(edicao.trim_start, None);
        assert!((e.duracao_final() - 6.0).abs() < 1e-6);
        assert!(edicao.curva.is_some());
    }

    #[test]
    fn reabrir_traz_curva_corte_e_ajustes_da_edicao_rapida() {
        let (_, mut e) = editor(None);
        e.atual.corte = (2.0, 8.0);
        e.aplicar_modelo(&[(0.0, 1.0), (0.5, 3.0), (1.0, 1.0)]);
        // O modelo cabe no trecho cortado, não no vídeo inteiro.
        assert!((e.atual.curva.velocidade_em(5.0) - 3.0).abs() < 1e-6);
        let guardada = EditOptions {
            mute: true,
            ..e.edicao().unwrap()
        };
        let (_, volta) = editor(Some(&guardada));
        assert_eq!(volta.atual, e.atual);
        assert_eq!(volta.edicao(), Some(guardada));
    }

    #[test]
    fn um_gesto_um_passo_de_desfazer() {
        let (ctx, mut e) = editor(None);
        let tam = vec2(900., 600.);
        quadro(&ctx, &mut e, tam, vec![]);
        let i = Grafico::criar(&mut e.atual.curva, 4.0, 2.0);
        e.registrar_ja();
        e.grafico.selecionado = Some(i);
        // Várias setas seguidas viram um passo; selecionar não vira.
        for _ in 0..5 {
            quadro(&ctx, &mut e, tam, tecla(Key::ArrowUp, Modifiers::NONE));
        }
        assert!((e.atual.curva.pontos[i].velocidade - 2.25).abs() < 1e-6);
        quadro(&ctx, &mut e, tam, tecla(Key::Z, Modifiers::COMMAND));
        assert_eq!(e.atual.curva.pontos[i].velocidade, 2.0);
        quadro(&ctx, &mut e, tam, tecla(Key::Z, Modifiers::COMMAND));
        assert_eq!(e.atual.curva.pontos.len(), 2);
        quadro(&ctx, &mut e, tam, tecla(Key::Z, Modifiers::COMMAND));
        assert!(e.atual.curva.neutra());
        for _ in 0..2 {
            quadro(&ctx, &mut e, tam, tecla(Key::Y, Modifiers::COMMAND));
        }
        assert!((e.atual.curva.pontos[i].velocidade - 2.25).abs() < 1e-6);
    }

    #[test]
    fn digitar_num_campo_nao_apaga_nem_move_o_ponto() {
        let (ctx, mut e) = editor(None);
        let tam = vec2(900., 600.);
        let i = Grafico::criar(&mut e.atual.curva, 4.0, 2.0);
        e.grafico.selecionado = Some(i);
        quadro(&ctx, &mut e, tam, vec![]);
        ctx.memory_mut(|m| m.request_focus(Id::new("um campo qualquer")));
        for k in [Key::Delete, Key::Backspace, Key::ArrowLeft, Key::ArrowUp] {
            // Só a parte dos atalhos: o foco fictício cai no fim do quadro.
            let _ = ctx.run(
                RawInput {
                    events: tecla(k, Modifiers::NONE),
                    ..Default::default()
                },
                |ctx| {
                    ctx.memory_mut(|m| m.request_focus(Id::new("um campo qualquer")));
                    CentralPanel::default().show(ctx, |ui| e.atalhos(ui));
                },
            );
        }
        assert_eq!(e.atual.curva.pontos.len(), 3);
        assert_eq!(e.atual.curva.pontos[i].velocidade, 2.0);
        ctx.memory_mut(|m| m.surrender_focus(Id::new("um campo qualquer")));
        quadro(&ctx, &mut e, tam, tecla(Key::Delete, Modifiers::NONE));
        assert_eq!(e.atual.curva.pontos.len(), 2);
    }

    #[test]
    fn nada_se_sobrepoe_em_nenhum_tamanho_nem_formato() {
        for tam in [vec2(848., 500.), vec2(1068., 680.), vec2(1560., 980.)] {
            let corpo = Rect::from_min_size(pos2(26., 74.), tam);
            for aspecto in [9. / 16., 0.8, 1.0, 16. / 9., 2.4] {
                let a = Areas::novas(corpo, aspecto);
                let partes = [a.palco, a.modelos, a.tocar, a.ajustes, a.grafico];
                for (i, r) in partes.iter().enumerate() {
                    assert!(
                        corpo.expand(0.5).contains_rect(*r),
                        "{tam:?} {aspecto}: {i}"
                    );
                    for outra in &partes[i + 1..] {
                        let comum = r.shrink(0.5).intersect(outra.shrink(0.5));
                        assert!(!comum.is_positive(), "{tam:?} {aspecto}: {i}");
                    }
                }
                assert!(a.grafico.height() >= 231., "{tam:?} {aspecto}");
                assert!(a.palco.height() >= 200., "{tam:?} {aspecto}");
                assert!(a.ajustes.width() >= 459., "{tam:?} {aspecto}");
            }
        }
    }

    #[test]
    fn exportar_e_fechar_estao_na_tela_na_menor_janela() {
        for tam in [vec2(900., 600.), vec2(1120., 780.), vec2(1920., 1080.)] {
            for (dx, esperado) in [(18., Acao::Fechar), (110., Acao::Exportar)] {
                let (ctx, mut e) = editor(None);
                quadro(&ctx, &mut e, tam, vec![]);
                let alvo = pos2(tam.x - 26. - dx, 26. + 20.);
                let clique = |pressed| Event::PointerButton {
                    pos: alvo,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                quadro(&ctx, &mut e, tam, vec![Event::PointerMoved(alvo)]);
                quadro(&ctx, &mut e, tam, vec![clique(true)]);
                let acao = quadro(&ctx, &mut e, tam, vec![clique(false)]);
                assert_eq!(acao, esperado, "em {tam:?}");
            }
        }
    }
}
