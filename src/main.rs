#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod arte;
mod fila;
mod interface;
mod paineis;
mod tema;
mod widgets;
use eframe::egui::*;
use fila::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};
use tema::*;
use vertcraft::*;
use widgets::*;

#[derive(PartialEq, Clone, Copy, Debug, Hash)]
enum Painel {
    Efeitos,
    Edicao,
    Ajustes,
    Erro,
    Formato(u64),
    Qualidade,
    Lote,
}

struct Studio {
    itens: Vec<Item>,
    seq: u64,
    pasta: PathBuf,
    opcoes: ConvertOptions,
    edicao: EditOptions,
    rascunho: ConvertOptions,
    corte: EditOptions,
    inicio: String,
    fim: String,
    nova_pasta: PathBuf,
    link: bool,
    url: String,
    mp3: bool,
    previa: Option<DownloadPreview>,
    consultando: bool,
    rodando: bool,
    parar: Arc<AtomicBool>,
    tx: Sender<Evento>,
    rx: Receiver<Evento>,
    mini: Sender<(u64, PathBuf)>,
    modal: Option<Painel>,
    mensagem: String,
    logo: TextureHandle,
    paisagem: TextureHandle,
    demo: bool,
    salvo: Settings,
    atualizando: bool,
    captura: Option<PathBuf>,
    quadros: usize,
    saindo: bool,
}
impl Studio {
    fn novo(ctx: &Context, modo: &str, captura: Option<PathBuf>) -> Self {
        aplicar(ctx);
        let settings = load_settings();
        if !settings.motores_dir.trim().is_empty() {
            selecionar_motores(Some(PathBuf::from(settings.motores_dir.trim())));
        }
        let (tx, rx) = mpsc::channel();
        let mini = miniaturas(ctx.clone(), tx.clone());
        let mut app = Self {
            itens: vec![],
            seq: 0,
            pasta: expand_output_dir(&settings.out_dir),
            opcoes: ConvertOptions {
                quality: settings.quality,
                strip_metadata: settings.strip_metadata,
                ..Default::default()
            },
            edicao: Default::default(),
            rascunho: Default::default(),
            corte: Default::default(),
            inicio: String::new(),
            fim: String::new(),
            nova_pasta: expand_output_dir(&settings.out_dir),
            link: modo == "link",
            url: String::new(),
            mp3: settings.audio_only,
            previa: None,
            consultando: false,
            rodando: false,
            parar: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
            mini,
            modal: None,
            mensagem: String::new(),
            logo: ctx.load_texture("VertCraft", arte::marca(128), TextureOptions::LINEAR),
            paisagem: arte::vale(ctx, 0),
            demo: matches!(modo, "demo" | "efeitos" | "edicao" | "ajustes" | "pronta"),
            salvo: settings,
            atualizando: false,
            captura,
            quadros: 0,
            saindo: false,
        };
        if app.demo {
            // Captura de prova: pasta genérica, nunca caminho pessoal.
            app.pasta = default_output_dir();
            app.nova_pasta = default_output_dir();
            for (i, (nome, sub, fmt)) in [
                (
                    "video-exemplo.mov",
                    "Vídeo   •   128,4 MB   •   02:36",
                    "mp4",
                ),
                (
                    "audio-exemplo.wav",
                    "Áudio   •   32,6 MB   •   03:14",
                    "mp3",
                ),
                (
                    "imagem-exemplo.png",
                    "Imagem   •   8,2 MB   •   3840 × 2160",
                    "webp",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                app.seq += 1;
                let mut item = Item::novo(app.seq, nome.into());
                item.detalhes = sub.into();
                item.formato = fmt.into();
                if i != 1 {
                    item.mini = Some(arte::vale(ctx, if i == 0 { 1 } else { 2 }));
                }
                if modo == "demo" {
                    if i == 0 {
                        item.pct = 0.62;
                        item.estado = Estado::Rodando;
                    }
                    if i == 2 {
                        item.pct = 1.0;
                        item.estado = Estado::Pronto(PathBuf::new());
                    }
                }
                app.itens.push(item);
            }
            app.rodando = modo == "demo" && app.captura.is_none();
            match modo {
                "efeitos" => {
                    app.abrir(Painel::Efeitos);
                    app.rascunho.speed = 1.25;
                    app.rascunho.pitch_semitones = 4.;
                    app.rascunho.psychedelic = true;
                }
                "edicao" => {
                    app.abrir(Painel::Edicao);
                    app.inicio = "4,5".into();
                    app.fim = "21".into();
                }
                "ajustes" => app.abrir(Painel::Ajustes),
                _ => {}
            }
        }
        app
    }
    fn abrir(&mut self, tela: Painel) {
        self.modal = Some(tela);
        self.rascunho = self.opcoes;
        self.corte = self.edicao.clone();
        self.nova_pasta = self.pasta.clone();
        self.inicio = self
            .edicao
            .trim_start
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.fim = self
            .edicao
            .trim_end
            .map(|v| v.to_string())
            .unwrap_or_default();
    }
    fn aviso(&mut self, msg: impl Into<String>) {
        self.mensagem = msg.into();
        self.modal = Some(Painel::Erro);
    }
    fn sair_demo(&mut self) {
        if self.demo {
            self.itens.clear();
            self.demo = false;
            self.rodando = false;
            self.edicao = Default::default();
            self.opcoes = Default::default();
        }
    }
    fn arquivos(&mut self, arquivos: Vec<PathBuf>) {
        let mut ignorados = 0;
        for arq in arquivos {
            let tipo = detect_kind(&arq);
            if tipo == MediaKind::Unknown || !arq.is_file() {
                ignorados += 1;
                continue;
            }
            self.sair_demo();
            self.seq += 1;
            if tipo != MediaKind::Audio {
                let _ = self.mini.send((self.seq, arq.clone()));
            }
            self.itens.push(Item::novo(self.seq, arq));
            self.link = false;
        }
        if ignorados > 0 {
            self.aviso(format!("Não adicionei {ignorados} item(ns). Selecione arquivos de imagem, vídeo ou áudio disponíveis neste computador."));
        }
    }
    fn escolher(&mut self) {
        if let Some(arqs) = rfd::FileDialog::new().pick_files() {
            self.arquivos(arqs);
        }
    }
    fn analisar(&mut self, ctx: &Context) {
        if !link_valido(self.url.trim()) {
            self.aviso("Cole o endereço completo do vídeo, começando com https:// ou http://.");
            return;
        }
        let Some(yt) = find_ytdlp() else {
            self.aviso(
                "Não encontrei o yt-dlp. Instale o motor ou escolha a pasta dele em Configurações.",
            );
            return;
        };
        let url = self.url.trim().to_owned();
        let ctx = ctx.clone();
        let tx = self.tx.clone();
        self.consultando = true;
        std::thread::spawn(move || {
            let res = fetch_preview(&yt, &url);
            let _ = tx.send(Evento::Previa(url, res));
            ctx.request_repaint();
        });
    }
    fn baixar(&mut self) {
        if let Some(pre) = self.previa.take() {
            self.sair_demo();
            self.seq += 1;
            let mut item = Item::novo(self.seq, PathBuf::new());
            item.link = Some(self.url.trim().to_owned());
            item.nome = pre.title.clone();
            item.tipo = if self.mp3 {
                MediaKind::Audio
            } else {
                MediaKind::Video
            };
            item.detalhes = format!("Link   •   {}", pre.duration_label());
            item.formato = if self.mp3 { "mp3" } else { "mp4" }.into();
            self.itens.push(item);
            self.url.clear();
            self.link = false;
            if self
                .itens
                .iter()
                .filter(|i| i.estado == Estado::Espera)
                .count()
                == 1
            {
                self.rodando = true;
            }
        }
    }
    fn eventos(&mut self, ctx: &Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Evento::Previa(url, res) => {
                    self.consultando = false;
                    if self.url.trim() == url {
                        match res {
                            Ok(info) => self.previa = Some(info),
                            Err(e) => self.aviso(format!(
                                "Verifique se o link é público e tente de novo.\n\n{e}"
                            )),
                        }
                    }
                }
                Evento::Avanco(id, p) => {
                    if let Some(item) = self.itens.iter_mut().find(|i| i.id == id) {
                        item.pct = p;
                    }
                }
                Evento::Final(id, estado) => {
                    if let Some(item) = self.itens.iter_mut().find(|i| i.id == id) {
                        item.estado = estado;
                    }
                }
                Evento::Atualizou(res) => {
                    self.atualizando = false;
                    match res {
                        Ok(msg) => self.aviso(format!("yt-dlp atualizado.\n\n{msg}")),
                        Err(e) => {
                            self.aviso(format!("Não foi possível atualizar o yt-dlp.\n\n{e}"))
                        }
                    }
                }
                Evento::Mini(id, img) => {
                    if let Some(item) = self.itens.iter_mut().find(|i| i.id == id) {
                        item.mini = Some(ctx.load_texture(
                            format!("mini{id}"),
                            img,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }
        if self.demo && self.rodando {
            let dt = ctx.input(|i| i.stable_dt);
            if let Some(i) = self.itens.iter_mut().find(|i| i.estado == Estado::Rodando) {
                i.pct += dt * 0.13;
                if i.pct >= 1.0 {
                    i.estado = Estado::Pronto(PathBuf::new());
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        if self.itens.iter().any(|i| i.estado == Estado::Rodando) {
            return;
        }
        if self.saindo {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if !self.rodando {
            return;
        }
        let Some(i) = self.itens.iter_mut().find(|i| i.estado == Estado::Espera) else {
            self.rodando = false;
            return;
        };
        i.estado = Estado::Rodando;
        i.pct = 0.;
        if !self.demo {
            self.parar = Arc::new(AtomicBool::new(false));
            let editar = self.edicao.is_active() && i.tipo == MediaKind::Video && i.link.is_none();
            if editar {
                i.formato = "mp4".to_string();
            }
            let tarefa = Tarefa {
                id: i.id,
                entrada: i.caminho.clone(),
                link: i.link.clone(),
                pasta: self.pasta.clone(),
                formato: if editar {
                    "mp4".into()
                } else {
                    i.formato.clone()
                },
                opcoes: self.opcoes,
                corte: editar.then(|| self.edicao.clone()),
            };
            tarefa.iniciar(ctx.clone(), self.tx.clone(), self.parar.clone());
        }
    }
    fn cancelar(&mut self, geral: bool) {
        if geral {
            self.rodando = false;
        }
        if self.demo {
            if let Some(item) = self.itens.iter_mut().find(|i| i.estado == Estado::Rodando) {
                item.estado = Estado::Cancelado;
            }
        } else {
            self.parar.store(true, Ordering::Relaxed);
        }
    }
    fn persistir(&mut self) {
        if self.demo || self.captura.is_some() {
            return;
        }
        let atual = Settings {
            out_dir: display_output_dir(&self.pasta.to_string_lossy()),
            quality: self.opcoes.quality,
            audio_only: self.mp3,
            strip_metadata: self.opcoes.strip_metadata,
            motores_dir: pasta_motores()
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        if atual != self.salvo {
            save_settings(&atual);
            self.salvo = atual;
        }
    }
    fn atualizar_ytdlp(&mut self, ctx: &Context) {
        if self.atualizando {
            return;
        }
        let Some(yt) = find_ytdlp() else {
            self.aviso("Não encontrei o yt-dlp para atualizar.");
            return;
        };
        self.atualizando = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Evento::Atualizou(update_ytdlp(&yt)));
            ctx.request_repaint();
        });
    }
    fn capturar(&mut self, ctx: &Context) {
        let Some(destino) = &self.captura else { return };
        self.quadros += 1;
        ctx.request_repaint();
        if self.quadros == 18 {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
        }
        if let Some(img) = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let Event::Screenshot { image, .. } = e {
                    Some(image.clone())
                } else {
                    None
                }
            })
        }) {
            arte::salvar(&img, destino).expect("gravar captura");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.quadros > 150 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
impl eframe::App for Studio {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.eventos(ctx);
        self.persistir();
        let ocupada = self.itens.iter().any(|i| i.estado == Estado::Rodando);
        if ctx.input(|i| i.viewport().close_requested()) && ocupada && !self.demo {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.saindo = true;
            self.cancelar(true);
        }
        if self.modal.is_none() {
            let drop = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>()
            });
            if !drop.is_empty() {
                self.arquivos(drop);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
                self.escolher();
            }
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(FUNDO))
            .show(ctx, |ui| self.principal(ui));
        self.paineis(ctx);
        self.capturar(ctx);
    }
}
fn main() -> eframe::Result {
    let args = std::env::args_os().collect::<Vec<_>>();
    let ler = |s: &str| {
        args.iter()
            .position(|a| a == s)
            .and_then(|i| args.get(i + 1))
    };
    let captura = ler("--captura").map(PathBuf::from);
    let modo = ler("--tela")
        .and_then(|s| s.to_str())
        .unwrap_or(if args.iter().any(|s| s == "--demo") {
            "demo"
        } else {
            "vazia"
        })
        .to_owned();
    if let Some(dest) = ler("--icones") {
        for n in [16, 32, 64, 256] {
            arte::salvar(
                &arte::marca(n),
                &PathBuf::from(dest).join(format!("vertcraft-{n}.png")),
            )
            .unwrap();
        }
        return Ok(());
    }
    let pequena = args.iter().any(|a| a == "--compacta");
    let tam = if pequena { [900., 600.] } else { [1120., 780.] };
    let icone = IconData {
        rgba: arte::bytes(&arte::marca(128)),
        width: 128,
        height: 128,
    };
    let viewport = ViewportBuilder::default()
        .with_inner_size(tam)
        .with_min_inner_size([900., 600.])
        .with_icon(icone)
        .with_active(captura.is_none())
        .with_decorations(captura.is_none());
    eframe::run_native(
        "VertCraft",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(Studio::novo(&cc.egui_ctx, &modo, captura)))),
    )
}

#[cfg(test)]
mod testes_ui {
    use super::*;
    fn frame(app: &mut Studio, ctx: &Context, eventos: Vec<Event>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            events: eventos,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE.fill(FUNDO))
                .show(ctx, |ui| app.principal(ui));
            app.paineis(ctx);
        });
    }
    fn clicar(app: &mut Studio, ctx: &Context, x: f32, y: f32) {
        let pos = pos2(x, y);
        for pressed in [true, false] {
            frame(
                app,
                ctx,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    }
    #[test]
    fn abas_modal_e_cancelamento_em_900() {
        let c = Context::default();
        let mut app = Studio::novo(&c, "demo", None);
        frame(&mut app, &c, vec![]);
        frame(&mut app, &c, vec![]);
        clicar(&mut app, &c, 516., 33.);
        assert!(app.link);
        clicar(&mut app, &c, 375., 33.);
        assert!(!app.link);
        clicar(&mut app, &c, 842., 319.);
        assert_eq!(app.itens[0].estado, Estado::Cancelado);
        clicar(&mut app, &c, 516., 251.);
        assert_eq!(app.modal, Some(Painel::Efeitos));
    }
    #[test]
    fn entrada_real_descarta_exemplos_e_limpar_preserva_pendentes() {
        let c = Context::default();
        let mut app = Studio::novo(&c, "demo", None);
        frame(&mut app, &c, vec![]);
        frame(&mut app, &c, vec![]);
        clicar(&mut app, &c, 819., 251.);
        assert_eq!(app.itens.len(), 2);
        let pasta = tempfile::tempdir().unwrap();
        let arq = pasta.path().join("música ambiente.mp3");
        std::fs::write(&arq, b"teste").unwrap();
        app.arquivos(vec![arq]);
        assert!(!app.demo);
        assert_eq!(app.itens.len(), 1);
        assert_eq!(app.itens[0].estado, Estado::Espera);
        assert!(!app.rodando);
    }
}
