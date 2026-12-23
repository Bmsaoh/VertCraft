//! Prévia interna: vídeo, áudio e GIF tocando pela sessão do core, e
//! imagem com zoom.
//!
//! Abrir o arquivo (ffprobe, primeira imagem, forma de onda) acontece
//! fora da thread da interface: a janela aparece na hora e o vídeo entra
//! quando estiver pronto.

use crate::audio::{SaidaAudio, Situacao};
use crate::tema::*;
use crate::widgets::*;
use eframe::egui::*;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use vertcraft::preview::{forma_de_onda, quadro_unico, Quadro, SessaoPreview};
use vertcraft::{Curva, MediaKind};

const ERRO_ABRIR: &str =
    "Não consegui tocar este arquivo na prévia. Você ainda pode converter normalmente.";
const VOLUME_PADRAO: f32 = 0.8;

/// Resultados que chegam da thread de abertura.
enum Chegada {
    Imagem(Quadro),
    Sessao(Box<SessaoPreview>),
    Onda(Vec<f32>),
    Erro(String),
}

pub struct Previa {
    chegadas: Receiver<Chegada>,
    abrindo: bool,
    sessao: Option<SessaoPreview>,
    saida: Option<SaidaAudio>,
    textura: Option<TextureHandle>,
    onda: Vec<f32>,
    imagem: bool,
    zoom: f32,
    pan: Vec2,
    volume: f32,
    volume_antes: f32,
    pub erro: Option<String>,
    pub tela_cheia: bool,
    /// Curva e corte pedidos antes de a sessão abrir.
    curva: Option<Curva>,
    janela: Option<(f64, f64)>,
    /// Até quando redesenhar depois de pausar (fim da rampa do som).
    acordada_ate: Instant,
}

impl Previa {
    pub fn abrir(ctx: &Context, caminho: PathBuf, leve: bool) -> Self {
        let extensao = caminho
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let tipo = vertcraft::detect_kind(&caminho);
        let imagem = tipo == MediaKind::Image && extensao != "gif";
        // De um link, a forma de onda leria o arquivo inteiro pela rede.
        let na_rede = caminho.to_str().is_some_and(crate::fila::link_valido);
        let (tx, chegadas) = channel();
        let repintar = ctx.clone();
        std::thread::spawn(move || {
            let enviar = |c: Chegada| {
                let _ = tx.send(c);
                repintar.request_repaint();
            };
            if imagem {
                enviar(match quadro_unico(&caminho, 0.0, 1920) {
                    Some(q) => Chegada::Imagem(q),
                    None => Chegada::Erro(ERRO_ABRIR.into()),
                });
                return;
            }
            match SessaoPreview::abrir_com_teto(&caminho, leve) {
                Ok(sessao) => {
                    let so_som = !sessao.tem_video;
                    enviar(Chegada::Sessao(Box::new(sessao)));
                    if so_som && !na_rede {
                        enviar(Chegada::Onda(onda_de(&caminho)));
                    }
                }
                Err(detalhe) => {
                    eprintln!("prévia: {detalhe}");
                    enviar(Chegada::Erro(ERRO_ABRIR.into()));
                }
            }
        });
        let volume = ctx
            .data(|d| d.get_temp(Id::new("volume-previa")))
            .unwrap_or(VOLUME_PADRAO);
        Self {
            chegadas,
            abrindo: true,
            sessao: None,
            saida: None,
            textura: None,
            onda: Vec::new(),
            imagem,
            zoom: 1.0,
            pan: Vec2::ZERO,
            volume,
            volume_antes: VOLUME_PADRAO,
            erro: None,
            tela_cheia: false,
            curva: None,
            janela: None,
            acordada_ate: Instant::now(),
        }
    }

    pub fn tempo(&self) -> f64 {
        self.sessao.as_ref().map_or(0.0, |s| s.tempo_atual())
    }

    pub fn duracao(&self) -> Option<f64> {
        self.sessao.as_ref().and_then(|s| s.duracao)
    }

    /// Largura dividida pela altura do vídeo.
    pub fn aspecto(&self) -> Option<f32> {
        self.sessao
            .as_ref()
            .map(|s| s.largura as f32 / s.altura.max(1) as f32)
    }

    pub fn tocando(&self) -> bool {
        self.sessao.as_ref().is_some_and(|s| s.tocando())
    }

    /// Curva ouvida e vista ao vivo (`None` = velocidade normal).
    pub fn definir_curva(&mut self, curva: Option<Curva>) {
        match &mut self.sessao {
            Some(s) => s.definir_curva(curva),
            None => self.curva = curva,
        }
    }

    /// Trecho que a prévia toca: para no fim e recomeça do início.
    pub fn definir_janela(&mut self, inicio: f64, fim: f64) {
        match &mut self.sessao {
            Some(s) => s.definir_janela(inicio, fim),
            None => self.janela = Some((inicio, fim)),
        }
    }

    pub fn buscar(&mut self, tempo: f64) {
        if let Some(s) = &mut self.sessao {
            s.buscar(tempo);
        }
    }

    pub fn alternar(&mut self) {
        if let Some(s) = &mut self.sessao {
            if s.tocando() {
                s.pausar();
                self.acordada_ate = Instant::now() + Duration::from_millis(200);
            } else {
                s.retomar();
            }
        }
    }

    pub fn terminou(&self) -> bool {
        self.sessao.as_ref().is_some_and(|s| s.terminou())
    }

    /// Volta ao início do trecho e toca.
    pub fn recomecar(&mut self) {
        if let Some(s) = &mut self.sessao {
            s.retomar();
        }
    }

    pub fn definir_volume(&mut self, ctx: &Context, volume: f32) {
        self.volume = volume;
        ctx.data_mut(|d| d.insert_temp(Id::new("volume-previa"), volume));
        if let Some(saida) = &self.saida {
            saida.definir_volume(volume);
        }
    }

    /// Recebe o que chegou das threads e atualiza a imagem. Chamar uma
    /// vez por quadro da interface.
    pub fn atualizar(&mut self, ctx: &Context) {
        while let Ok(chegada) = self.chegadas.try_recv() {
            match chegada {
                Chegada::Imagem(q) => {
                    self.abrindo = false;
                    self.mostrar(ctx, q);
                }
                Chegada::Sessao(mut sessao) => {
                    self.abrindo = false;
                    sessao.definir_curva(self.curva.take());
                    if let Some((inicio, fim)) = self.janela.take() {
                        sessao.definir_janela(inicio, fim);
                        if inicio > 0.0 {
                            sessao.buscar(inicio);
                        }
                    }
                    if sessao.tem_audio {
                        let fonte = sessao.fluxo().clone();
                        self.saida = Some(SaidaAudio::abrir(fonte, self.volume));
                    }
                    self.sessao = Some(*sessao);
                }
                Chegada::Onda(onda) => self.onda = onda,
                Chegada::Erro(erro) => {
                    self.abrindo = false;
                    self.erro = Some(erro);
                }
            }
        }
        let Some(sessao) = &mut self.sessao else {
            return;
        };
        if self.textura.is_none() && self.erro.is_none() {
            if let Some(detalhe) = sessao.erro() {
                eprintln!("prévia: {detalhe}");
                self.erro = Some(ERRO_ABRIR.into());
            }
        }
        let acordada = sessao.esperando() || Instant::now() < self.acordada_ate;
        let tocando = sessao.tocando();
        if let Some(q) = sessao.quadro_devido() {
            self.mostrar(ctx, q);
        }
        // O egui desconta um quadro previsto do prazo: sem somar de volta,
        // "daqui a 8 ms" virava "já", e a tela era refeita 144 vezes por
        // segundo num monitor rápido, gastando um núcleo inteiro.
        let previsto = Duration::from_secs_f32(ctx.input(|i| i.predicted_dt));
        if tocando {
            ctx.request_repaint_after(Duration::from_millis(12) + previsto);
        } else if acordada {
            ctx.request_repaint_after(Duration::from_millis(30) + previsto);
        }
    }

    fn mostrar(&mut self, ctx: &Context, q: Quadro) {
        let imagem =
            ColorImage::from_rgba_unmultiplied([q.largura as usize, q.altura as usize], &q.rgba);
        match &mut self.textura {
            Some(t) => t.set(imagem, TextureOptions::LINEAR),
            None => self.textura = Some(ctx.load_texture("previa", imagem, TextureOptions::LINEAR)),
        }
    }

    /// Aviso curto quando o arquivo tem som mas nenhuma saída abriu.
    fn aviso_som(&self) -> Option<&'static str> {
        let muda = self
            .saida
            .as_ref()
            .is_some_and(|s| matches!(s.situacao(), Situacao::Muda(_)));
        muda.then_some(if cfg!(target_os = "linux") {
            "Sem som: nenhuma saída abriu. No PipeWire, instale o pacote pipewire-pulse."
        } else {
            "Sem som: nenhuma saída de áudio abriu. O vídeo segue no ritmo certo."
        })
    }

    /// Só a imagem (ou a onda, ou o estado de espera) dentro de `palco`.
    pub fn desenhar_palco(&mut self, ui: &mut Ui, palco: Rect) {
        let p = ui.painter().with_clip_rect(palco);
        if let Some(erro) = &self.erro {
            let g = p.layout(erro.clone(), fonte(15.), AVISO, palco.width() - 40.);
            p.galley(palco.center() - g.size() * 0.5, g, AVISO);
            return;
        }
        if let Some(t) = &self.textura {
            let tam = t.size_vec2();
            let escala = (palco.width() / tam.x).min(palco.height() / tam.y);
            let r = Rect::from_center_size(palco.center() + self.pan, tam * escala * self.zoom);
            Image::new(t)
                .corner_radius(if self.zoom > 1.0 { 0 } else { 8 })
                .paint_at(&ui.new_child(UiBuilder::new().max_rect(palco)), r);
        } else if !self.onda.is_empty() {
            let duracao = self.duracao().unwrap_or(1.0).max(0.1);
            let progresso = (self.tempo() / duracao) as f32;
            let n = self.onda.len() as f32;
            let passo = (palco.width() - 48.) / n;
            for (i, pico) in self.onda.iter().enumerate() {
                let x = palco.left() + 24. + passo * i as f32;
                let h = (pico * palco.height() * 0.7).max(3.);
                let c = if i as f32 / n <= progresso {
                    MENTA
                } else {
                    cor(0x3A4560)
                };
                let r = Rect::from_center_size(pos2(x, palco.center().y), vec2(3., h));
                p.rect_filled(r, 1, c);
            }
        } else if self.abrindo || self.sessao.as_ref().is_some_and(|s| s.tem_video) {
            let r = Rect::from_center_size(palco.center() - vec2(0., 14.), Vec2::splat(26.));
            Spinner::new().color(MENTA).paint_at(ui, r);
            let baixo = caixa(palco.left(), palco.center().y + 10., palco.width(), 24.);
            centro(&p, baixo, "Abrindo a prévia…", fonte(14.), APOIO);
        } else {
            icone(&p, "nota", palco.center(), 40., APOIO);
        }
        if let Some(aviso) = self.aviso_som() {
            let g = p.layout_no_wrap(aviso.into(), fonte(13.), AVISO);
            let r = Rect::from_center_size(
                pos2(palco.center().x, palco.top() + 24.),
                g.size() + vec2(24., 12.),
            );
            p.rect_filled(r, 8, cor(0x2A1E12));
            borda(&p, r, 8, cor(0x6B5433));
            p.galley(r.min + vec2(12., 6.), g, AVISO);
        }
    }

    /// Botão de volume com o trilho ao lado (`r` com ~130 x 36).
    pub fn desenhar_volume(&mut self, ui: &mut Ui, r: Rect) {
        let mudo = self.volume <= 0.001;
        let b = caixa(r.left(), r.center().y - 18., 36., 36.);
        let nome = if mudo { "mudo" } else { "som" };
        if botao(ui, "previa-mudo", b, nome, "", Tipo::Leve, true)
            .on_hover_text(if mudo { "Ligar o som" } else { "Silenciar" })
            .clicked()
        {
            let novo = if mudo { self.volume_antes } else { 0.0 };
            if !mudo {
                self.volume_antes = self.volume;
            }
            self.definir_volume(ui.ctx(), novo);
        }
        let t = Rect::from_min_max(pos2(b.right() + 2., r.top()), r.max);
        if let Some(v) = trilho(ui, "previa-volume", t, self.volume) {
            self.definir_volume(ui.ctx(), v);
        }
    }

    /// Espaço, setas e F, quando ninguém está usando o teclado.
    pub fn atalhos(&mut self, ui: &Ui) {
        if !teclado_livre(ui) || self.sessao.is_none() {
            return;
        }
        let tecla = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if tecla(Key::Space) {
            self.alternar();
        }
        if tecla(Key::ArrowLeft) {
            self.buscar(self.tempo() - 5.0);
        }
        if tecla(Key::ArrowRight) {
            self.buscar(self.tempo() + 5.0);
        }
    }

    pub fn definir_tela_cheia(&mut self, ctx: &Context, cheia: bool) {
        if self.tela_cheia != cheia {
            self.tela_cheia = cheia;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(cheia));
        }
    }

    /// Prévia completa: palco, linha do tempo e controles. `marcadores`
    /// = (início, fim) da Edição rápida, devolvidos arrastados.
    pub fn desenhar(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        marcadores: Option<(&mut Option<f64>, &mut Option<f64>)>,
    ) {
        self.atualizar(ui.ctx());
        let p = ui.painter().clone();
        p.rect_filled(area, 14, cor(0x0A0D14));
        borda(&p, area, 14, BORDA);
        if self.imagem {
            self.desenhar_imagem(ui, area);
            return;
        }
        self.atalhos(ui);
        let palco = Rect::from_min_max(area.min + vec2(8., 8.), area.max - vec2(8., 104.));
        self.desenhar_palco(ui, palco);
        if self.sessao.is_some() {
            let clique = ui.interact(palco, Id::new("previa-palco"), Sense::click());
            if clique.double_clicked() {
                // O primeiro clique já trocou tocar por pausar: desfaz.
                self.alternar();
                self.definir_tela_cheia(ui.ctx(), !self.tela_cheia);
            } else if clique.clicked() {
                self.alternar();
            }
        }
        let duracao = self.duracao().unwrap_or(0.0);
        let barra = caixa(
            area.left() + 16.,
            palco.bottom() + 12.,
            area.width() - 32.,
            32.,
        );
        self.linha_do_tempo(ui, barra, duracao, marcadores);

        let y = area.bottom() - 30.;
        let tocando = self.tocando();
        let pronto = self.sessao.is_some();
        let (nome, dica) = if tocando {
            ("pausa", "Pausar · Espaço")
        } else {
            ("iniciar", "Tocar · Espaço")
        };
        let b = caixa(area.left() + 16., y - 20., 46., 40.);
        if botao(ui, "previa-play", b, nome, "", Tipo::Acao, pronto)
            .on_hover_text(dica)
            .clicked()
        {
            self.alternar();
        }
        for (i, (rotulo, salto, dica)) in [
            ("−5 s", -5.0, "Voltar 5 s · seta para a esquerda"),
            ("+5 s", 5.0, "Avançar 5 s · seta para a direita"),
        ]
        .into_iter()
        .enumerate()
        {
            let b = caixa(area.left() + 70. + 66. * i as f32, y - 18., 60., 36.);
            if botao(ui, ("previa-salto", i), b, "", rotulo, Tipo::Normal, pronto)
                .on_hover_text(dica)
                .clicked()
            {
                self.buscar(self.tempo() + salto);
            }
        }
        texto(
            &p,
            area.left() + 214.,
            y,
            &format!("{} / {}", relogio(self.tempo()), relogio(duracao)),
            forte(14.),
            TEXTO,
        );
        let cheia = caixa(area.right() - 52., y - 18., 36., 36.);
        if self.sessao.as_ref().is_some_and(|s| s.tem_audio) {
            self.desenhar_volume(ui, caixa(cheia.left() - 146., y - 18., 136., 36.));
        }
        if botao(ui, "previa-cheia", cheia, "cheia", "", Tipo::Leve, true)
            .on_hover_text("Tela cheia · F")
            .clicked()
            || (teclado_livre(ui) && ui.input(|i| i.key_pressed(Key::F)))
        {
            self.definir_tela_cheia(ui.ctx(), !self.tela_cheia);
        }
    }

    fn desenhar_imagem(&mut self, ui: &mut Ui, area: Rect) {
        let palco = Rect::from_min_max(area.min + vec2(8., 8.), area.max - vec2(8., 48.));
        let resp = ui.interact(palco, Id::new("previa-imagem"), Sense::click_and_drag());
        if resp.hovered() {
            let rolagem = ui.input(|i| i.smooth_scroll_delta.y + (i.zoom_delta() - 1.0) * 600.0);
            if rolagem != 0.0 {
                self.zoom = (self.zoom * (1.0 + rolagem * 0.002)).clamp(0.25, 8.0);
            }
        }
        if resp.dragged() {
            self.pan += resp.drag_delta();
        }
        if resp.double_clicked() {
            (self.zoom, self.pan) = (1.0, Vec2::ZERO);
        }
        self.desenhar_palco(ui, palco);
        texto(
            ui.painter(),
            area.left() + 16.,
            area.bottom() - 24.,
            "Role para dar zoom, arraste para mover, dois cliques para encaixar.",
            fonte(13.),
            APOIO,
        );
    }

    fn linha_do_tempo(
        &mut self,
        ui: &mut Ui,
        barra: Rect,
        duracao: f64,
        marcadores: Option<(&mut Option<f64>, &mut Option<f64>)>,
    ) {
        let (a, b) = (barra.left() + 8., barra.right() - 8.);
        let resp = ui
            .interact(barra, Id::new("previa-tempo"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        let em = |x: f32| ((x - a) / (b - a)).clamp(0.0, 1.0) as f64 * duracao;
        let para = |t: f64| a + (b - a) * (t / duracao.max(0.001)).clamp(0.0, 1.0) as f32;
        if duracao > 0.0 {
            if let Some(pos) = resp.interact_pointer_pos() {
                self.buscar(em(pos.x));
            }
        }
        let p = ui.painter().clone();
        let y = barra.center().y;
        let x = para(self.tempo());
        p.rect_filled(caixa(a, y - 3., b - a, 6.), 3, cor(0x2F384E));
        let mut faixa = (a, x);
        // Início e fim do corte, sempre com início < fim.
        if let Some((inicio, fim)) = marcadores.filter(|_| duracao > 0.2) {
            let ini = inicio.unwrap_or(0.0).clamp(0.0, duracao - 0.1);
            let f = fim.unwrap_or(duracao).clamp(ini + 0.1, duracao);
            self.definir_janela(ini, f);
            let trecho = Rect::from_min_max(pos2(para(ini), y - 11.), pos2(para(f), y + 11.));
            p.rect_filled(trecho, 4, MENTA.gamma_multiply(0.14));
            borda(&p, trecho, 4, MENTA.gamma_multiply(0.5));
            faixa = (para(ini).min(x), x.min(para(f)));
            for (valor, rotulo, c, t, minimo, maximo) in [
                (inicio, "Início", MENTA, ini, 0.0, f - 0.1),
                (fim, "Fim", LILAS, f, ini + 0.1, duracao),
            ] {
                // O punho fica para fora do trecho: com um corte curto os
                // dois não se cobrem.
                let lado = if rotulo == "Início" { -6. } else { 6. };
                let punho = Rect::from_center_size(pos2(para(t) + lado, y), vec2(12., 30.));
                let resp = ui
                    .interact(
                        punho.expand2(vec2(5., 4.)),
                        Id::new(("marcador", rotulo)),
                        Sense::drag(),
                    )
                    .on_hover_cursor(CursorIcon::ResizeHorizontal);
                p.rect_filled(punho, 4, c);
                linha(
                    &p,
                    punho.center() - vec2(0., 6.),
                    punho.center() + vec2(0., 6.),
                    TINTA,
                    2.,
                );
                if resp.dragged() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let novo = em(pos.x - lado).clamp(minimo, maximo);
                        *valor = Some(novo);
                        self.buscar(novo);
                    }
                }
                if resp.dragged() || resp.hovered() {
                    let g = p.layout_no_wrap(
                        format!("{rotulo} {}", relogio_fino(t)),
                        forte(12.),
                        TEXTO,
                    );
                    let largura = g.size().x + 16.;
                    let cx = (para(t) - largura / 2.).clamp(barra.left(), barra.right() - largura);
                    let balao = caixa(cx, barra.top() - 24., largura, 22.);
                    p.rect_filled(balao, 6, cor(0x2B3245));
                    p.galley(balao.min + vec2(8., 3.), g, TEXTO);
                }
            }
        }
        if faixa.1 > faixa.0 {
            p.rect_filled(caixa(faixa.0, y - 3., faixa.1 - faixa.0, 6.), 3, MENTA);
        }
        let raio = if resp.hovered() || resp.dragged() {
            8.
        } else {
            6.
        };
        p.circle_filled(pos2(x, y), raio, TEXTO);
        if let Some(pos) = resp.hover_pos().filter(|_| duracao > 0.0) {
            let g = p.layout_no_wrap(relogio_fino(em(pos.x)), forte(12.), TEXTO);
            let largura = g.size().x + 14.;
            let cx = (pos.x - largura / 2.).clamp(barra.left(), barra.right() - largura);
            let balao = caixa(cx, barra.top() - 24., largura, 22.);
            p.rect_filled(balao, 6, cor(0x2B3245));
            p.galley(balao.min + vec2(7., 3.), g, TEXTO);
        }
    }
}

fn onda_de(caminho: &Path) -> Vec<f32> {
    forma_de_onda(caminho, 140)
}

pub fn relogio(segundos: f64) -> String {
    let total = segundos.max(0.0) as u64;
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

/// Relógio com décimos, para pontos e cortes.
pub fn relogio_fino(segundos: f64) -> String {
    let decimos = (segundos.max(0.0) * 10.0).round() as u64;
    format!("{},{}", relogio((decimos / 10) as f64), decimos % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relogios() {
        assert_eq!(relogio(65.9), "1:05");
        assert_eq!(relogio(3661.0), "1:01:01");
        assert_eq!(relogio_fino(59.96), "1:00,0");
        assert_eq!(relogio_fino(3.12), "0:03,1");
    }
}
