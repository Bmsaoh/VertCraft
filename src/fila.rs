//! Fila de tarefas da interface Aurora sobre o núcleo atual.
use eframe::egui::{ColorImage, Context, TextureHandle};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc,
    },
};
use vertcraft::receitas::ReceitaPronta;
use vertcraft::{
    executor,
    trecho::{self, Trecho},
    *,
};
#[derive(Clone, PartialEq, Debug)]
pub enum Estado {
    Espera,
    Rodando,
    Pronto(PathBuf),
    Falhou(String),
    Cancelado,
}
/// Receita completa da última execução do item, para "Editar e
/// repetir" sem re-adicionar o arquivo. A origem é sempre o arquivo
/// original (ou o link), nunca o resultado anterior.
#[derive(Clone, Debug, PartialEq)]
pub struct Receita {
    pub formato: String,
    pub opcoes: ConvertOptions,
    pub edicao: Option<EditOptions>,
    pub pasta: PathBuf,
    pub link: Option<String>,
    pub trecho: Option<Trecho>,
}

pub struct Item {
    pub id: u64,
    pub caminho: PathBuf,
    pub nome: String,
    pub tipo: MediaKind,
    pub detalhes: String,
    pub formato: String,
    /// A pessoa escolheu o formato. Sem isso, vídeo editado sai em MP4.
    pub escolheu: bool,
    pub link: Option<String>,
    /// Só esta parte do link. `None` baixa inteiro.
    pub trecho: Option<Trecho>,
    pub estado: Estado,
    pub pct: f32,
    pub mini: Option<TextureHandle>,
    pub receita: Option<Receita>,
    /// Edição própria, feita no Editor rápido. Vence a Edição rápida da
    /// fila; uma edição vazia deixa este vídeo de fora dela.
    pub edicao: Option<EditOptions>,
    /// Receita pronta escolhida só para este arquivo.
    pub pronta: Option<ReceitaPronta>,
    pub bytes: u64,
    /// Limite em MB da execução atual, se houver.
    pub alvo: Option<f64>,
    /// Linha de detalhes do resultado, e se passou do tamanho pedido.
    pub resultado: Option<(String, bool)>,
}
/// Tamanho de arquivo para ler: 840 KB, 12,3 MB, 1,4 GB.
pub fn tamanho_br(bytes: u64) -> String {
    let b = bytes as f64;
    let s = if b < 1e6 {
        format!("{:.0} KB", (b / 1e3).max(1.))
    } else if b < 1e9 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.1} GB", b / 1e9)
    };
    s.replace('.', ",")
}
impl Item {
    pub fn usar_receita(&mut self, receita: ReceitaPronta) {
        self.pronta = Some(receita);
        self.formato = receita.formato(&self.caminho).into();
        self.escolheu = true;
    }
    pub fn novo(id: u64, caminho: PathBuf) -> Self {
        let tipo = detect_kind(&caminho);
        let nome = caminho
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let bytes = fs::metadata(&caminho).map(|m| m.len()).unwrap_or(0);
        let detalhes = if bytes > 0 {
            format!("{}   •   {}", tipo.label(), tamanho_br(bytes))
        } else {
            tipo.label().into()
        };
        let formato = default_output_format(&caminho).to_string();
        Self {
            id,
            caminho,
            nome,
            tipo,
            detalhes,
            formato,
            escolheu: false,
            link: None,
            trecho: None,
            estado: Estado::Espera,
            pct: 0.,
            mini: None,
            receita: None,
            edicao: None,
            pronta: None,
            bytes,
            alvo: None,
            resultado: None,
        }
    }
    /// Compara o que entrou com o que saiu.
    pub fn medir_resultado(&mut self, saida: &std::path::Path) {
        let alvo = self.alvo;
        let Ok(bytes) = saida.metadata().map(|m| m.len()) else {
            return;
        };
        let depois = tamanho_br(bytes);
        let passou = alvo.is_some_and(|mb| bytes as f64 > mb * 1_048_576.);
        let mut linha = if self.link.is_some() {
            format!("{}   •   {depois}", self.detalhes)
        } else {
            format!("{} → {depois}", self.detalhes)
        };
        if let (true, Some(mb)) = (passou, alvo) {
            linha.push_str(&format!("   •   passou de {mb:.0} MB"));
        }
        self.resultado = Some((linha, passou));
    }
}
pub enum Evento {
    Avanco(u64, f32),
    Final(u64, Estado),
    Mini(u64, ColorImage),
    Previa(String, Result<DownloadPreview, String>),
    /// O que se sabe da fonte de um link, para baixar só um trecho.
    Fonte(String, Result<trecho::Fonte, String>),
    Atualizou(Result<String, String>),
    /// Auto-update: release nova encontrada ao abrir (silencioso se não).
    AtualizacaoDisponivel(atualizacao::ReleaseInfo),
    ProgressoAtualizacao(f32),
    /// Caminho do arquivo baixado e conferido, pronto para instalar.
    AtualizacaoBaixada(Result<PathBuf, String>),
    /// Amostras da prévia sonora de pitch (PCM s16le estéreo) e o número
    /// do pedido, para um pedido antigo não tocar por cima do novo.
    AmostrasPitch(u64, Vec<i16>),
    /// Resposta do seletor de arquivos do sistema.
    Escolha(Alvo, Escolha),
}
/// Para que serve o que a pessoa escolheu no seletor de arquivos.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Alvo {
    Fila,
    PastaSaida,
    Motores,
    Trilha,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Escolha {
    Caminhos(Vec<PathBuf>),
    Desistiu,
    /// O sistema não abriu janela nenhuma.
    SemSeletor,
}
/// Abre o seletor do sistema fora da thread da interface: a janela do
/// programa continua viva enquanto ele está aberto.
pub fn escolher_arquivos(janela: rfd::FileDialog, alvo: Alvo, ctx: Context, tx: Sender<Evento>) {
    std::thread::spawn(move || {
        let inicio = std::time::Instant::now();
        let caminhos = match alvo {
            Alvo::Fila => janela.pick_files(),
            Alvo::PastaSaida | Alvo::Motores => janela.pick_folder().map(|p| vec![p]),
            Alvo::Trilha => janela
                .add_filter(
                    "Áudio",
                    &["mp3", "wav", "m4a", "flac", "ogg", "opus", "aac"],
                )
                .pick_file()
                .map(|p| vec![p]),
        };
        let escolha = match caminhos {
            Some(c) => Escolha::Caminhos(c),
            // No Linux, sem portal nem zenity, a resposta vazia volta na
            // hora. Ninguém cancela uma janela tão rápido.
            None if cfg!(target_os = "linux") && inicio.elapsed().as_millis() < 400 => {
                Escolha::SemSeletor
            }
            None => Escolha::Desistiu,
        };
        let _ = tx.send(Evento::Escolha(alvo, escolha));
        ctx.request_repaint();
    });
}
pub fn miniaturas(ctx: Context, tx: Sender<Evento>) -> Sender<(u64, PathBuf)> {
    let (envia, recebe) = mpsc::channel::<(u64, PathBuf)>();
    std::thread::spawn(move || {
        for (id, path) in recebe {
            let Some(ff) = find_tool("ffmpeg") else {
                continue;
            };
            let mut cmd = Command::new(ff);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let res = cmd
                .args(["-v", "error", "-nostdin", "-i"])
                .arg(path)
                .args([
                    "-frames:v",
                    "1",
                    "-vf",
                    "scale=160:100:force_original_aspect_ratio=increase,crop=160:100",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                    "pipe:1",
                ])
                .output();
            if let Ok(r) = res {
                if r.status.success() && r.stdout.len() == 160 * 100 * 4 {
                    let _ = tx.send(Evento::Mini(
                        id,
                        ColorImage::from_rgba_unmultiplied([160, 100], &r.stdout),
                    ));
                    ctx.request_repaint();
                }
            }
        }
    });
    envia
}
pub struct Tarefa {
    pub id: u64,
    pub entrada: PathBuf,
    pub link: Option<String>,
    pub trecho: Option<Trecho>,
    pub pasta: PathBuf,
    pub formato: String,
    pub opcoes: ConvertOptions,
    pub corte: Option<EditOptions>,
}

impl Tarefa {
    pub fn iniciar(self, ctx: Context, tx: Sender<Evento>, parar: Arc<AtomicBool>) {
        std::thread::spawn(move || {
            let estado = self
                .rodar(&parar, |p| {
                    let _ = tx.send(Evento::Avanco(self.id, p));
                    ctx.request_repaint();
                })
                .unwrap_or_else(Estado::Falhou);
            let _ = tx.send(Evento::Final(self.id, estado));
            ctx.request_repaint();
        });
    }
    fn rodar(
        &self,
        parar: &Arc<AtomicBool>,
        mut progresso: impl FnMut(f32),
    ) -> Result<Estado, String> {
        let ff = find_tool("ffmpeg").ok_or(
            "Não encontrei o ffmpeg. Instale o motor ou escolha a pasta dele em Configurações.",
        )?;
        fs::create_dir_all(&self.pasta).map_err(|_| "Escolha uma pasta de saída gravável.")?;
        let tmp = tempfile::Builder::new()
            .prefix(".vertcraft-")
            .tempdir_in(&self.pasta)
            .map_err(|_| "Sem espaço ou permissão. Escolha outra pasta.")?;
        let mut arquivo = tmp.path().join(format!("resultado.{}", self.formato));
        if self.link.is_none() {
            executor::conferir_alvo(
                &self.entrada,
                &self.formato,
                self.corte.as_ref(),
                &self.opcoes,
            )?;
        }
        let resultado = if let Some(url) = &self.link {
            let yt = find_ytdlp().ok_or(
                "Não encontrei o yt-dlp. Instale o motor ou escolha a pasta dele em Configurações.",
            )?;
            let so_audio = self.formato == "mp3";
            executor::baixar(
                &yt,
                Some(&ff),
                url,
                tmp.path(),
                so_audio,
                self.trecho,
                parar,
                &mut progresso,
            )
        } else {
            executor::exportar(
                &ff,
                &self.entrada,
                &arquivo,
                self.corte.as_ref(),
                self.opcoes,
                parar,
                &mut progresso,
            )
        };
        if parar.load(Ordering::Relaxed) {
            return Ok(Estado::Cancelado);
        }
        match resultado {
            JobOutcome::Failed(d) => Err(format!(
                "Confira a origem, o formato e o espaço disponível.\n\n{d}"
            )),
            JobOutcome::Cancelled => Ok(Estado::Cancelado),
            JobOutcome::Done => {
                let nome = if self.link.is_some() {
                    arquivo = fs::read_dir(tmp.path())
                        .map_err(|e| e.to_string())?
                        .flatten()
                        .map(|e| e.path())
                        .find(|a| a.extension().is_some_and(|x| x == self.formato.as_str()))
                        .ok_or("O site não entregou o formato pedido. Tente outra saída.")?;
                    arquivo.as_path()
                } else {
                    self.entrada.as_path()
                };
                if !arquivo.metadata().is_ok_and(|m| m.len() > 0) {
                    return Err("A saída ficou vazia. Tente outro formato.".into());
                }
                publicar_exclusivo(&arquivo, &self.pasta, nome, &self.formato).map(Estado::Pronto)
            }
        }
    }
}
pub fn link_valido(s: &str) -> bool {
    s.strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .is_some_and(|t| {
            !t.split('/').next().unwrap_or("").is_empty() && !t.contains(char::is_whitespace)
        })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publica_sem_tocar_no_anterior() {
        let d = tempfile::tempdir().unwrap();
        let origem = d.path().join("fonte.png");
        let tmp = d.path().join("temp.jpg");
        fs::write(&tmp, b"novo").unwrap();
        let antigo = d.path().join("fonte.jpg");
        fs::write(&antigo, b"antigo").unwrap();
        let novo = publicar_exclusivo(&tmp, d.path(), &origem, "jpg").unwrap();
        assert_eq!(novo, d.path().join("fonte (1).jpg"));
        assert_eq!(fs::read(antigo).unwrap(), b"antigo");
        assert_eq!(fs::read(novo).unwrap(), b"novo");
    }
    #[test]
    fn url_precisa_de_esquema_e_host() {
        assert!(!link_valido("--help"));
        assert!(!link_valido("https:///"));
        assert!(link_valido("https://example.org/filme"));
    }
    #[test]
    fn conversao_pelo_adaptador() {
        if find_tool("ffmpeg").is_none() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let arq = d.path().join("cena teste.png");
        image::save_buffer(&arq, &[123; 64 * 64 * 3], 64, 64, image::ColorType::Rgb8).unwrap();
        let job = Tarefa {
            id: 1,
            entrada: arq,
            link: None,
            trecho: None,
            pasta: d.path().into(),
            formato: "jpg".into(),
            opcoes: Default::default(),
            corte: None,
        };
        let r = job
            .rodar(&Arc::new(AtomicBool::new(false)), |_| {})
            .unwrap();
        assert_eq!(r, Estado::Pronto(d.path().join("cena teste.jpg")));
    }
}

/// Servidor transitório em loopback, sem acessar um site ou depender de URL externa.
#[cfg(test)]
#[test]
fn previa_e_download_local() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };
    let (Some(ff), Some(yt)) = (find_tool("ffmpeg"), find_ytdlp()) else {
        return;
    };
    let pasta = tempfile::tempdir().unwrap();
    let video = pasta.path().join("amostra.mp4");
    assert!(Command::new(ff)
        .args([
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=teal:s=160x90:d=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart"
        ])
        .arg(&video)
        .status()
        .unwrap()
        .success());
    let dados = fs::read(&video).unwrap();
    let porta = TcpListener::bind("127.0.0.1:0").unwrap();
    porta.set_nonblocking(true).unwrap();
    let url = format!("http://{}/amostra.mp4", porta.local_addr().unwrap());
    let fim = Arc::new(AtomicBool::new(false));
    let sair = fim.clone();
    let servidor = std::thread::spawn(move || {
        while !sair.load(Ordering::Relaxed) {
            if let Ok((mut con, _)) = porta.accept() {
                let mut buf = [0u8; 4096];
                let _ = con.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = con.read(&mut buf);
                let _=write!(con,"HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",dados.len());
                if !buf.starts_with(b"HEAD") {
                    let _ = con.write_all(&dados);
                }
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    });
    let preview = fetch_preview(&yt, &url);
    let job = Tarefa {
        id: 2,
        entrada: PathBuf::new(),
        link: Some(url),
        trecho: None,
        pasta: pasta.path().join("saida"),
        formato: "mp4".into(),
        opcoes: Default::default(),
        corte: None,
    };
    let resultado = job.rodar(&Arc::new(AtomicBool::new(false)), |_| {});
    fim.store(true, Ordering::Relaxed);
    servidor.join().unwrap();
    assert!(preview.is_ok(), "{preview:?}");
    assert!(
        matches!(&resultado,Ok(Estado::Pronto(p)) if p.is_file()),
        "{resultado:?}"
    );
}
