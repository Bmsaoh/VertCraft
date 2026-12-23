#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod ambiente;
mod arte;
mod audio;
mod editor;
mod fila;
mod grafico;
mod interface;
mod paineis;
mod previa;
mod resumo;
mod tema;
mod widgets;
use eframe::egui::*;
use fila::*;
use resumo::Pedido;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};
use tema::*;
use vertcraft::receitas::ReceitaPronta;
use vertcraft::trecho::{self, Trecho};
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
    Previa(u64),
    Trecho,
    Editor(u64),
    Atualizacao,
}

/// Fim que já vem marcado: 30 segundos, ou metade de um vídeo curto.
fn fim_sugerido(duracao: f64) -> f64 {
    if duracao > 60.0 {
        30.0
    } else {
        duracao / 2.0
    }
}

/// Campos do painel "Apenas trecho".
#[derive(Default)]
struct EscolhaTrecho {
    url: String,
    inicio: String,
    fim: String,
    /// O fim já foi mexido: não sugerir outro por cima.
    tocado: bool,
    /// `--tela trecho`: abre este painel assim que o link for analisado.
    logo: bool,
    /// `None` enquanto a fonte é consultada.
    fonte: Option<Result<trecho::Fonte, String>>,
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
    /// Preencher início e fim quando a duração do vídeo chegar.
    preencher_corte: bool,
    nova_pasta: PathBuf,
    link: bool,
    url: String,
    mp3: bool,
    previa: Option<DownloadPreview>,
    consultando: bool,
    /// Um link acabou de ser colado: consulta o título e a duração sem
    /// esperar outro clique. Baixar continua sendo decisão da pessoa.
    analisar_colado: bool,
    /// Trecho sendo escolhido para o link analisado.
    trecho: EscolhaTrecho,
    rodando: bool,
    /// Itens que a execução atual pode rodar; vazio = a fila toda.
    so: Vec<u64>,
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
    /// O que está no disco; `salvo` já traz as chaves mexidas na tela.
    gravado: Settings,
    atualizando: bool,
    captura: Option<PathBuf>,
    quadros: usize,
    captura_disparada: bool,
    saindo: bool,
    reprodutor: Option<previa::Previa>,
    editor: Option<editor::Editor>,
    atualizacao: Option<atualizacao::ReleaseInfo>,
    baixando_update: Option<f32>,
    update_cancel: Arc<AtomicBool>,
    /// Som da prévia do tom: o trecho e a saída que o toca.
    pitch: Option<(Arc<audio::Trecho>, audio::SaidaAudio)>,
    pitch_pedido: u64,
    /// Seletor de arquivos pedido neste quadro e ainda não aberto.
    escolher: Option<Alvo>,
    escolhendo: bool,
    pitch_auto: bool,
    pitch_ultimo: Option<(std::time::Instant, f64, f64)>,
}
impl Studio {
    #[allow(dead_code)]
    fn novo(ctx: &Context, modo: &str, captura: Option<PathBuf>) -> Self {
        Self::novo_com_arquivos(ctx, modo, captura, Vec::new())
    }
    fn novo_com_arquivos(
        ctx: &Context,
        modo: &str,
        captura: Option<PathBuf>,
        arquivos: Vec<PathBuf>,
    ) -> Self {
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
            preencher_corte: false,
            nova_pasta: expand_output_dir(&settings.out_dir),
            link: modo == "link",
            url: String::new(),
            // Padrão é Vídeo: a escolha Áudio vale só para a sessão e
            // nunca é restaurada ao abrir (campo antigo fica por
            // compatibilidade de leitura da configuração).
            mp3: false,
            previa: None,
            consultando: false,
            analisar_colado: false,
            trecho: Default::default(),
            rodando: false,
            so: Vec::new(),
            parar: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
            mini,
            modal: None,
            mensagem: String::new(),
            logo: ctx.load_texture("VertCraft", arte::marca(128), TextureOptions::LINEAR),
            paisagem: arte::vale(ctx, 0),
            demo: matches!(modo, "demo" | "efeitos" | "edicao" | "ajustes" | "pronta"),
            gravado: settings.clone(),
            salvo: settings,
            atualizando: false,
            captura,
            quadros: 0,
            captura_disparada: false,
            saindo: false,
            reprodutor: None,
            editor: None,
            atualizacao: None,
            baixando_update: None,
            update_cancel: Arc::new(AtomicBool::new(false)),
            pitch: None,
            pitch_pedido: 0,
            escolher: None,
            escolhendo: false,
            pitch_auto: false,
            pitch_ultimo: None,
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
        // Arquivos passados na linha de comando ("abrir com") entram
        // direto na fila.
        if !arquivos.is_empty() {
            app.arquivos(arquivos);
        }
        // Prova visual da prévia tocando: --tela previa <arquivo>
        // abre o reprodutor direto (usado com --captura).
        if modo == "previa" {
            if let Some(id) = app.itens.first().map(|i| i.id) {
                app.abrir_previa(ctx, id);
            }
        }
        if modo == "editor" {
            if let Some(id) = app.itens.first().map(|i| i.id) {
                app.abrir_editor(ctx, id);
            }
        }
        match (modo, app.itens.first().map(|i| i.id)) {
            ("formato", Some(id)) => app.abrir(Painel::Formato(id)),
            ("lote", Some(_)) => app.abrir(Painel::Lote),
            ("trecho", _) => app.trecho.logo = true,
            _ => {}
        }
        if app.salvo.verificar_atualizacoes && !app.demo && app.captura.is_none() {
            // Verificação silenciosa em thread: offline nunca atrapalha.
            let tx = app.tx.clone();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                if let Ok(release) = atualizacao::buscar_release() {
                    if atualizacao::versao_maior(&release.versao, atualizacao::VERSAO_ATUAL) {
                        let _ = tx.send(Evento::AtualizacaoDisponivel(release));
                        ctx2.request_repaint();
                    }
                }
            });
        }
        app
    }
    fn abrir_previa(&mut self, ctx: &Context, id: u64) {
        let Some(item) = self.itens.iter().find(|i| i.id == id) else {
            return;
        };
        let caminho = match &item.estado {
            Estado::Pronto(p) if p.is_file() => p.clone(),
            _ => item.caminho.clone(),
        };
        if caminho.as_os_str().is_empty() || !caminho.is_file() {
            self.aviso("Não achei o arquivo para a prévia. Ele pode ter sido movido ou apagado.");
            return;
        }
        self.fechar_previas();
        self.reprodutor = Some(previa::Previa::abrir(ctx, caminho, self.salvo.previa_leve));
        self.modal = Some(Painel::Previa(id));
    }
    fn abrir_editor(&mut self, ctx: &Context, id: u64) {
        let Some(item) = self.itens.iter().find(|i| i.id == id) else {
            return;
        };
        if item.tipo != MediaKind::Video || item.link.is_some() || !item.caminho.is_file() {
            self.aviso("O Editor rápido abre vídeos locais da fila.");
            return;
        }
        let caminho = item.caminho.clone();
        let edicao = self.edicao_de(item);
        self.fechar_previas();
        self.editor = Some(editor::Editor::abrir(
            ctx,
            id,
            caminho,
            self.salvo.previa_leve,
            edicao.as_ref(),
        ));
        self.modal = Some(Painel::Editor(id));
    }
    /// Edição que vale para o item: a própria vence a da fila.
    fn edicao_de(&self, item: &Item) -> Option<EditOptions> {
        if item.tipo != MediaKind::Video || item.link.is_some() {
            return None;
        }
        let edicao = item.edicao.as_ref().unwrap_or(&self.edicao);
        edicao.is_active().then(|| edicao.clone())
    }
    /// O que o item vai virar: a edição dele, os efeitos da fila e a
    /// receita pronta por cima. É o que a tela conta e a tarefa executa.
    fn pedido_de(&self, item: &Item) -> Pedido {
        self.pedido_com(item, self.edicao_de(item))
    }
    fn pedido_com(&self, item: &Item, mut edicao: Option<EditOptions>) -> Pedido {
        let formato = if edicao.is_some() && !item.escolheu {
            "mp4".to_string()
        } else {
            item.formato.clone()
        };
        let mut opcoes = self.opcoes;
        if let Some(receita) = item.pronta {
            opcoes = receita.opcoes(opcoes);
            if let Some(da_receita) = receita.edicao() {
                // A única receita que edita é "Sem som".
                let e = edicao.get_or_insert_default();
                e.mute |= da_receita.mute;
            }
        }
        Pedido {
            tipo: item.tipo,
            formato,
            edicao,
            opcoes,
        }
    }
    /// Fecha as prévias. O que foi feito no editor fica no vídeo.
    fn fechar_previas(&mut self) {
        self.reprodutor = None;
        self.pitch = None;
        self.pitch_pedido += 1;
        let Some(editor) = self.editor.take() else {
            return;
        };
        let nova = editor.edicao();
        let Some(k) = self.itens.iter().position(|i| i.id == editor.item_id) else {
            return;
        };
        if nova != self.edicao_de(&self.itens[k]) {
            self.itens[k].edicao = Some(nova.unwrap_or_default());
        }
    }
    /// Botão Exportar do editor: roda só este vídeo.
    fn exportar_do_editor(&mut self, id: u64) {
        self.fechar_previas();
        self.modal = None;
        let Some(item) = self.itens.iter_mut().find(|i| i.id == id) else {
            return;
        };
        if !item.escolheu {
            item.formato = "mp4".into();
        }
        item.estado = Estado::Espera;
        item.pct = 0.;
        if !self.rodando {
            self.so = vec![id];
            self.rodando = true;
        } else if !self.so.is_empty() && !self.so.contains(&id) {
            self.so.push(id);
        }
    }
    /// "Editar e repetir": carrega a receita guardada de volta nos
    /// painéis e devolve o item à fila. O resultado anterior fica
    /// intacto; rodar de novo gera arquivo novo com sufixo.
    fn reeditar(&mut self, id: u64) {
        let Some(item) = self.itens.iter_mut().find(|i| i.id == id) else {
            return;
        };
        let Some(receita) = item.receita.clone() else {
            self.aviso("Este item ainda não rodou, então não tem ajustes para repetir.");
            return;
        };
        if receita.link.is_none() && !item.caminho.is_file() {
            self.aviso("Não achei o arquivo original. Ele pode ter sido movido ou apagado.");
            return;
        }
        // A edição volta só para este vídeo; os outros da fila não mudam.
        if item.tipo == MediaKind::Video && item.link.is_none() {
            item.edicao = Some(receita.edicao.clone().unwrap_or_default());
        }
        self.opcoes = receita.opcoes;
        self.pasta = receita.pasta.clone();
        item.formato = receita.formato.clone();
        item.estado = Estado::Espera;
        item.pct = 0.;
        self.aviso("Ajustes carregados de volta. Usa o arquivo original com os mesmos ajustes. Nada é apagado. Mude o que quiser e rode a fila de novo.");
    }
    fn ouvir_pitch(&mut self, ctx: &Context) {
        let Some(item) = self
            .itens
            .iter()
            .find(|i| i.estado == Estado::Espera && i.link.is_none() && i.tipo != MediaKind::Image)
        else {
            self.aviso("Adicione um vídeo ou áudio em espera para ouvir a prévia do tom.");
            return;
        };
        let caminho = item.caminho.clone();
        if self.pitch.is_none() {
            let trecho = Arc::new(audio::Trecho::default());
            let saida = audio::SaidaAudio::abrir(trecho.clone(), 0.8);
            self.pitch = Some((trecho, saida));
        }
        if let Some((trecho, _)) = &self.pitch {
            trecho.tocar(&[]);
        }
        self.pitch_pedido += 1;
        let pedido = self.pitch_pedido;
        let Some(ffmpeg) = find_tool("ffmpeg") else {
            return;
        };
        let opcoes = self.rascunho;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let args = ffmpeg_previa_audio_args(&caminho, 0.0, 6.0, opcoes);
            let mut cmd = std::process::Command::new(ffmpeg);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            if let Ok(saida) = cmd.args(&args).stdin(std::process::Stdio::null()).output() {
                let amostras: Vec<i16> = saida
                    .stdout
                    .chunks_exact(2)
                    .map(|p| i16::from_le_bytes([p[0], p[1]]))
                    .collect();
                let _ = tx.send(Evento::AmostrasPitch(pedido, amostras));
                ctx.request_repaint();
            }
        });
    }
    fn aplicar_atualizacao(&mut self, ctx: &Context) {
        let Some(release) = self.atualizacao.clone() else {
            return;
        };
        if self.itens.iter().any(|i| i.estado == Estado::Rodando) {
            self.aviso("Termine a fila antes de atualizar. Nunca atualizo com tarefa rodando.");
            return;
        }
        let formato = atualizacao::detectar_formato();
        if !formato.pode_atualizar_sozinho() {
            self.aviso(if formato == atualizacao::FormatoInstalacao::Avulso {
                "Esta cópia é só o executável, sem o resto do pacote. Baixe a versão nova na página do projeto e troque o arquivo."
            } else {
                "Este formato atualiza pelo gerenciador de pacotes da sua distro. A versão nova já está publicada."
            });
            return;
        }
        self.baixando_update = Some(0.0);
        self.update_cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.update_cancel.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        let pasta = user_tools_dir().join("atualizacao");
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let ctx3 = ctx2.clone();
            let resultado =
                atualizacao::baixar_asset_conferido(&release, formato, &pasta, &cancel, move |p| {
                    let _ = tx2.send(Evento::ProgressoAtualizacao(p));
                    ctx3.request_repaint();
                });
            let _ = tx.send(Evento::AtualizacaoBaixada(resultado));
            ctx2.request_repaint();
        });
    }
    fn instalar_baixado(&mut self, ctx: &Context, arquivo: PathBuf) {
        let formato = atualizacao::detectar_formato();
        let resultado: Result<(), String> = (|| match formato {
            atualizacao::FormatoInstalacao::AppImage => {
                let atual = std::env::var_os("APPIMAGE")
                    .map(PathBuf::from)
                    .ok_or("Não achei o AppImage atual.")?;
                let novo = atualizacao::preparar_appimage_novo(&arquivo, &atual)?;
                std::process::Command::new(&novo)
                    .spawn()
                    .map_err(|e| format!("Não consegui relançar: {e}"))?;
                Ok(())
            }
            _ => {
                let exe = std::env::current_exe()
                    .map_err(|e| format!("Não achei o executável atual: {e}"))?;
                atualizacao::trocar_quando_fechar(&arquivo, &exe, std::process::id())
            }
        })();
        match resultado {
            Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Err(e) => self.aviso(format!("Não consegui atualizar. Nada foi alterado.\n\n{e}")),
        }
    }
    fn abrir(&mut self, tela: Painel) {
        self.modal = Some(tela);
        self.rascunho = self.opcoes;
        self.corte = self.edicao.clone();
        self.nova_pasta = self.pasta.clone();
        self.inicio = self
            .edicao
            .trim_start
            .map(|v| format!("{v:.2}").replace('.', ","))
            .unwrap_or_default();
        self.fim = self
            .edicao
            .trim_end
            .map(|v| format!("{v:.2}").replace('.', ","))
            .unwrap_or_default();
        // Sem corte salvo, os campos nascem de 0,0 até a duração total,
        // assim que a prévia souber qual é.
        self.preencher_corte = tela == Painel::Edicao
            && self.edicao.trim_start.is_none()
            && self.edicao.trim_end.is_none();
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
    /// Abre o seletor pedido no quadro, preso à janela do programa para
    /// não se esconder atrás dela.
    fn abrir_seletor(&mut self, ctx: &Context, janela: &eframe::Frame) {
        let Some(alvo) = self.escolher.take() else {
            return;
        };
        if !self.escolhendo {
            self.escolhendo = true;
            let dialogo = rfd::FileDialog::new().set_parent(janela);
            escolher_arquivos(dialogo, alvo, ctx.clone(), self.tx.clone());
        }
    }
    fn receber_escolha(&mut self, alvo: Alvo, escolha: Escolha) {
        let caminhos = match escolha {
            Escolha::Caminhos(c) => c,
            Escolha::Desistiu => return,
            Escolha::SemSeletor => {
                self.fechar_previas();
                self.aviso(
                    "O sistema não abriu o seletor de arquivos.\n\nInstale o xdg-desktop-portal \
                     com o módulo do seu ambiente (gtk, kde, gnome, hyprland), ou o zenity. \
                     Enquanto isso, copie os arquivos no gerenciador e cole aqui com Ctrl+V.",
                );
                return;
            }
        };
        let Some(primeiro) = caminhos.first().cloned() else {
            return;
        };
        match alvo {
            Alvo::Fila => self.arquivos(caminhos),
            Alvo::PastaSaida => {
                self.nova_pasta = primeiro.clone();
                // Fora das Configurações a escolha vale na hora.
                if self.modal != Some(Painel::Ajustes) {
                    self.pasta = primeiro;
                }
            }
            Alvo::Motores => selecionar_motores(Some(primeiro)),
            Alvo::Trilha => {
                self.corte.replace_audio = Some(primeiro);
                self.corte.audio_volume = 1.;
                self.corte.audio_offset_secs = 0.;
                self.corte.keep_original_quiet = false;
            }
        }
    }
    /// Ctrl+V na tela principal: arquivos copiados entram na fila e um
    /// link vai para a aba de download.
    fn colar(&mut self, texto: &str) {
        let texto = texto.trim();
        if link_valido(texto) {
            self.link = true;
            self.url = texto.to_owned();
            self.previa = None;
            self.analisar_colado = true;
            return;
        }
        let caminhos: Vec<PathBuf> = texto.lines().filter_map(caminho_colado).collect();
        if !caminhos.is_empty() {
            self.arquivos(caminhos);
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
    /// Abre a escolha do trecho e consulta a fonte em segundo plano.
    fn abrir_trecho(&mut self, ctx: &Context) {
        let Some(info) = &self.previa else { return };
        let url = self.url.trim().to_owned();
        self.modal = Some(Painel::Trecho);
        if self.trecho.url == url && !matches!(self.trecho.fonte, Some(Err(_))) {
            return; // Reaberto: os tempos escolhidos continuam aqui.
        }
        let fim = info.duration_secs.map(fim_sugerido);
        self.trecho = EscolhaTrecho {
            url: url.clone(),
            inicio: "0,0".into(),
            fim: fim.map(paineis::segundos_br).unwrap_or_default(),
            tocado: false,
            logo: false,
            fonte: None,
        };
        let Some(yt) = find_ytdlp() else {
            self.trecho.fonte = Some(Err("Não encontrei o yt-dlp.".into()));
            return;
        };
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let fonte = trecho::sondar_fonte(&yt, &url);
            let _ = tx.send(Evento::Fonte(url, fonte));
            ctx.request_repaint();
        });
    }
    /// Leva o arquivo baixado para a fila e abre direto o que foi pedido.
    fn usar_baixado(&mut self, ctx: &Context, id: u64, editar: bool) {
        let Some(Estado::Pronto(arq)) = self.itens.iter().find(|i| i.id == id).map(|i| &i.estado)
        else {
            return;
        };
        let arq = arq.clone();
        if !arq.is_file() {
            self.aviso("Não achei o arquivo baixado. Ele pode ter sido movido ou apagado.");
            return;
        }
        let espera = |i: &&Item| i.estado == Estado::Espera && i.caminho == arq;
        if self.itens.iter().find(espera).is_none() {
            self.arquivos(vec![arq.clone()]);
        }
        let Some(novo) = self.itens.iter().find(espera).map(|i| i.id) else {
            return;
        };
        if editar {
            self.abrir_editor(ctx, novo);
        } else {
            self.abrir(Painel::Formato(novo));
        }
    }
    fn baixar(&mut self, trecho: Option<Trecho>) {
        if let Some(pre) = self.previa.take() {
            self.trecho = Default::default();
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
            item.trecho = trecho;
            item.detalhes = match trecho {
                Some(t) => format!(
                    "Trecho   •   {} a {}",
                    previa::relogio_fino(t.inicio()),
                    previa::relogio_fino(t.fim())
                ),
                None => format!("Link   •   {}", pre.duration_label()),
            };
            item.formato = if self.mp3 { "mp3" } else { "mp4" }.into();
            // Com uma exportação do editor rodando, o download vai depois.
            if self.rodando && !self.so.is_empty() {
                self.so.push(item.id);
            }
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
                Evento::Fonte(url, res) => {
                    if self.trecho.url == url {
                        self.trecho.fonte = Some(res);
                    }
                }
                Evento::Previa(url, res) => {
                    self.consultando = false;
                    if self.url.trim() == url {
                        match res {
                            Ok(info) => {
                                self.previa = Some(info);
                                if self.trecho.logo {
                                    self.abrir_trecho(ctx);
                                }
                            }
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
                        if let Estado::Pronto(saida) = &estado {
                            item.medir_resultado(saida);
                        }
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
                Evento::AtualizacaoDisponivel(release) => {
                    self.atualizacao = Some(release);
                }
                Evento::ProgressoAtualizacao(p) => {
                    self.baixando_update = Some(p);
                }
                Evento::AtualizacaoBaixada(resultado) => {
                    self.baixando_update = None;
                    match resultado {
                        Ok(arquivo) => self.instalar_baixado(ctx, arquivo),
                        Err(e) => {
                            self.aviso(format!("Não consegui atualizar. Nada foi alterado.\n\n{e}"))
                        }
                    }
                }
                Evento::AmostrasPitch(pedido, amostras) => {
                    if let Some((trecho, _)) = &self.pitch {
                        if pedido == self.pitch_pedido {
                            trecho.tocar(&amostras);
                        }
                    }
                }
                Evento::Escolha(alvo, escolha) => {
                    self.escolhendo = false;
                    self.receber_escolha(alvo, escolha);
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
        let aberto = match self.modal {
            Some(Painel::Formato(id)) => Some(id),
            _ => self.editor.as_ref().map(|e| e.item_id),
        };
        let pode = |i: &Item| {
            i.estado == Estado::Espera && (self.so.is_empty() || self.so.contains(&i.id))
        };
        let Some(k) = self
            .itens
            .iter()
            .position(|i| pode(i) && Some(i.id) != aberto)
        else {
            // O arquivo com o editor ou as opções abertas espera a escolha.
            if !self.itens.iter().any(pode) {
                self.rodando = false;
                self.so.clear();
            }
            return;
        };
        let edicao = self.edicao_de(&self.itens[k]);
        let pedido = self.pedido_de(&self.itens[k]);
        let i = &mut self.itens[k];
        i.estado = Estado::Rodando;
        i.pct = 0.;
        if !self.demo {
            self.parar = Arc::new(AtomicBool::new(false));
            i.formato = pedido.formato;
            i.alvo = pedido.opcoes.target_size_mb.filter(|_| i.link.is_none());
            i.receita = Some(Receita {
                formato: i.formato.clone(),
                opcoes: self.opcoes,
                edicao,
                pasta: self.pasta.clone(),
                link: i.link.clone(),
                trecho: i.trecho,
            });
            let tarefa = Tarefa {
                id: i.id,
                entrada: i.caminho.clone(),
                link: i.link.clone(),
                trecho: i.trecho,
                pasta: self.pasta.clone(),
                formato: i.formato.clone(),
                opcoes: pedido.opcoes,
                corte: pedido.edicao,
            };
            tarefa.iniciar(ctx.clone(), self.tx.clone(), self.parar.clone());
        }
    }
    fn cancelar(&mut self, geral: bool) {
        if geral {
            self.rodando = false;
            self.so.clear();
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
            audio_only: false,
            strip_metadata: self.opcoes.strip_metadata,
            motores_dir: pasta_motores()
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default(),
            verificar_atualizacoes: self.salvo.verificar_atualizacoes,
            previa_leve: self.salvo.previa_leve,
        };
        if atual != self.gravado {
            save_settings(&atual);
            self.gravado = atual.clone();
            self.salvo = atual;
        }
    }
    fn atualizar_ytdlp(&mut self, ctx: &Context) {
        if self.atualizando {
            return;
        }
        let yt = find_ytdlp();
        self.atualizando = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Evento::Atualizou(update_ytdlp(yt.as_deref())));
            ctx.request_repaint();
        });
    }
    fn capturar(&mut self, ctx: &Context) {
        let Some(destino) = &self.captura else { return };
        self.quadros += 1;
        ctx.request_repaint();
        // Quadros até capturar (padrão 18), ou tempo de parede via
        // VERTCRAFT_CAPTURA_MS (prova da prévia em ~2 s/~5 s).
        let alvo: usize = std::env::var("VERTCRAFT_CAPTURA_QUADROS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(18);
        let ms: Option<u64> = std::env::var("VERTCRAFT_CAPTURA_MS")
            .ok()
            .and_then(|v| v.parse().ok());
        let disparar = match ms {
            Some(ms) => {
                use std::sync::OnceLock;
                static INICIO: OnceLock<std::time::Instant> = OnceLock::new();
                INICIO
                    .get_or_init(std::time::Instant::now)
                    .elapsed()
                    .as_millis() as u64
                    >= ms
                    && self.quadros > 5
            }
            None => self.quadros == alvo,
        };
        if disparar && !self.captura_disparada {
            self.captura_disparada = true;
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
        if ms.is_none() && self.quadros > alvo + 300 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
impl eframe::App for Studio {
    fn update(&mut self, ctx: &Context, janela: &mut eframe::Frame) {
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
                self.escolher = Some(Alvo::Fila);
            }
            if ctx.memory(|m| m.focused().is_none()) {
                let colado = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        Event::Paste(texto) => Some(texto.clone()),
                        _ => None,
                    })
                });
                if let Some(texto) = colado {
                    self.colar(&texto);
                }
            }
            if std::mem::take(&mut self.analisar_colado) && !self.consultando {
                self.analisar(ctx);
            }
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(FUNDO))
            .show(ctx, |ui| self.principal(ui));
        self.paineis(ctx);
        self.abrir_seletor(ctx, janela);
        self.capturar(ctx);
    }
}
/// Caminho escrito por um gerenciador de arquivos: `file://` com
/// espaços e acentos codificados, ou o caminho entre aspas.
fn caminho_colado(linha: &str) -> Option<PathBuf> {
    let linha = linha.trim().trim_matches(|c| c == '"' || c == '\'');
    let caminho = match linha.strip_prefix("file://") {
        Some(resto) => {
            // `file:///casa` no Linux, `file:///C:/pasta` no Windows.
            let resto = &resto[resto.find('/')?..];
            let limpo = decodificar(resto)?;
            let limpo = if cfg!(windows) {
                limpo.trim_start_matches('/').to_owned()
            } else {
                limpo
            };
            PathBuf::from(limpo)
        }
        None => PathBuf::from(linha),
    };
    (caminho.is_absolute() && caminho.is_file()).then_some(caminho)
}
/// Desfaz a codificação `%C3%A3` de um endereço.
fn decodificar(s: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut resto = s.as_bytes();
    while let [b, cauda @ ..] = resto {
        if *b == b'%' {
            let hex = std::str::from_utf8(cauda.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            resto = &cauda[2..];
        } else {
            bytes.push(*b);
            resto = cauda;
        }
    }
    String::from_utf8(bytes).ok()
}
fn main() -> std::process::ExitCode {
    ambiente::preparar();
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
        return std::process::ExitCode::SUCCESS;
    }
    // Caminhos posicionais existentes viram itens da fila.
    let arquivos: Vec<PathBuf> = args
        .iter()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.is_file() && Some(p) != captura.as_ref())
        .collect();
    // Um link na linha de comando entra como se tivesse sido colado:
    // mostra o título e espera a pessoa escolher.
    let link = args
        .iter()
        .skip(1)
        .filter_map(|a| a.to_str())
        .find(|a| link_valido(a))
        .map(str::to_owned);
    let pequena = args.iter().any(|a| a == "--compacta");
    let tam = if pequena { [900., 600.] } else { [1120., 780.] };
    let icone = IconData {
        rgba: arte::bytes(&arte::marca(128)),
        width: 128,
        height: 128,
    };
    let viewport = ViewportBuilder::default()
        // O mesmo nome do vertcraft.desktop: é por ele que o Wayland acha
        // o ícone da janela.
        .with_app_id("vertcraft")
        .with_inner_size(tam)
        .with_min_inner_size([900., 600.])
        .with_icon(icone)
        .with_active(captura.is_none())
        .with_decorations(captura.is_none());
    let opcoes = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    ambiente::rodar(move || {
        eframe::run_native(
            "VertCraft",
            opcoes,
            Box::new(move |cc| {
                ambiente::janela_aberta();
                let mut app = Studio::novo_com_arquivos(&cc.egui_ctx, &modo, captura, arquivos);
                if let Some(link) = link {
                    app.colar(&link);
                }
                Ok(Box::new(app))
            }),
        )
    })
}

#[cfg(test)]
#[path = "../tests/apoio/mod.rs"]
mod apoio;
#[cfg(test)]
mod testes_link;
#[cfg(test)]
mod testes_paridade;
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
    fn seletor_download_abre_em_video_e_alterna_nos_segmentos() {
        let c = Context::default();
        let mut app = Studio::novo(&c, "link", None);
        frame(&mut app, &c, vec![]);
        frame(&mut app, &c, vec![]);
        assert!(app.link);
        assert!(!app.mp3, "download abre em Vídeo por padrão");
        // Segmentos em 900x600: Vídeo ~517, Áudio ~615, centro y=148.
        clicar(&mut app, &c, 615., 148.);
        assert!(app.mp3, "segmento Áudio seleciona MP3");
        clicar(&mut app, &c, 517., 148.);
        assert!(!app.mp3, "segmento Vídeo volta para MP4");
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
    /// App com vídeos de mentira em disco, sem tocar em ffmpeg.
    fn com_videos(c: &Context, pasta: &std::path::Path, nomes: &[&str]) -> Studio {
        let mut app = Studio::novo(c, "vazia", Some(pasta.join("captura.png")));
        let caminhos = nomes.iter().map(|nome| {
            let arq = pasta.join(nome);
            std::fs::write(&arq, b"teste").unwrap();
            arq
        });
        let caminhos = caminhos.collect();
        app.arquivos(caminhos);
        app
    }
    fn corte(fim: f64) -> EditOptions {
        EditOptions {
            trim_end: Some(fim),
            ..Default::default()
        }
    }
    #[test]
    fn edicao_do_editor_vale_so_para_o_video_dela() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4", "b.mp4"]);
        app.itens[0].edicao = Some(corte(3.));
        assert_eq!(app.edicao_de(&app.itens[0]), Some(corte(3.)));
        assert_eq!(app.edicao_de(&app.itens[1]), None);
        // A Edição rápida alcança quem não tem edição própria.
        app.edicao = corte(9.);
        assert_eq!(app.edicao_de(&app.itens[0]), Some(corte(3.)));
        assert_eq!(app.edicao_de(&app.itens[1]), Some(corte(9.)));
        // Edição própria vazia deixa o vídeo de fora.
        app.itens[1].edicao = Some(Default::default());
        assert_eq!(app.edicao_de(&app.itens[1]), None);
    }
    #[test]
    fn exportar_do_editor_roda_so_aquele_video() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4", "b.mp4", "c.mp4"]);
        let id = app.itens[1].id;
        app.pasta = pasta.path().join("saida");
        app.exportar_do_editor(id);
        for _ in 0..600 {
            app.eventos(&c);
            if !app.rodando {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!app.rodando && app.so.is_empty());
        assert!(matches!(app.itens[1].estado, Estado::Falhou(_)));
        assert_eq!(app.itens[0].estado, Estado::Espera);
        assert_eq!(app.itens[2].estado, Estado::Espera);
    }
    #[test]
    fn colar_aceita_link_e_arquivos_com_espaco_e_acento() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["férias na praia.mp4"]);
        let caminho = app.itens[0].caminho.clone();
        app.itens.clear();
        let codificado: String = caminho
            .to_string_lossy()
            .replace('\\', "/")
            .bytes()
            .map(|b| match b {
                b' ' | 128.. => format!("%{b:02X}"),
                _ => (b as char).to_string(),
            })
            .collect();
        let barra = if cfg!(windows) { "/" } else { "" };
        app.colar(&format!("file://{barra}{codificado}\n"));
        assert_eq!(app.itens.len(), 1);
        assert_eq!(app.itens[0].nome, "férias na praia.mp4");
        assert!(!app.link);
        app.colar("https://example.org/filme");
        assert!(app.link);
        assert_eq!(app.url, "https://example.org/filme");
        assert!(!app.mp3, "colar um link continua em Vídeo");
    }
    #[test]
    fn reeditar_nao_deixa_o_download_em_mp3() {
        let c = Context::default();
        let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
        let mut item = Item::novo(1, PathBuf::new());
        item.link = Some("https://example.org/musica".into());
        item.estado = Estado::Cancelado;
        item.receita = Some(Receita {
            formato: "mp3".into(),
            opcoes: Default::default(),
            edicao: None,
            pasta: PathBuf::from("saida"),
            link: item.link.clone(),
            trecho: None,
        });
        app.itens.push(item);
        app.reeditar(1);
        assert_eq!(app.itens[0].estado, Estado::Espera);
        assert_eq!(app.itens[0].formato, "mp3");
        assert!(!app.mp3, "o próximo link abre em Vídeo");
    }
    /// Receita de um arquivo não mexe nos outros nem nos efeitos da fila.
    #[test]
    fn receita_pronta_vale_so_para_o_arquivo() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4", "b.mp4"]);
        app.opcoes.speed = 1.25;
        app.itens[0].pronta = Some(ReceitaPronta::Ate(10));
        let opcoes = |app: &Studio, k: usize| app.pedido_de(&app.itens[k]).opcoes;
        let (a, b) = (opcoes(&app, 0), opcoes(&app, 1));
        assert_eq!((a.target_size_mb, a.speed), (Some(10.), 1.25));
        assert_eq!(b, app.opcoes);
        // Com edição, a receita e os efeitos continuam valendo.
        app.itens[0].edicao = Some(corte(3.));
        let p = app.pedido_de(&app.itens[0]);
        assert_eq!((p.opcoes, p.edicao), (a, Some(corte(3.))));
    }
    /// Vídeo editado sai em MP4 até a pessoa escolher outro formato, e a
    /// receita soma com a edição em vez de sumir.
    #[test]
    fn video_editado_aceita_formato_e_receita() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4"]);
        assert_eq!(app.pedido_de(&app.itens[0]).formato, "webm");
        app.itens[0].edicao = Some(corte(3.));
        assert_eq!(app.pedido_de(&app.itens[0]).formato, "mp4");
        app.itens[0].usar_receita(ReceitaPronta::SemSom);
        let p = app.pedido_de(&app.itens[0]);
        let edicao = p.edicao.clone().unwrap();
        assert_eq!((edicao.trim_end, edicao.mute), (Some(3.), true));
        assert_eq!(p.resumo().lista(), "Corte até 0:03,0, Sem som");

        // Pelo botão da linha, com a edição no lugar.
        frame(&mut app, &c, vec![]);
        frame(&mut app, &c, vec![]);
        clicar(&mut app, &c, 510., 316.);
        assert_eq!(app.modal, Some(Painel::Formato(app.itens[0].id)));
        app.modal = None;
        app.itens[0].formato = "gif".into();
        app.itens[0].pronta = None;
        assert_eq!(app.pedido_de(&app.itens[0]).formato, "gif");
    }
    /// O caminho inteiro, com o motor de verdade: gráfico no editor,
    /// efeitos e limite na fila, uma exportação só.
    #[test]
    fn exportar_do_editor_leva_efeitos_limite_e_formato() {
        let Some(ffmpeg) = find_tool("ffmpeg") else {
            return;
        };
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4", "b.mp4"]);
        let ok = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .args(["testsrc2=s=320x240:r=30:d=4", "-f", "lavfi", "-i"])
            .args(["sine=d=4", "-preset", "ultrafast"])
            .arg(&app.itens[0].caminho)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        app.pasta = pasta.path().join("saida");
        app.opcoes.shitpost = 100;
        app.opcoes.psychedelic = true;
        app.opcoes.target_size_mb = Some(10.);
        let ponto = |tempo| PontoCurva {
            tempo,
            velocidade: 2.,
        };
        app.itens[0].edicao = Some(EditOptions {
            curva: Some(Curva {
                pontos: vec![ponto(0.), ponto(4.)],
                pitch_acompanha: true,
            }),
            ..Default::default()
        });
        let id = app.itens[0].id;
        for formato in ["mp4", "mkv"] {
            if formato != "mp4" {
                app.reeditar(id);
                app.itens[0].formato = formato.into();
                app.itens[0].escolheu = true;
            }
            let prometido = app.pedido_de(&app.itens[0]).resumo();
            assert_eq!(prometido.titulo(), "Edição + efeitos + até 10 MB");
            app.exportar_do_editor(id);
            for _ in 0..1500 {
                app.eventos(&c);
                if !app.rodando {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let Estado::Pronto(saida) = &app.itens[0].estado else {
                panic!("{:?}", app.itens[0].estado);
            };
            assert_eq!(saida.extension().unwrap(), formato);
            let s = probe_streams(saida).unwrap();
            // 140 px de largura é o SHITPOST; 2 s é o gráfico.
            assert_eq!(s.largura, 140);
            assert!((s.duracao.unwrap() - 2.).abs() < 0.15, "{:?}", s.duracao);
        }
        assert_eq!(app.itens[1].estado, Estado::Espera);
    }
    /// Dois cliques: a saída do item e o cartão.
    #[test]
    fn cartao_escolhe_a_receita_com_dois_cliques() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4", "b.mp4"]);
        app.itens[0].bytes = 40_000_000;
        frame(&mut app, &c, vec![]);
        frame(&mut app, &c, vec![]);
        clicar(&mut app, &c, 510., 316.);
        let id = app.itens[0].id;
        assert_eq!(app.modal, Some(Painel::Formato(id)));
        for _ in 0..4 {
            frame(&mut app, &c, vec![]);
        }
        let area = c
            .memory(|m| m.area_rect(Id::new(("janela", Painel::Formato(id)))))
            .unwrap();
        clicar(&mut app, &c, area.left() + 90., area.top() + 90.);
        assert_eq!(app.itens[0].pronta, Some(ReceitaPronta::Ate(10)));
        assert_eq!(app.itens[0].formato, "mp4");
        assert_eq!(app.itens[1].pronta, None);
        assert_eq!(app.modal, None);
    }
    /// "Converter" num download pronto, com a fila ainda andando: o
    /// arquivo não pode começar antes da escolha.
    #[test]
    fn fila_andando_espera_a_escolha_do_formato() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4"]);
        app.pasta = pasta.path().join("saida");
        app.rodando = true;
        app.abrir(Painel::Formato(app.itens[0].id));
        app.eventos(&c);
        assert_eq!(app.itens[0].estado, Estado::Espera);
        assert!(app.rodando, "a fila continua, só não pega este ainda");
        app.modal = None;
        app.eventos(&c);
        assert_eq!(app.itens[0].estado, Estado::Rodando);
    }
    #[test]
    fn resultado_compara_o_tamanho_e_avisa_se_passou() {
        let pasta = tempfile::tempdir().unwrap();
        let (entrada, saida) = (pasta.path().join("a.mp4"), pasta.path().join("b.mp4"));
        std::fs::write(&entrada, vec![0; 3_900_000]).unwrap();
        std::fs::write(&saida, vec![0; 1_250_000]).unwrap();
        let mut item = Item::novo(1, entrada);
        item.alvo = Some(10.);
        item.medir_resultado(&saida);
        assert_eq!(
            item.resultado,
            Some(("Vídeo   •   3,9 MB → 1,2 MB".into(), false))
        );
        item.alvo = Some(1.);
        item.medir_resultado(&saida);
        let (linha, passou) = item.resultado.unwrap();
        assert!(passou && linha.ends_with("passou de 1 MB"), "{linha}");
        assert_eq!(tamanho_br(840_200), "840 KB");
    }
    /// Colar consulta o link, mas nada entra na fila sozinho.
    #[test]
    fn colar_link_pede_analise_e_nao_baixa() {
        let c = Context::default();
        let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
        app.colar("https://example.org/filme");
        assert!(app.analisar_colado);
        assert!(app.itens.is_empty() && !app.rodando);
        app.analisar_colado = false;
        app.colar("um texto qualquer");
        assert!(!app.analisar_colado);
    }
    #[test]
    fn paineis_cabem_na_menor_janela() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4", "b.png", "c.wav"]);
        let id = app.itens[0].id;
        for tela in [
            Painel::Efeitos,
            Painel::Edicao,
            Painel::Ajustes,
            Painel::Previa(id),
            Painel::Editor(id),
            Painel::Formato(id),
            Painel::Lote,
            Painel::Qualidade,
        ] {
            app.modal = None;
            app.fechar_previas();
            match tela {
                Painel::Previa(id) => app.abrir_previa(&c, id),
                Painel::Editor(id) => app.abrir_editor(&c, id),
                outra => app.abrir(outra),
            }
            for _ in 0..4 {
                frame(&mut app, &c, vec![]);
            }
            let area = c
                .memory(|m| m.area_rect(Id::new(("janela", tela))))
                .unwrap_or_else(|| panic!("{tela:?} não abriu"));
            assert!(
                area.width() <= 900. && area.height() <= 600.,
                "{tela:?} passa da janela: {area:?}"
            );
        }
    }
    #[test]
    fn download_pedido_durante_a_exportacao_do_editor_tambem_roda() {
        let c = Context::default();
        let pasta = tempfile::tempdir().unwrap();
        let mut app = com_videos(&c, pasta.path(), &["a.mp4", "b.mp4"]);
        app.exportar_do_editor(app.itens[0].id);
        app.url = "https://example.org/filme".into();
        app.previa = parse_ytdlp_preview(r#"{"title":"Filme","duration":10}"#);
        app.baixar(None);
        let link = app.itens.last().unwrap().id;
        assert!(app.so.contains(&link), "o download ficaria parado");
        assert!(!app.so.contains(&app.itens[1].id));
    }
    /// Os campos mostram décimos: a duração arredondada não é um corte.
    #[test]
    fn aplicar_edicao_rapida_sem_mexer_nao_corta() {
        for duracao in [10.047, 12.0, 9.951, 3.05] {
            for (fim, corta) in [(duracao, false), (duracao - 0.5, true)] {
                let campo = paineis::segundos_br(fim);
                let valor = paineis::corte_do_campo(&campo, duracao);
                assert_eq!(valor.is_some(), corta, "{duracao} -> {campo}");
            }
        }
    }
}
