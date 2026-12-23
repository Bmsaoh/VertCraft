//! Baixar só um trecho de um link: tempos, argumentos do yt-dlp e o que
//! dá para saber da fonte antes de começar.
//!
//! O corte é feito pelo ffmpeg chamado pelo yt-dlp. Quando o servidor
//! deixa pular para um ponto do arquivo, só a parte pedida viaja pela
//! rede (mais uma folga até o quadro-chave). Quando não deixa, ele lê do
//! começo até o fim do trecho: por isso a fonte é consultada antes.

use crate::*;
use std::time::Duration;

/// Menor trecho aceito, em segundos.
const MINIMO: f64 = 0.1;
/// Formato leve para a prévia. Prefere um arquivo só, com som.
const FORMATO_PREVIA: &str = "b[height<=?480]/bv*[height<=?480]/b/bv*/ba";

/// Parte de um vídeo, em segundos, já conferida.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trecho {
    inicio: f64,
    fim: f64,
}

impl Trecho {
    /// `duracao` é a do vídeo inteiro, quando se sabe.
    pub fn novo(inicio: f64, fim: f64, duracao: Option<f64>) -> Option<Self> {
        let fim = duracao.map_or(fim, |d| fim.min(d));
        let vale = inicio.is_finite() && fim.is_finite() && inicio >= 0.0;
        (vale && fim - inicio >= MINIMO).then_some(Self { inicio, fim })
    }
    pub fn inicio(&self) -> f64 {
        self.inicio
    }
    pub fn fim(&self) -> f64 {
        self.fim
    }
    pub fn duracao(&self) -> f64 {
        self.fim - self.inicio
    }
    /// Intervalo como o `--download-sections` do yt-dlp espera.
    fn secao(&self) -> String {
        format!("*{:.3}-{:.3}", self.inicio, self.fim)
    }
    /// Parte do nome do arquivo, sem caracteres proibidos no Windows.
    fn sufixo(&self) -> String {
        let marca = |s: f64| format!("{}m{:02}s", s as u64 / 60, s as u64 % 60);
        format!(" ({} a {})", marca(self.inicio), marca(self.fim))
    }
    /// Avanço de 0 a 1 numa linha da saída do download do trecho.
    pub fn progresso(&self, linha: &str) -> Option<f32> {
        parse_ffmpeg_progress_line(linha).map(|t| (t / self.duracao()).clamp(0.0, 0.99) as f32)
    }
}

/// Como [`ytdlp_args`], só para um trecho. Copia os dados sem refazer o
/// vídeo: em MP4 o player começa no ponto pedido, e a sobra até o
/// quadro-chave anterior fica marcada para não aparecer.
pub fn ytdlp_args_trecho(
    url: &str,
    out_dir: &Path,
    audio_only: bool,
    ffmpeg: Option<&Path>,
    trecho: Trecho,
) -> Vec<OsString> {
    let mut args = ytdlp_args(url, out_dir, audio_only, ffmpeg);
    if let Some(modelo) = args.iter().position(|a| a == "-o").map(|i| i + 1) {
        let nome = format!("%(title).100B [%(id)s]{}.%(ext)s", trecho.sufixo());
        args[modelo] = out_dir.join(nome).into();
    }
    let fim = args.len() - 1;
    let secao = trecho.secao();
    let novos = [
        "--download-sections",
        &secao,
        // Sem isto o ffmpeg não conta o avanço em linhas que dê para ler.
        "--downloader-args",
        "ffmpeg_o:-progress pipe:1 -nostats",
    ];
    args.splice(fim..fim, novos.map(OsString::from));
    args
}

/// O que se sabe da fonte antes de baixar um trecho dela.
#[derive(Clone, Debug, PartialEq)]
pub struct Fonte {
    /// Endereço direto e leve para a prévia, quando existe.
    pub previa: Option<String>,
    /// Se o servidor deixa pular para um ponto. `None`: não deu para saber.
    pub pula: Option<bool>,
}

/// Um link antes de baixar: do que se trata e se dá para pular nele.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub titulo: Option<String>,
    pub duracao: Option<f64>,
    pub fonte: Fonte,
}

/// Consulta a fonte de um link (bloqueante; rode em thread).
pub fn sondar_fonte(ytdlp: &Path, url: &str) -> Result<Fonte, String> {
    sondar_link(ytdlp, url, &Arc::default()).map(|l| l.fonte)
}

/// Como [`sondar_fonte`], com título e duração, e que dá para cancelar.
/// Não baixa a mídia: lê a página e pede dois bytes do arquivo.
pub fn sondar_link(ytdlp: &Path, url: &str, cancel: &Arc<AtomicBool>) -> Result<Link, String> {
    let baixado = "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/bv*+ba/b";
    let formatos = format!("{FORMATO_PREVIA},{baixado}");
    let args: Vec<OsString> = [
        "--ignore-config",
        "--no-playlist",
        "--no-warnings",
        "-f",
        &formatos,
        "-O",
        "%(requested_formats.0.protocol,protocol)s %(requested_formats.0.url,url)s",
        "-O",
        "@ %(duration)s %(title)j",
        url,
    ]
    .map(OsString::from)
    .into();
    let mut texto = String::new();
    let resultado = run_with_progress(ytdlp, &args, cancel, |linha| {
        texto.push_str(linha);
        texto.push('\n');
    });
    let fontes = ler_fontes(&texto);
    let (Some(previa), Some(baixar)) = (fontes.first(), fontes.last()) else {
        let motivo = match &resultado {
            JobOutcome::Cancelled => "cancelado",
            JobOutcome::Failed(erro) => erro.lines().last().unwrap_or("erro desconhecido"),
            JobOutcome::Done => "o site não informou nenhum arquivo",
        };
        return Err(format!("Não foi possível consultar a fonte: {motivo}"));
    };
    let (duracao, titulo) = ler_ficha(&texto);
    Ok(Link {
        titulo,
        duracao,
        fonte: Fonte {
            previa: Some(previa.1.clone()),
            pula: deixa_pular(&baixar.0, &baixar.1),
        },
    })
}

/// Linha "@ duração título", com o título em JSON.
fn ler_ficha(texto: &str) -> (Option<f64>, Option<String>) {
    let Some((duracao, titulo)) = texto
        .lines()
        .find_map(|l| l.strip_prefix("@ "))
        .and_then(|l| l.split_once(' '))
    else {
        return (None, None);
    };
    let duracao = duracao.parse().ok().filter(|d: &f64| *d > 0.0);
    (duracao, texto_json(titulo).filter(|t| !t.is_empty()))
}

/// Linhas "protocolo endereço". Só passam endereços da web: o que vem
/// daqui é entregue ao ffmpeg.
fn ler_fontes(texto: &str) -> Vec<(String, String)> {
    texto
        .lines()
        .filter_map(|l| l.trim().split_once(' '))
        .filter(|(_, u)| u.starts_with("https://") || u.starts_with("http://"))
        .map(|(p, u)| (p.to_string(), u.to_string()))
        .collect()
}

/// Vídeo servido em pedaços sempre dá para pular. Num arquivo só, pede
/// dois bytes do meio: quem responde 206 aceita, quem responde 200 ignorou.
fn deixa_pular(protocolo: &str, url: &str) -> Option<bool> {
    if protocolo.contains("m3u8") || protocolo.contains("dash") {
        return Some(true);
    }
    // Já instalado pela atualização, a segunda vez só devolve erro.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let resposta = ureq::get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .header("User-Agent", "VertCraft")
        .header("Range", "bytes=1-2")
        .call()
        .ok()?;
    match resposta.status().as_u16() {
        206 => Some(true),
        200 => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trecho_confere_os_tempos() {
        let t = Trecho::novo(43.0, 53.0, Some(120.0)).unwrap();
        assert_eq!((t.inicio(), t.fim(), t.duracao()), (43.0, 53.0, 10.0));
        assert_eq!(Trecho::novo(5.0, 99.0, Some(12.0)).unwrap().fim(), 12.0);
        assert!(Trecho::novo(5.0, 8.0, None).is_some());
        for (i, f) in [(5.0, 5.0), (8.0, 5.0), (-1.0, 5.0), (f64::NAN, 5.0)] {
            assert_eq!(Trecho::novo(i, f, None), None, "{i} a {f}");
        }
        assert_eq!(Trecho::novo(1.0, f64::INFINITY, None), None);
        assert_eq!(Trecho::novo(20.0, 30.0, Some(12.0)), None);
    }

    #[test]
    fn argumentos_do_trecho_mantem_os_do_download_inteiro() {
        let (url, dir) = ("https://example.org/filme", Path::new("saida"));
        let t = Trecho::novo(3.5, 65.25, None).unwrap();
        for som in [false, true] {
            let args = ytdlp_args_trecho(url, dir, som, None, t);
            let texto: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
            let i = texto.iter().position(|a| a == "--download-sections");
            assert_eq!(texto[i.unwrap() + 1], "*3.500-65.250");
            assert_eq!(texto.last().unwrap(), url, "o link continua no fim");
            assert!(texto.iter().any(|a| a.contains("(0m03s a 1m05s).%(ext)s")));
            assert!(!texto.iter().any(|a| a == "--force-keyframes-at-cuts"));
            for a in ytdlp_args(url, dir, som, None) {
                let modelo = a.to_string_lossy().contains("%(title)");
                assert!(modelo || args.contains(&a), "sumiu {a:?}");
            }
        }
    }

    #[test]
    fn progresso_do_trecho_vem_do_ffmpeg() {
        let t = Trecho::novo(40.0, 50.0, None).unwrap();
        assert_eq!(t.progresso("out_time_us=5000000"), Some(0.5));
        assert_eq!(t.progresso("out_time_us=99000000"), Some(0.99));
        assert_eq!(t.progresso("out_time_us=N/A"), None);
        assert_eq!(t.progresso("[download] Destination: a.mp4"), None);
    }

    #[test]
    fn ficha_do_link_le_acento_e_duracao_ausente() {
        let texto = "https https://example.org/a.mp4\n@ 12.5 \"Can\\u00e7\\u00e3o \\ud83c\\udfb5 \\\"ao vivo\\\"\"\n";
        let (duracao, titulo) = ler_ficha(texto);
        assert_eq!(duracao, Some(12.5));
        assert_eq!(titulo.as_deref(), Some("Canção 🎵 \"ao vivo\""));
        assert_eq!(ler_ficha("@ NA \"x\""), (None, Some("x".into())));
        assert_eq!(ler_ficha("nada"), (None, None));
        assert_eq!(ler_fontes(texto).len(), 1, "a ficha não é um endereço");
    }

    #[test]
    fn fontes_so_aceitam_enderecos_da_web() {
        let lidas = ler_fontes(
            "https https://example.org/a.mp4?x=1\nfile C:/segredo.txt\n\nm3u8_native http://example.org/l.m3u8\n",
        );
        assert_eq!(lidas.len(), 2);
        assert_eq!(lidas[0].1, "https://example.org/a.mp4?x=1");
        assert_eq!(deixa_pular(&lidas[1].0, &lidas[1].1), Some(true));
    }
}
