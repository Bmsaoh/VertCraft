//! Fila de tarefas da interface Aurora sobre o núcleo atual.
use eframe::egui::{ColorImage, Context, TextureHandle};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc,
    },
};
use vertcraft::*;
#[derive(Clone, PartialEq, Debug)]
pub enum Estado {
    Espera,
    Rodando,
    Pronto(PathBuf),
    Falhou(String),
    Cancelado,
}
pub struct Item {
    pub id: u64,
    pub caminho: PathBuf,
    pub nome: String,
    pub tipo: MediaKind,
    pub detalhes: String,
    pub formato: String,
    pub link: Option<String>,
    pub estado: Estado,
    pub pct: f32,
    pub mini: Option<TextureHandle>,
}
impl Item {
    pub fn novo(id: u64, caminho: PathBuf) -> Self {
        let tipo = detect_kind(&caminho);
        let nome = caminho
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let detalhes = if let Ok(m) = fs::metadata(&caminho) {
            format!("{}   •   {:.1} MB", tipo.label(), m.len() as f64 / 1e6).replace('.', ",")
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
            link: None,
            estado: Estado::Espera,
            pct: 0.,
            mini: None,
        }
    }
}
pub enum Evento {
    Avanco(u64, f32),
    Final(u64, Estado),
    Mini(u64, ColorImage),
    Previa(String, Result<DownloadPreview, String>),
    Atualizou(Result<String, String>),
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
    pub pasta: PathBuf,
    pub formato: String,
    pub opcoes: ConvertOptions,
    pub corte: Option<EditOptions>,
}

fn publicar(arquivo: &Path, pasta: &Path, nome: &Path, fmt: &str) -> Result<PathBuf, String> {
    // Publica sem substituir um destino concorrente: link físico quando
    // o sistema de arquivos permite; senão cópia com criação exclusiva
    // (pastas de rede e alguns sistemas não aceitam link físico).
    loop {
        let destino = output_path(nome, pasta, fmt);
        match fs::hard_link(arquivo, &destino) {
            Ok(()) => return Ok(destino),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if !destino.exists() {
                    return Err("Nome reservado. Escolha outra pasta de saída.".into());
                }
            }
            Err(_) => {
                let mut origem = fs::File::open(arquivo)
                    .map_err(|e| format!("Não foi possível ler o resultado: {e}"))?;
                match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&destino)
                {
                    Ok(mut novo) => {
                        std::io::copy(&mut origem, &mut novo).map_err(|e| {
                            let _ = fs::remove_file(&destino);
                            format!("Não foi possível gravar na pasta de saída: {e}")
                        })?;
                        return Ok(destino);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => {
                        return Err(format!(
                            "Escolha uma pasta de saída com permissão de escrita. {e}"
                        ))
                    }
                }
            }
        }
    }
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
        let resultado = if let Some(url) = &self.link {
            let yt = find_ytdlp().ok_or(
                "Não encontrei o yt-dlp. Instale o motor ou escolha a pasta dele em Configurações.",
            )?;
            let mut args = ytdlp_args(url, tmp.path(), self.formato == "mp3", Some(&ff));
            args.insert(0, "--ignore-config".into());
            args.insert(1, "--no-overwrites".into());
            if self.formato == "mp4" {
                args.insert(2, "--remux-video".into());
                args.insert(3, "mp4".into());
            }
            run_with_progress(&yt, &args, parar, |line| {
                if let Some(p) = parse_ytdlp_percent(line) {
                    progresso((p / 100.0).clamp(0., 0.99));
                }
            })
        } else if let Some(ed) = &self.corte {
            edit_video(&ff, &self.entrada, &arquivo, ed, parar, &mut progresso)
        } else {
            convert_file_with_options(
                &ff,
                &self.entrada,
                &arquivo,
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
                publicar(&arquivo, &self.pasta, nome, &self.formato).map(Estado::Pronto)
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
        let novo = publicar(&tmp, d.path(), &origem, "jpg").unwrap();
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
