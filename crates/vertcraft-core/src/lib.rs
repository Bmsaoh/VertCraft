//! VertCraft — núcleo de conversão e download de mídia.
//!
//! A lógica fica separada da interface para poder ser testada sem janela:
//! detecção de tipo, montagem dos comandos do ffmpeg/yt-dlp, parse de
//! progresso e execução com cancelamento.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub mod atualizacao;
pub mod contrato;
pub mod curva;
pub mod esticador;
pub mod executor;
pub mod exportar_curva;
pub mod preview;
pub mod receitas;
pub mod resposta;
pub mod trecho;
pub use curva::{Curva, MapaTempo, PontoCurva};

// ---------------------------------------------------------------------------
// Tipos de mídia e formatos
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    Unknown,
}

impl MediaKind {
    pub fn label(&self) -> &'static str {
        match self {
            MediaKind::Image => "Imagem",
            MediaKind::Video => "Vídeo",
            MediaKind::Audio => "Áudio",
            MediaKind::Unknown => "Desconhecido",
        }
    }
}

/// Detecta o tipo de mídia pela extensão do arquivo.
pub fn detect_kind(path: &Path) -> MediaKind {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tiff" | "tif" | "avif" | "ico"
        | "heic" | "heif" => MediaKind::Image,
        "mp4" | "webm" | "mkv" | "mov" | "avi" | "m4v" | "wmv" | "flv" | "ts" | "mpg" | "mpeg" => {
            MediaKind::Video
        }
        "mp3" | "wav" | "flac" | "ogg" | "oga" | "m4a" | "aac" | "opus" | "wma" | "aiff" => {
            MediaKind::Audio
        }
        _ => MediaKind::Unknown,
    }
}

/// Formatos de saída oferecidos para cada tipo de entrada.
/// Para vídeo, os formatos de áudio representam extração de áudio.
pub fn output_formats(kind: MediaKind) -> &'static [&'static str] {
    match kind {
        MediaKind::Image => &[
            "png", "jpg", "webp", "bmp", "gif", "tiff", "avif", "ico", "mp4", "webm",
        ],
        MediaKind::Video => &["mp4", "webm", "mkv", "mov", "gif", "mp3", "m4a", "wav"],
        MediaKind::Audio => &["mp3", "wav", "flac", "ogg", "m4a"],
        MediaKind::Unknown => &[],
    }
}

/// Formato de saída sugerido ao adicionar um arquivo (diferente da entrada
/// quando possível, para o botão Converter já fazer algo útil).
pub fn default_output_format(path: &Path) -> &'static str {
    let kind = detect_kind(path);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    for fmt in output_formats(kind) {
        if *fmt != ext && !(ext == "jpeg" && *fmt == "jpg") {
            return fmt;
        }
    }
    output_formats(kind).first().copied().unwrap_or("mp4")
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Quality {
    High,
    #[default]
    Medium,
    Low,
}

impl Quality {
    pub fn label(&self) -> &'static str {
        match self {
            Quality::High => "Alta",
            Quality::Medium => "Equilibrado",
            Quality::Low => "Leve (arquivo menor)",
        }
    }
    fn video_crf(&self) -> &'static str {
        match self {
            Quality::High => "18",
            Quality::Medium => "23",
            Quality::Low => "28",
        }
    }
    fn audio_kbps(&self) -> u32 {
        match self {
            Quality::High => 320,
            Quality::Medium => 192,
            Quality::Low => 128,
        }
    }
    fn image_qscale(&self) -> &'static str {
        // Escala do ffmpeg para JPEG: 2 = melhor, 31 = pior.
        match self {
            Quality::High => "2",
            Quality::Medium => "5",
            Quality::Low => "10",
        }
    }
    fn webp_quality(&self) -> &'static str {
        match self {
            Quality::High => "95",
            Quality::Medium => "82",
            Quality::Low => "65",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SocialPreset {
    #[default]
    None,
    /// 1080x1920 (Reels/TikTok/Shorts) com fundo borrado.
    Vertical9x16,
    /// 1080x1080 com fundo borrado.
    Square1x1,
    /// 1920x1080 com fundo borrado.
    Wide16x9,
}

impl SocialPreset {
    pub fn label(&self) -> &'static str {
        match self {
            SocialPreset::None => "Sem preset social",
            SocialPreset::Vertical9x16 => "9:16 vertical (1080x1920)",
            SocialPreset::Square1x1 => "1:1 quadrado (1080x1080)",
            SocialPreset::Wide16x9 => "16:9 horizontal (1920x1080)",
        }
    }
    fn size(&self) -> Option<(u32, u32)> {
        match self {
            SocialPreset::None => None,
            SocialPreset::Vertical9x16 => Some((1080, 1920)),
            SocialPreset::Square1x1 => Some((1080, 1080)),
            SocialPreset::Wide16x9 => Some((1920, 1080)),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AudioFilter {
    #[default]
    None,
    BassBoost,
    /// Abafado / debaixo d'água.
    Muffled,
    Radio,
    Echo,
}

impl AudioFilter {
    pub fn label(&self) -> &'static str {
        match self {
            AudioFilter::None => "Sem filtro de áudio",
            AudioFilter::BassBoost => "Bass boost",
            AudioFilter::Muffled => "Abafado (debaixo d'água)",
            AudioFilter::Radio => "Rádio antigo",
            AudioFilter::Echo => "Eco",
        }
    }
    fn ffmpeg_filter(&self) -> Option<&'static str> {
        match self {
            AudioFilter::None => None,
            AudioFilter::BassBoost => Some("bass=g=14:f=90"),
            AudioFilter::Muffled => Some("lowpass=f=450"),
            AudioFilter::Radio => {
                Some("highpass=f=400,lowpass=f=2800,acompressor=threshold=-18dB:ratio=6")
            }
            AudioFilter::Echo => Some("aecho=0.8:0.88:120:0.35"),
        }
    }
}

/// Opções avançadas de conversão (0/None = automático).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConvertOptions {
    pub quality: Quality,
    /// Largura máxima da imagem de saída (mantém proporção).
    pub image_width: Option<u32>,
    /// Altura máxima do vídeo de saída (mantém proporção).
    pub video_height: Option<u32>,
    /// FPS do vídeo/GIF de saída.
    pub fps: Option<u32>,
    /// Largura do GIF gerado a partir de vídeo.
    pub gif_width: Option<u32>,
    /// Bitrate de áudio em kbps (sobrescreve o preset).
    pub audio_bitrate_kbps: Option<u32>,
    /// Tamanho alvo máximo em MB (vídeo/áudio): o bitrate é calculado
    /// a partir da duração para caber no alvo.
    pub target_size_mb: Option<f64>,
    /// Remove metadados (EXIF/GPS etc.) da saída.
    pub strip_metadata: bool,
    /// Normaliza o volume (loudnorm).
    pub loudnorm: bool,
    /// Rotação do vídeo/imagem: 0, 90, 180 ou 270 graus.
    pub rotate_degrees: u32,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub social: SocialPreset,
    /// Bitrate de vídeo calculado (uso interno do tamanho alvo).
    pub video_bitrate_kbps: Option<u32>,
    /// Teto de bitrate quando a origem já cabe no alvo: a qualidade
    /// manda e o arquivo não incha até o limite (uso interno).
    pub video_teto_kbps: Option<u32>,
    // --- Módulo de efeitos ---
    /// Velocidade 0.25x a 4x (1.0 = normal), vídeo e áudio.
    pub speed: f64,
    /// Pitch em semitons, independente da velocidade (-12 a +12).
    pub pitch_semitones: f64,
    /// Reverso (áudio e vídeo; vídeo longo consome memória).
    pub reverse: bool,
    pub audio_filter: AudioFilter,
    /// Preset SHITPOST: intensidade 0 (desligado) a 100.
    pub shitpost: u32,
    /// Piorar qualidade: 0 (desligado) a 100.
    pub worsen: u32,
    pub denoise: bool,
    pub sharpen: bool,
    /// Psicodélico progressivo: distorce tela e áudio cada vez mais.
    pub psychedelic: bool,
    /// Troca-cor simples: matiz girando em ritmo constante, sem
    /// distorcer o áudio (opção separada do progressivo).
    pub cores_girando: bool,
    /// Força do psicodélico, 0 a 100 (vale quando `psychedelic`).
    pub psychedelic_intensity: u32,
    /// Ampliar para esta altura (px) com redimensionamento aprimorado
    /// (lanczos + nitidez adaptativa). None = manter o tamanho.
    pub upscale_height: Option<u32>,
    /// Duração conhecida da origem (uso interno: rampas progressivas).
    pub duration_secs: Option<f64>,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            quality: Quality::Medium,
            image_width: None,
            video_height: None,
            fps: None,
            gif_width: None,
            audio_bitrate_kbps: None,
            target_size_mb: None,
            strip_metadata: false,
            loudnorm: false,
            rotate_degrees: 0,
            flip_horizontal: false,
            flip_vertical: false,
            social: SocialPreset::None,
            video_bitrate_kbps: None,
            video_teto_kbps: None,
            speed: 1.0,
            pitch_semitones: 0.0,
            reverse: false,
            audio_filter: AudioFilter::None,
            shitpost: 0,
            worsen: 0,
            denoise: false,
            sharpen: false,
            psychedelic: false,
            cores_girando: false,
            psychedelic_intensity: 50,
            upscale_height: None,
            duration_secs: None,
        }
    }
}

/// Cadeia de `atempo` para uma velocidade qualquer (cada atempo aceita
/// 0.5–2.0 nas versões antigas do ffmpeg).
pub fn atempo_chain(speed: f64) -> String {
    let mut remaining = speed.clamp(0.25, 4.0);
    let mut parts = Vec::new();
    while remaining > 2.0 {
        parts.push("atempo=2.0".to_string());
        remaining /= 2.0;
    }
    while remaining < 0.5 {
        parts.push("atempo=0.5".to_string());
        remaining /= 0.5;
    }
    parts.push(format!("atempo={remaining:.4}"));
    parts.join(",")
}

/// Calcula (bitrate de vídeo kbps, bitrate de áudio kbps) para caber em
/// `target_mb` dada a duração. Reserva ~3% para o contêiner. O MB aqui é
/// o decimal, o menor dos dois: cabe também em quem conta 1024.
pub fn bitrates_for_target(target_mb: f64, duration_secs: f64) -> (u32, u32) {
    if duration_secs <= 0.0 || target_mb <= 0.0 {
        return (1000, 128);
    }
    let total_kbps = total_para_alvo(target_mb, duration_secs) as u32;
    let audio = (total_kbps / 8).clamp(48, 192);
    let video = total_kbps.saturating_sub(audio).max(100);
    (video, audio)
}

fn total_para_alvo(target_mb: f64, duration_secs: f64) -> f64 {
    target_mb * 8000.0 * 0.97 / duration_secs
}

/// Um vídeo desta duração ainda sai assistível dentro do alvo? Abaixo
/// dos pisos de `bitrates_for_target` o arquivo passaria do limite.
pub fn alvo_viavel(target_mb: f64, duration_secs: f64) -> bool {
    duration_secs <= 0.0 || total_para_alvo(target_mb, duration_secs) >= 148.0
}

/// Preenche os bitrates para a saída caber em `opts.target_size_mb`.
/// `ja_cabe`: a origem está dentro do limite, e gastar o alvo inteiro só
/// incharia o arquivo.
fn encaixar_no_alvo(
    opts: &mut ConvertOptions,
    kind: MediaKind,
    ja_cabe: bool,
    output: &Path,
    saida_secs: f64,
) {
    let Some(alvo) = opts.target_size_mb.filter(|a| *a > 0.0) else {
        return;
    };
    let so_audio = detect_kind(output) == MediaKind::Audio;
    if so_audio || kind != MediaKind::Video {
        // Sem imagem, o espaço todo é do som, até a qualidade pedida.
        let teto = opts.quality.audio_kbps();
        let cabe = total_para_alvo(alvo, saida_secs) as u32;
        opts.audio_bitrate_kbps.get_or_insert(cabe.clamp(32, teto));
        return;
    }
    let (video, audio) = bitrates_for_target(alvo, saida_secs);
    let som = *opts.audio_bitrate_kbps.get_or_insert(audio);
    let mut video = (video + audio).saturating_sub(som).max(100);
    if output.extension().is_some_and(|e| e == "webm") {
        // O VP9 numa passada só segura a taxa com menos precisão.
        video = (video * 9 / 10).max(100);
    }
    // O codificador pode gastar um segundo de folga além da média. Num
    // vídeo longo some na conta; num clipe curto e pesado passaria do alvo.
    let com_folga = video as f64 * saida_secs / (saida_secs + 1.0);
    let com_folga = (com_folga as u32).max(100);
    if ja_cabe {
        opts.video_teto_kbps = Some(com_folga);
    } else {
        opts.video_bitrate_kbps = Some(com_folga);
    }
}

/// Caminho de saída: mesma base do arquivo, nova extensão, na pasta escolhida.
/// Se já existir, acrescenta " (1)", " (2)"... para não sobrescrever.
pub fn output_path(input: &Path, out_dir: &Path, format: &str) -> PathBuf {
    output_path_livre(input, out_dir, format, |_| false)
}

/// Como [`output_path`], pulando também os nomes que `ocupado` acusar.
pub(crate) fn output_path_livre(
    input: &Path,
    out_dir: &Path,
    format: &str,
    ocupado: impl Fn(&Path) -> bool,
) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "saida".to_string());
    let mut candidate = out_dir.join(format!("{stem}.{format}"));
    let mut n = 1;
    while candidate.exists() || candidate == input || ocupado(&candidate) {
        candidate = out_dir.join(format!("{stem} ({n}).{format}"));
        n += 1;
    }
    candidate
}

// ---------------------------------------------------------------------------
// Montagem dos comandos
// ---------------------------------------------------------------------------

/// Argumentos do ffmpeg para converter `input` para `output` (formato dado
/// pela extensão de `output`). O progresso vai para stdout via `-progress`.
pub fn ffmpeg_args(input: &Path, output: &Path, quality: Quality) -> Vec<OsString> {
    ffmpeg_args_with_options(
        input,
        output,
        ConvertOptions {
            quality,
            ..Default::default()
        },
    )
}

/// Como `ffmpeg_args`, com as opções avançadas da spec v1.
pub fn ffmpeg_args_with_options(
    input: &Path,
    output: &Path,
    opts: ConvertOptions,
) -> Vec<OsString> {
    let entrada = ["-i".into(), input.as_os_str().into()];
    args_de_conversao(&entrada, detect_kind(input), output, opts)
}

/// `entrada` são os argumentos que abrem a mídia, do tipo `kind`: um
/// arquivo, ou o cano por onde chega o vídeo já editado.
fn args_de_conversao(
    entrada: &[OsString],
    kind: MediaKind,
    output: &Path,
    opts: ConvertOptions,
) -> Vec<OsString> {
    let quality = opts.quality;
    let fmt = output
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut args: Vec<OsString> = vec!["-hide_banner".into(), "-nostdin".into(), "-y".into()];
    args.extend_from_slice(entrada);
    let push = |args: &mut Vec<OsString>, items: &[&str]| {
        for i in items {
            args.push((*i).into());
        }
    };

    let audio_output = matches!(fmt.as_str(), "mp3" | "m4a" | "wav" | "flac" | "ogg");
    // Preset social: fundo borrado via filter_complex (só vídeo -> vídeo).
    let social_size = if kind == MediaKind::Video && !audio_output && fmt != "gif" {
        opts.social.size()
    } else {
        None
    };
    if let Some((w, h)) = social_size {
        // O som segue a velocidade e o reverso; a imagem vai junto.
        let mut efeitos = filtros_de_imagem(kind, &fmt, &opts).join(",");
        if !efeitos.is_empty() {
            efeitos.push(',');
        }
        let graph = format!(
            "[0:v]{efeitos}split[a][b];[a]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},gblur=sigma=40[bg];[b]scale={w}:{h}:force_original_aspect_ratio=decrease[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1[vout]"
        );
        push(
            &mut args,
            &["-filter_complex", &graph, "-map", "[vout]", "-map", "0:a?"],
        );
    } else if kind != MediaKind::Audio
        && !(kind == MediaKind::Video && audio_output)
        && fmt != "gif"
    {
        let filters = filtros_de_imagem(kind, &fmt, &opts);
        if !filters.is_empty() {
            push(&mut args, &["-vf", &filters.join(",")]);
        }
    }
    if kind != MediaKind::Image && fmt != "gif" {
        let mut af: Vec<String> = Vec::new();
        if opts.reverse {
            af.push("areverse".into());
        }
        if opts.pitch_semitones.abs() > f64::EPSILON {
            // Pitch sem mudar a duração: sobe a taxa e compensa no tempo.
            let factor = 2f64.powf(opts.pitch_semitones.clamp(-12.0, 12.0) / 12.0);
            // `asetrate` só vale se a entrada já estiver em 48 kHz.
            af.push("aresample=48000".into());
            af.push(format!("asetrate=48000*{factor:.5}"));
            af.push("aresample=48000".into());
            af.push(atempo_chain(1.0 / factor));
        }
        if (opts.speed - 1.0).abs() > f64::EPSILON {
            af.push(atempo_chain(opts.speed));
        }
        if let Some(filter) = opts.audio_filter.ffmpeg_filter() {
            af.push(filter.to_string());
        }
        if opts.shitpost > 0 {
            // Áudio estourado/clipado e amostragem baixa.
            let gain = 6.0 + opts.shitpost as f64 / 5.0;
            af.push(format!("volume={gain:.1}dB"));
            af.push("alimiter=limit=0.85".into());
            af.push("aresample=11025".into());
            af.push("aresample=48000".into());
        }
        if opts.psychedelic {
            // Áudio acompanhando: pitch sobe em degraus ao longo do
            // arquivo (rubberband via asendcmd; sem o filtro no motor,
            // o ffmpeg avisa e a tarefa falha com o log, sem silêncio).
            let k = (opts.psychedelic_intensity.clamp(1, 100) as f64) / 50.0;
            let dur = opts.duration_secs.unwrap_or(20.0).max(2.0);
            let passos = 8;
            let mut cmds = String::new();
            for i in 0..=passos {
                let quando = dur * i as f64 / passos as f64;
                let pitch = 1.0 + 0.45 * k * (i as f64 / passos as f64);
                cmds.push_str(&format!("{quando:.2} rubberband pitch {pitch:.3};"));
            }
            af.push(format!("asendcmd=c='{cmds}'"));
            af.push("rubberband=pitch=1.0".into());
            // O vibrato do ffmpeg começa com 5 ms de memória não iniciada,
            // e às vezes sai um número inválido que derruba a conversão.
            // Um silêncio na frente ocupa esse começo e sai em seguida.
            af.push("adelay=1000S:all=1".into());
            af.push(format!(
                "vibrato=f={:.1}:d={:.2}",
                4.0 + 3.0 * k,
                (0.25 * k).min(0.8)
            ));
            af.push("atrim=start_sample=1000".into());
            af.push("asetpts=PTS-1000/SR/TB".into());
            af.push("aphaser=decay=0.55:speed=0.8".into());
            // Sem limitador no fim, bass boost + psicodélico gera
            // amostras NaN/Inf no ffmpeg 9.1 e o AAC recusa o arquivo.
            af.push("alimiter=limit=0.95".into());
        }
        if opts.loudnorm {
            af.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
            // O loudnorm devolve 192 kHz: em WAV e FLAC o arquivo
            // ficava quatro vezes maior.
            af.push("aresample=48000".into());
        }
        if !af.is_empty() {
            push(&mut args, &["-af", &af.join(",")]);
        }
    }
    if opts.strip_metadata {
        push(&mut args, &["-map_metadata", "-1"]);
    }

    let taxa_som = taxa_do_som(&opts);
    match (kind, fmt.as_str()) {
        // Vídeo -> GIF animado
        (MediaKind::Video, "gif") => {
            let mut efeitos = filtros_de_imagem(kind, &fmt, &opts).join(",");
            if !efeitos.is_empty() {
                efeitos.push(',');
            }
            push(
                &mut args,
                &[
                    "-vf",
                    &format!(
                        "{efeitos}fps={},scale={}:-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse",
                        opts.fps.unwrap_or(15),
                        opts.gif_width.unwrap_or(640)
                    ),
                    "-an",
                ],
            );
        }
        // Vídeo -> áudio (extração)
        (MediaKind::Video, "mp3" | "m4a" | "wav" | "flac" | "ogg") => {
            push(&mut args, &["-vn"]);
            audio_codec_args(&mut args, &fmt, opts);
        }
        // Vídeo -> vídeo
        (MediaKind::Video, _) => match fmt.as_str() {
            "webm" => push(
                &mut args,
                &[
                    "-c:v",
                    "libvpx-vp9",
                    "-crf",
                    quality.video_crf(),
                    "-b:v",
                    &opts
                        .video_bitrate_kbps
                        .or(opts.video_teto_kbps)
                        .map(|k| format!("{k}k"))
                        .unwrap_or_else(|| "0".to_string()),
                    "-pix_fmt",
                    "yuv420p",
                    "-deadline",
                    "realtime",
                    "-cpu-used",
                    "5",
                    "-c:a",
                    "libopus",
                    "-b:a",
                    &taxa_som,
                ],
            ),
            _ => push(
                &mut args,
                &[
                    "-c:v",
                    "libx264",
                    "-preset",
                    "medium",
                    "-crf",
                    quality.video_crf(),
                    "-pix_fmt",
                    "yuv420p",
                    AAC[0],
                    AAC[1],
                    AAC[2],
                    AAC[3],
                    "-b:a",
                    &taxa_som,
                    "-movflags",
                    "+faststart",
                ],
            ),
        },
        // Áudio -> áudio
        (MediaKind::Audio, _) => {
            push(&mut args, &["-vn"]);
            audio_codec_args(&mut args, &fmt, opts);
        }
        // GIF/imagem -> vídeo
        (MediaKind::Image, "mp4" | "webm") => {
            if fmt == "webm" {
                push(
                    &mut args,
                    &[
                        "-c:v",
                        "libvpx-vp9",
                        "-b:v",
                        "0",
                        "-crf",
                        quality.video_crf(),
                        "-pix_fmt",
                        "yuva420p",
                        "-an",
                    ],
                );
            } else {
                push(
                    &mut args,
                    &[
                        "-c:v",
                        "libx264",
                        "-preset",
                        "medium",
                        "-crf",
                        quality.video_crf(),
                        "-pix_fmt",
                        "yuv420p",
                        "-an",
                        "-movflags",
                        "+faststart",
                    ],
                );
            }
        }
        // Imagem -> imagem (inclui GIF estático/animado de entrada)
        _ => match fmt.as_str() {
            "jpg" => push(
                &mut args,
                &["-frames:v", "1", "-q:v", quality.image_qscale()],
            ),
            "webp" => push(
                &mut args,
                &[
                    "-frames:v",
                    "1",
                    "-c:v",
                    "libwebp",
                    "-quality",
                    quality.webp_quality(),
                ],
            ),
            "png" => push(&mut args, &["-frames:v", "1", "-c:v", "png"]),
            "bmp" => push(&mut args, &["-frames:v", "1", "-c:v", "bmp"]),
            "gif" => push(&mut args, &["-c:v", "gif"]),
            "tiff" => push(
                &mut args,
                &[
                    "-frames:v",
                    "1",
                    "-c:v",
                    "tiff",
                    "-compression_algo",
                    "deflate",
                ],
            ),
            "avif" => push(
                &mut args,
                &[
                    "-frames:v",
                    "1",
                    "-c:v",
                    "libaom-av1",
                    "-still-picture",
                    "1",
                    "-crf",
                    match quality {
                        Quality::High => "18",
                        Quality::Medium => "28",
                        Quality::Low => "40",
                    },
                    "-b:v",
                    "0",
                ],
            ),
            "ico" => push(
                &mut args,
                &[
                    "-frames:v",
                    "1",
                    "-pix_fmt",
                    "rgba",
                    "-c:v",
                    "png",
                    "-f",
                    "ico",
                ],
            ),
            _ => {}
        },
    }

    let degrade = opts.shitpost.max(opts.worsen);
    if degrade > 0 && kind == MediaKind::Video && !audio_output && fmt != "gif" {
        let kbps = (900i64 - degrade as i64 * 8).max(60);
        push(&mut args, &["-b:v", &format!("{kbps}k")]);
    }
    if let Some(kbps) = opts.video_bitrate_kbps {
        // Tamanho alvo: substitui o CRF por bitrate fixo com teto.
        let mut fixed: Vec<OsString> = Vec::new();
        let mut skip_next = false;
        for a in args.drain(..) {
            if skip_next {
                skip_next = false;
                continue;
            }
            if a == "-crf" && fmt != "webm" {
                skip_next = true;
                continue;
            }
            fixed.push(a);
        }
        args = fixed;
        if fmt != "webm" && kind == MediaKind::Video && !audio_output {
            // Com alvo de tamanho, a folga é a que `encaixar_no_alvo` descontou.
            let segundos = if opts.target_size_mb.is_some() { 1 } else { 2 };
            push(
                &mut args,
                &[
                    "-b:v",
                    &format!("{kbps}k"),
                    "-maxrate",
                    &format!("{kbps}k"),
                    "-bufsize",
                    &format!("{}k", kbps * segundos),
                ],
            );
        }
    }
    if let Some(kbps) = opts.video_teto_kbps {
        if kind == MediaKind::Video && !audio_output && !matches!(fmt.as_str(), "webm" | "gif") {
            let taxa = format!("{kbps}k");
            push(&mut args, &["-maxrate", &taxa, "-bufsize", &taxa]);
        }
    }
    push(&mut args, &["-progress", "pipe:1", "-nostats"]);
    args.push(output.as_os_str().into());
    args
}

/// Cadeia de filtros de vídeo e imagem: girar, espelhar, escala, fps e
/// efeitos. O GIF e o formato social têm tamanho próprio, o da moldura.
fn filtros_de_imagem(kind: MediaKind, fmt: &str, opts: &ConvertOptions) -> Vec<String> {
    let moldura = kind == MediaKind::Video && (fmt == "gif" || opts.social.size().is_some());
    let mut filters: Vec<String> = Vec::new();
    match opts.rotate_degrees % 360 {
        90 => filters.push("transpose=1".into()),
        180 => filters.push("hflip,vflip".into()),
        270 => filters.push("transpose=2".into()),
        _ => {}
    }
    if opts.flip_horizontal {
        filters.push("hflip".into());
    }
    if opts.flip_vertical {
        filters.push("vflip".into());
    }
    if kind == MediaKind::Video {
        if let Some(h) = opts.video_height.filter(|_| !moldura) {
            filters.push(format!("scale=-2:{h}"));
        }
        if let Some(fps) = opts.fps.filter(|_| fmt != "gif") {
            filters.push(format!("fps={fps}"));
        }
    }
    if kind == MediaKind::Image {
        if let Some(w) = opts.image_width {
            filters.push(format!("scale='min({w},iw)':-1"));
        }
    }
    if opts.reverse && kind == MediaKind::Video {
        filters.push("reverse".into());
    }
    if (opts.speed - 1.0).abs() > f64::EPSILON && kind == MediaKind::Video {
        filters.push(format!("setpts=PTS/{:.4}", opts.speed.clamp(0.25, 4.0)));
        // Sem fixar a grade, o vsync padrão do ffmpeg escolhe os quadros
        // com atraso de até dois quadros em relação ao som, e o atraso
        // varia com a versão do motor. O filtro fps arredonda cada
        // quadro para o instante mais próximo da grade da origem.
        filters.push("fps=source_fps".into());
    }
    if opts.denoise {
        filters.push("hqdn3d".into());
    }
    if opts.sharpen {
        filters.push("unsharp=5:5:1.0:5:5:0.0".into());
    }
    if let Some(h) = opts.upscale_height.filter(|_| !moldura) {
        // Ampliar com qualidade (protótipo medido): nitidez
        // adaptativa antes em vídeo (mesmo ganho, 1/3 do CPU),
        // depois em imagem; lanczos até a altura pedida, nunca
        // reduz quem já é maior. Não inventa detalhe.
        if kind == MediaKind::Video {
            filters.push(format!(
                "cas=strength=0.6,scale=-2:'max(ih,{h})':flags=lanczos"
            ));
        } else {
            filters.push(format!(
                "scale=-2:'max(ih,{h})':flags=lanczos,cas=strength=0.6"
            ));
        }
    }
    if opts.cores_girando && kind == MediaKind::Video {
        filters.push("hue=h='mod(t*90,360)':s=1.6".into());
    }
    if opts.psychedelic && kind == MediaKind::Video {
        // Progressivo: matiz gira cada vez mais rápido, saturação
        // sobe com o tempo, trilhas e deslocamento RGB acompanham
        // a intensidade escolhida.
        let k = (opts.psychedelic_intensity.clamp(1, 100) as f64) / 50.0;
        filters.push(format!(
            "hue=h='mod(t*{:.0}+t*t*{:.1},360)':s='min(1+0.10*t*{k:.2},2.6)'",
            55.0 * k,
            2.2 * k
        ));
        filters.push(format!(
            "lagfun=decay={:.2}",
            (0.72 + 0.2 * k.min(1.5)).min(0.96)
        ));
        let shift = (6.0 * k).round() as i64;
        if shift > 0 {
            filters.push(format!("rgbashift=rh={shift}:bh=-{shift}"));
        }
    }
    if fmt == "ico" {
        // ICO aceita no máximo 256x256; a interface avisa e o motor
        // encaixa mantendo a proporção em vez de falhar no fim.
        filters
            .push("scale='min(256,iw)':'min(256,ih)':force_original_aspect_ratio=decrease".into());
    }
    let degrade = opts.shitpost.max(opts.worsen);
    if degrade > 0 {
        // Resolução e fps caem com a intensidade; volta a escalar com
        // vizinho mais próximo para o artefato ficar visível.
        let width = (640i64 - degrade as i64 * 5).max(96);
        filters.push(format!("scale={width}:-2:flags=neighbor"));
        if kind == MediaKind::Video {
            let fps = (24i64 - degrade as i64 / 5).max(4);
            filters.push(format!("fps={fps}"));
        }
    }
    if matches!(fmt, "mp4" | "mkv" | "mov") && !moldura {
        // O H.264 recusa tamanho ímpar: apara um pixel, sem redimensionar.
        filters.push("crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0".into());
    }
    filters
}

/// Bitrate do som: o escolhido, ou o da qualidade.
fn taxa_do_som(opts: &ConvertOptions) -> String {
    let kbps = opts
        .audio_bitrate_kbps
        .unwrap_or_else(|| opts.quality.audio_kbps());
    format!("{kbps}k")
}

/// AAC pelo método `fast`. O padrão do ffmpeg 9.1 entra em laço infinito
/// com som simples depois de silêncio, como uma voz em mono a 192k, e a
/// conversão nunca termina.
pub(crate) const AAC: [&str; 4] = ["-c:a", "aac", "-aac_coder", "fast"];

fn audio_codec_args(args: &mut Vec<OsString>, fmt: &str, opts: ConvertOptions) {
    let bitrate = taxa_do_som(&opts);
    if fmt == "m4a" {
        args.extend(AAC.map(OsString::from));
    }
    let items: &[&str] = match fmt {
        "mp3" => &["-c:a", "libmp3lame", "-b:a", &bitrate],
        "m4a" => &["-b:a", &bitrate],
        "ogg" => &["-c:a", "libvorbis", "-b:a", &bitrate],
        "flac" => &["-c:a", "flac"],
        "wav" => &["-c:a", "pcm_s16le"],
        _ => &[],
    };
    for i in items {
        args.push((*i).into());
    }
}

/// Argumentos do yt-dlp para baixar `url` em `out_dir`.
/// `audio_only` extrai só o áudio em MP3 (requer ffmpeg).
/// `ffmpeg`, quando localizado, é passado em `--ffmpeg-location` para
/// juntar vídeo+áudio e extrair MP3 funcionarem mesmo fora do PATH
/// (caso do pacote portátil, com o motor ao lado do executável).
pub fn ytdlp_args(
    url: &str,
    out_dir: &Path,
    audio_only: bool,
    ffmpeg: Option<&Path>,
) -> Vec<OsString> {
    let template = out_dir.join("%(title).120B [%(id)s].%(ext)s");
    let mut args: Vec<OsString> = vec![
        // A configuração pessoal do yt-dlp pode trazer cookies, outra
        // pasta ou outro formato. Aqui vale só o que foi pedido.
        "--ignore-config".into(),
        "--no-overwrites".into(),
        "--no-playlist".into(),
        "--newline".into(),
        "--no-colors".into(),
        "-o".into(),
        template.as_os_str().into(),
    ];
    if let Some(ffmpeg) = ffmpeg {
        args.push("--ffmpeg-location".into());
        args.push(ffmpeg.as_os_str().into());
    }
    if audio_only {
        for i in ["-x", "--audio-format", "mp3", "--audio-quality", "0"] {
            args.push(i.into());
        }
    } else {
        for i in [
            "-f",
            "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/bv*+ba/b",
            "--merge-output-format",
            "mp4",
            // Fonte só em outro contêiner também sai em MP4.
            "--remux-video",
            "mp4",
        ] {
            args.push(i.into());
        }
    }
    args.push(url.into());
    args
}

// ---------------------------------------------------------------------------
// Parse de progresso
// ---------------------------------------------------------------------------

/// Lê uma linha `chave=valor` do `-progress` do ffmpeg e devolve o tempo
/// processado em segundos, quando a linha é `out_time_us`/`out_time_ms`.
/// (No ffmpeg, `out_time_ms` na verdade vem em microssegundos.)
pub fn parse_ffmpeg_progress_line(line: &str) -> Option<f64> {
    let (key, value) = line.trim().split_once('=')?;
    match key {
        "out_time_us" | "out_time_ms" => value.trim().parse::<f64>().ok().map(|us| us / 1e6),
        _ => None,
    }
}

/// Extrai a porcentagem de uma linha do yt-dlp, ex.:
/// `[download]  42.3% of ~10.00MiB at 1.00MiB/s ETA 00:05`.
pub fn parse_ytdlp_percent(line: &str) -> Option<f32> {
    let idx = line.find('%')?;
    let before = &line[..idx];
    let start = before
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|i| i + 1)
        .unwrap_or(0);
    before[start..].trim().parse::<f32>().ok()
}

// ---------------------------------------------------------------------------
// Localização dos motores
// ---------------------------------------------------------------------------

/// Pasta de dados do usuário onde o yt-dlp atualizável mora:
/// `%LOCALAPPDATA%\VertCraft` no Windows e
/// `$XDG_DATA_HOME/vertcraft` (ou `~/.local/share/vertcraft`) no Linux.
/// Fica fora da pasta do programa para a atualização funcionar mesmo
/// com o app instalado em pasta protegida.
pub fn user_tools_dir() -> PathBuf {
    user_tools_dir_from(
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
        &home_dir(),
    )
}

fn user_tools_dir_from(
    local_app_data: Option<PathBuf>,
    xdg_data_home: Option<PathBuf>,
    home: &Path,
) -> PathBuf {
    if let Some(dir) = local_app_data.filter(|d| !d.as_os_str().is_empty()) {
        return dir.join("VertCraft");
    }
    if let Some(dir) = xdg_data_home.filter(|d| !d.as_os_str().is_empty()) {
        return dir.join("vertcraft");
    }
    home.join(".local").join("share").join("vertcraft")
}

/// Nome do executável do yt-dlp na pasta do usuário, por sistema.
fn ytdlp_file_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

/// Caminho do yt-dlp atualizável na pasta do usuário.
pub fn user_ytdlp_path() -> PathBuf {
    user_tools_dir().join(ytdlp_file_name())
}

fn find_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let nome = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    dirs.iter().map(|d| d.join(&nome)).find(|c| executavel(c))
}

/// Existe e pode rodar. Um arquivo sem permissão de execução (extraído
/// por um gerenciador que perde o modo) não esconde o motor do sistema.
fn executavel(caminho: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(caminho).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    caminho.is_file()
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default()
}

/// Pasta de motores escolhida explicitamente nas Configurações
/// (opção avançada). Quando definida, ela é consultada primeiro;
/// sem ela, vale a busca normal (embutido ao lado do executável,
/// pasta do usuário para o yt-dlp e PATH).
static PASTA_MOTORES: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

pub fn selecionar_motores(dir: Option<PathBuf>) {
    if let Ok(mut pasta) = PASTA_MOTORES.write() {
        *pasta = dir;
    }
}

pub fn pasta_motores() -> Option<PathBuf> {
    PASTA_MOTORES.read().ok().and_then(|p| p.clone())
}

/// Procura um executável na pasta escolhida (se houver), ao lado do
/// binário do VertCraft (motor embutido) e depois no PATH.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = pasta_motores().into_iter().collect();
    dirs.extend(exe_dir());
    dirs.extend(path_dirs());
    find_in_dirs(name, &dirs)
}

/// Procura o yt-dlp nesta ordem: pasta escolhida nas Configurações
/// (opção avançada), pasta do usuário (cópia atualizável),
/// ao lado do executável (motor embutido no pacote) e depois no PATH.
pub fn find_ytdlp() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = pasta_motores().into_iter().collect();
    dirs.push(user_tools_dir());
    dirs.extend(exe_dir());
    dirs.extend(path_dirs());
    find_in_dirs("yt-dlp", &dirs)
}

/// Garante uma cópia do yt-dlp na pasta do usuário e devolve o caminho
/// dela. Se a cópia já existir, usa ela; senão copia o executável atual
/// (embutido ou do PATH) para lá, para o `-U` gravar em pasta gravável.
fn prepare_user_ytdlp(current: &Path, user_dir: &Path) -> Result<PathBuf, String> {
    let dest = user_dir.join(ytdlp_file_name());
    let same = match (std::fs::canonicalize(current), std::fs::canonicalize(&dest)) {
        (Ok(a), Ok(b)) => a == b,
        _ => current == dest,
    };
    if same || dest.is_file() {
        return Ok(dest);
    }
    std::fs::create_dir_all(user_dir)
        .map_err(|e| format!("Não foi possível criar a pasta do usuário para o yt-dlp: {e}"))?;
    std::fs::copy(current, &dest)
        .map_err(|e| format!("Não foi possível copiar o yt-dlp para a pasta do usuário: {e}"))?;
    Ok(dest)
}

/// No Windows, roda o motor sem abrir janela de console atrás do app.
fn sem_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Duração em segundos via ffprobe (para calcular a porcentagem).
pub fn probe_duration(input: &Path) -> Option<f64> {
    let ffprobe = find_tool("ffprobe")?;
    let mut comando = Command::new(ffprobe);
    sem_console(&mut comando);
    let out = comando
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(input)
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|d| *d > 0.0)
}

// ---------------------------------------------------------------------------
// Execução com progresso e cancelamento
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum JobOutcome {
    Done,
    Cancelled,
    Failed(String),
}

/// Roda um comando capturando stdout linha a linha (progresso) e stderr
/// (últimas linhas, para mensagem de erro). `on_line` recebe cada linha de
/// stdout e também de stderr (o yt-dlp escreve progresso em stdout, mas
/// avisos em stderr). Se `cancel` virar `true`, o processo é morto.
pub fn run_with_progress<F: FnMut(&str)>(
    program: &Path,
    args: &[OsString],
    cancel: &Arc<AtomicBool>,
    on_line: F,
) -> JobOutcome {
    rodar_alimentando(program, args, cancel, None::<fn(ChildStdin)>, on_line)
}

/// Igual a `run_with_progress`, com uma thread escrevendo na entrada
/// padrão do processo quando `alimentar` é dado.
fn rodar_alimentando<F, A>(
    program: &Path,
    args: &[OsString],
    cancel: &Arc<AtomicBool>,
    alimentar: Option<A>,
    mut on_line: F,
) -> JobOutcome
where
    F: FnMut(&str),
    A: FnOnce(ChildStdin) + Send + 'static,
{
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(if alimentar.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child: Child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return JobOutcome::Failed(format!(
                "Não foi possível iniciar {}: {e}",
                program.display()
            ))
        }
    };

    let stdin_thread = alimentar
        .zip(child.stdin.take())
        .map(|(alimentar, stdin)| std::thread::spawn(move || alimentar(stdin)));

    // stderr em thread separada para não travar o pipe.
    let stderr_tail = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let stderr_thread = child.stderr.take().map(|stderr| {
        let tail = Arc::clone(&stderr_tail);
        std::thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(mut t) = tail.lock() {
                    t.push(line);
                    if t.len() > 12 {
                        t.remove(0);
                    }
                }
            }
        })
    });

    // stdout lido em thread com canal, para o cancelamento responder mesmo
    // se o processo parar de emitir linhas.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let stdout_thread = child.stdout.take().map(|stdout| {
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            let mut byte = [0u8; 1];
            loop {
                match reader.read(&mut byte) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if byte[0] == b'\n' || byte[0] == b'\r' {
                            if !buf.is_empty() {
                                let line = String::from_utf8_lossy(&buf).into_owned();
                                buf.clear();
                                if tx.send(line).is_err() {
                                    return;
                                }
                            }
                        } else {
                            buf.push(byte[0]);
                        }
                    }
                }
            }
            if !buf.is_empty() {
                let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
            }
        })
    });

    let outcome = loop {
        if cancel.load(Ordering::Relaxed) {
            encerrar_arvore(&mut child);
            break JobOutcome::Cancelled;
        }
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(line) => on_line(&line),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => match child.try_wait() {
                Ok(Some(status)) => {
                    // Drena o que restou no canal.
                    while let Ok(line) = rx.try_recv() {
                        on_line(&line);
                    }
                    if status.success() {
                        break JobOutcome::Done;
                    } else {
                        let tail = stderr_tail.lock().map(|t| t.join("\n")).unwrap_or_default();
                        let msg = if tail.trim().is_empty() {
                            format!("O processo terminou com erro ({status}).")
                        } else {
                            tail
                        };
                        break JobOutcome::Failed(msg);
                    }
                }
                Ok(None) => continue,
                Err(e) => break JobOutcome::Failed(format!("Erro ao aguardar o processo: {e}")),
            },
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => match child.wait() {
                Ok(status) if status.success() => break JobOutcome::Done,
                Ok(status) => {
                    let tail = stderr_tail.lock().map(|t| t.join("\n")).unwrap_or_default();
                    break JobOutcome::Failed(if tail.trim().is_empty() {
                        format!("O processo terminou com erro ({status}).")
                    } else {
                        tail
                    });
                }
                Err(e) => break JobOutcome::Failed(format!("Erro ao aguardar o processo: {e}")),
            },
        }
    };

    if let Some(t) = stdout_thread {
        let _ = t.join();
    }
    if let Some(t) = stderr_thread {
        let _ = t.join();
    }
    if let Some(t) = stdin_thread {
        let _ = t.join();
    }
    outcome
}

/// Remove o arquivo parcial de uma tarefa cancelada ou que falhou.
///
/// No Windows, `taskkill /T /F` pode retornar antes de o ffmpeg encerrar
/// de fato e liberar o handle do arquivo; apagar na mesma hora falha com
/// violação de compartilhamento e o parcial ficava para trás (foi o que
/// derrubou o CI no Windows). Antivírus e indexador também seguram o
/// arquivo por instantes. Por isso a remoção insiste por alguns segundos
/// em vez de desistir na primeira tentativa.
pub(crate) fn remover_parcial(arquivo: &Path) {
    remover_com_paciencia(arquivo, Duration::from_secs(3), |caminho| {
        std::fs::remove_file(caminho)
    });
}

fn remover_com_paciencia(
    arquivo: &Path,
    paciencia: Duration,
    mut remover: impl FnMut(&Path) -> std::io::Result<()>,
) {
    let limite = std::time::Instant::now() + paciencia;
    loop {
        match remover(arquivo) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) if std::time::Instant::now() >= limite => return,
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Converte um arquivo chamando o ffmpeg, reportando progresso 0.0–1.0.
/// Imagens não têm duração: reporta 0 no início e 1 ao concluir.
pub fn convert_file<F: FnMut(f32)>(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    quality: Quality,
    cancel: &Arc<AtomicBool>,
    on_progress: F,
) -> JobOutcome {
    convert_file_with_options(
        ffmpeg,
        input,
        output,
        ConvertOptions {
            quality,
            ..Default::default()
        },
        cancel,
        on_progress,
    )
}

/// Como `convert_file`, com opções avançadas.
pub fn convert_file_with_options<F: FnMut(f32)>(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    opts: ConvertOptions,
    cancel: &Arc<AtomicBool>,
    mut on_progress: F,
) -> JobOutcome {
    #[allow(unused_mut)]
    let mut opts = opts;
    if let Some(parent) = output.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return JobOutcome::Failed(format!("Não foi possível criar a pasta de saída: {e}"));
        }
    }
    let duration = match detect_kind(input) {
        MediaKind::Video | MediaKind::Audio => probe_duration(input),
        _ => None,
    };
    if opts.duration_secs.is_none() {
        opts.duration_secs = duration;
    }
    // Mais lento dura mais: o alvo e o progresso contam a saída.
    let saida = duration.map(|d| d / opts.speed.clamp(0.25, 4.0));
    if let Some(saida) = saida {
        let bytes = input.metadata().map_or(u64::MAX, |m| m.len());
        let ja_cabe = opts
            .target_size_mb
            .is_some_and(|mb| bytes as f64 <= mb * 1e6);
        encaixar_no_alvo(&mut opts, detect_kind(input), ja_cabe, output, saida);
    }
    let args = ffmpeg_args_with_options(input, output, opts);
    on_progress(0.0);
    let outcome = run_with_progress(ffmpeg, &args, cancel, |line| {
        if let (Some(secs), Some(dur)) = (parse_ffmpeg_progress_line(line), saida) {
            on_progress((secs / dur).clamp(0.0, 0.99) as f32);
        }
    });
    match &outcome {
        JobOutcome::Done => on_progress(1.0),
        JobOutcome::Cancelled | JobOutcome::Failed(_) => {
            // Não deixa arquivo parcial para trás.
            remover_parcial(output);
        }
    }
    outcome
}

/// Encerra um processo e os que ele abriu. O yt-dlp empacotado abre outro
/// processo, e este abre o ffmpeg: encerrar só o primeiro deixava o
/// download seguindo escondido depois de cancelado.
fn encerrar_arvore(child: &mut Child) {
    let pid = child.id();
    #[cfg(windows)]
    {
        let mut comando = Command::new("taskkill");
        sem_console(&mut comando);
        let _ = comando
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(target_os = "linux")]
    {
        let abertos = descendentes(pid);
        if !abertos.is_empty() {
            let _ = Command::new("kill")
                .arg("-KILL")
                .args(abertos.iter().map(u32::to_string))
                .stderr(Stdio::null())
                .status();
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Processos abertos por `pid`, direta ou indiretamente.
#[cfg(target_os = "linux")]
fn descendentes(pid: u32) -> Vec<u32> {
    let pares: Vec<(u32, u32)> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let filho = e.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
            // "pid (nome) estado pai ...": o nome pode ter parênteses.
            let pai = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?;
            Some((filho, pai.parse().ok()?))
        })
        .collect();
    let mut achados = vec![pid];
    let mut i = 0;
    while i < achados.len() {
        let pai = achados[i];
        achados.extend(pares.iter().filter(|p| p.1 == pai).map(|p| p.0));
        i += 1;
    }
    achados.split_off(1)
}

/// Baixa mídia de uma URL chamando o yt-dlp, reportando progresso 0.0–1.0.
/// `ffmpeg` é o caminho do ffmpeg localizado (embutido ou do PATH),
/// repassado ao yt-dlp para juntar vídeo+áudio e extrair MP3.
pub fn download_url<F: FnMut(f32)>(
    ytdlp: &Path,
    ffmpeg: Option<&Path>,
    url: &str,
    out_dir: &Path,
    audio_only: bool,
    cancel: &Arc<AtomicBool>,
    on_progress: F,
) -> JobOutcome {
    executor::baixar(
        ytdlp,
        ffmpeg,
        url,
        out_dir,
        audio_only,
        None,
        cancel,
        on_progress,
    )
}

/// Abre uma pasta no gerenciador de arquivos do sistema.
pub fn open_folder(path: &Path) -> Result<(), String> {
    let programa = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut filho = Command::new(programa).arg(path).spawn().map_err(|e| {
        format!(
            "Não consegui abrir a pasta com o {programa} ({e}).\n\nSeus arquivos estão em {}",
            display_output_dir(&path.to_string_lossy())
        )
    })?;
    // Sem esperar o fim, o processo ficaria zumbi até o app fechar.
    std::thread::spawn(move || filho.wait());
    Ok(())
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Pasta padrão de saída: ~/Downloads/VertCraft (ou a home, se não houver).
pub fn default_output_dir() -> PathBuf {
    let home = home_dir();
    let downloads = std::fs::read_to_string(pasta_config(&home).join("user-dirs.dirs"))
        .ok()
        .and_then(|texto| downloads_do_xdg(&texto, &home))
        .unwrap_or_else(|| home.join("Downloads"));
    if downloads.is_dir() {
        downloads.join("VertCraft")
    } else {
        home.join("VertCraft")
    }
}

/// `$XDG_CONFIG_HOME` ou `~/.config`.
fn pasta_config(home: &Path) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.has_root())
        .unwrap_or_else(|| home.join(".config"))
}

/// Pasta de downloads do sistema em `user-dirs.dirs`: ela muda de nome
/// com o idioma ("Transferências", "Téléchargements").
fn downloads_do_xdg(texto: &str, home: &Path) -> Option<PathBuf> {
    let valor = texto
        .lines()
        .find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?
        .trim()
        .trim_matches('"');
    let pasta = match valor.strip_prefix("$HOME") {
        Some(resto) => home.join(resto.trim_start_matches('/')),
        None => PathBuf::from(valor),
    };
    // Apontar para a própria home quer dizer "sem pasta de downloads".
    (pasta.has_root() && pasta != home).then_some(pasta)
}

/// Abrevia a home como `~` para exibição (não expõe o caminho pessoal
/// em capturas de tela nem no arquivo de configurações).
pub fn abbreviate_home(path: &str, home: &Path) -> String {
    let home_str = home.to_string_lossy();
    if home_str.is_empty() || home_str == "." {
        return path.to_string();
    }
    if path == home_str {
        return "~".to_string();
    }
    for sep in ['/', '\\'] {
        let prefix = format!("{home_str}{sep}");
        if let Some(rest) = path.strip_prefix(&prefix) {
            return format!("~{sep}{rest}");
        }
    }
    path.to_string()
}

/// Forma de exibição da pasta de saída, com a home abreviada.
pub fn display_output_dir(path: &str) -> String {
    abbreviate_home(path, &home_dir())
}

/// Expande `~` de volta para a home na hora de usar o caminho.
pub fn expand_home(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        return home.to_path_buf();
    }
    for sep in ['/', '\\'] {
        let prefix = format!("~{sep}");
        if let Some(rest) = path.strip_prefix(&prefix) {
            return home.join(rest);
        }
    }
    PathBuf::from(path)
}

/// Caminho real da pasta de saída a partir da forma exibida/editada.
pub fn expand_output_dir(path: &str) -> PathBuf {
    expand_home(path.trim(), &home_dir())
}

// ---------------------------------------------------------------------------
// Edição rápida: cortar, mutar, trocar áudio (mesma fila, sem exportação)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EditOptions {
    /// Início do corte em segundos (None = começo).
    pub trim_start: Option<f64>,
    /// Fim do corte em segundos (None = até o fim).
    pub trim_end: Option<f64>,
    /// Corte preciso com reencode. Sem isso, corte rápido sem reencode,
    /// que encaixa no keyframe mais próximo.
    pub precise: bool,
    pub mute: bool,
    /// Arquivo de áudio que substitui o original.
    pub replace_audio: Option<PathBuf>,
    /// Sincronia do novo áudio em segundos (positivo atrasa, negativo adianta).
    pub audio_offset_secs: f64,
    /// Volume do novo áudio (1.0 = original).
    pub audio_volume: f64,
    /// Manter o áudio original baixo por baixo do novo.
    pub keep_original_quiet: bool,
    /// Curva de velocidade do CapCutzinho (exporta em MP4 reencodado).
    pub curva: Option<Curva>,
    /// Tira os metadados da saída. Sozinho não conta como edição.
    pub strip_metadata: bool,
}

/// Para onde vai o vídeo editado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Destino<'a> {
    /// MP4 pronto, como sai da edição rápida.
    Arquivo(&'a Path),
    /// Imagem e som crus pela saída padrão, para a conversão continuar
    /// sem perder qualidade nem ocupar disco.
    Cano { so_som: bool },
}

impl Destino<'_> {
    /// Fim dos argumentos: codecs do arquivo e para onde ele vai.
    fn fechar(self, args: &mut Vec<OsString>, codecs: &[&str], sem_metadados: bool) {
        let mut por = |itens: &[&str]| args.extend(itens.iter().map(OsString::from));
        match self {
            Destino::Arquivo(_) => por(codecs),
            Destino::Cano { .. } => por(&[
                "-c:v",
                "rawvideo",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "pcm_s16le",
            ]),
        }
        if sem_metadados {
            por(&["-map_metadata", "-1"]);
        }
        match self {
            Destino::Arquivo(saida) => {
                por(&["-progress", "pipe:1", "-nostats"]);
                args.push(saida.as_os_str().into());
            }
            Destino::Cano { .. } => por(&["-v", "error", "-f", "nut", "pipe:1"]),
        }
    }
}

impl EditOptions {
    pub fn is_active(&self) -> bool {
        self.trim_start.is_some()
            || self.trim_end.is_some()
            || self.mute
            || self.replace_audio.is_some()
            || self.curva.is_some()
    }
}

/// Entrada da trilha nova: atraso positivo segura o começo, negativo
/// pula o começo da trilha.
fn args_trilha(audio: &Path, atraso: f64) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    if atraso < 0.0 {
        args.push("-ss".into());
        args.push(format!("{:.3}", -atraso).into());
    }
    args.push("-i".into());
    args.push(audio.as_os_str().into());
    args
}

/// Atraso e volume da trilha nova. O atraso é silêncio de verdade: só com
/// o relógio deslocado ele sumia na mistura e nos arquivos de áudio.
fn filtro_trilha(edit: &EditOptions) -> String {
    let volume = if edit.audio_volume > 0.0 {
        edit.audio_volume
    } else {
        1.0
    };
    if edit.audio_offset_secs > 0.0 {
        let ms = edit.audio_offset_secs * 1000.0;
        format!("adelay={ms:.0}:all=1,volume={volume:.2}")
    } else {
        format!("volume={volume:.2}")
    }
}

/// Argumentos do ffmpeg para a edição rápida de um vídeo.
pub fn ffmpeg_edit_args(input: &Path, output: &Path, edit: &EditOptions) -> Vec<OsString> {
    args_da_edicao(input, Destino::Arquivo(output), edit)
}

fn args_da_edicao(input: &Path, destino: Destino, edit: &EditOptions) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-hide_banner".into(), "-nostdin".into(), "-y".into()];
    let push = |args: &mut Vec<OsString>, items: &[&str]| {
        for i in items {
            args.push((*i).into());
        }
    };
    // O corte vem antes do -i. Copiando, encaixa no keyframe; com
    // reencode o ffmpeg decodifica dali até o quadro exato. Depois do -i
    // ele cortaria também o começo da trilha nova.
    if let Some(start) = edit.trim_start {
        push(&mut args, &["-ss", &format!("{start:.3}")]);
    }
    push(&mut args, &["-i"]);
    args.push(input.as_os_str().into());
    if let Some(audio) = &edit.replace_audio {
        args.extend(args_trilha(audio, edit.audio_offset_secs));
    }
    if let Some(end) = edit.trim_end {
        let duration = match edit.trim_start {
            Some(start) if end > start => end - start,
            _ => end,
        };
        push(&mut args, &["-t", &format!("{duration:.3}")]);
    }

    let cano = matches!(destino, Destino::Cano { .. });
    let reencode = edit.precise || edit.replace_audio.is_some();
    if destino == (Destino::Cano { so_som: true }) {
        push(&mut args, &["-vn"]);
    } else if cano {
        push(&mut args, &["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]);
    } else if reencode {
        push(
            &mut args,
            &[
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "20",
                "-pix_fmt",
                "yuv420p",
                // O x264 em 4:2:0 recusa largura ou altura ímpar.
                "-vf",
                "scale=trunc(iw/2)*2:trunc(ih/2)*2",
            ],
        );
    } else {
        push(&mut args, &["-c:v", "copy"]);
    }

    if edit.mute {
        push(&mut args, &["-an"]);
    } else if edit.replace_audio.is_some() {
        let trilha = filtro_trilha(edit);
        if edit.keep_original_quiet {
            // normalize=0: sem isso o amix corta os dois volumes pela
            // metade e "1.0" deixa de ser o volume original da trilha.
            let graph = format!(
                "[0:a:0]volume=0.15[orig];[1:a:0]{trilha}[novo];[orig][novo]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[aout]"
            );
            push(&mut args, &["-filter_complex", &graph]);
            if destino != (Destino::Cano { so_som: true }) {
                push(&mut args, &["-map", "0:v:0"]);
            }
            push(&mut args, &["-map", "[aout]"]);
        } else {
            if destino != (Destino::Cano { so_som: true }) {
                push(&mut args, &["-map", "0:v:0"]);
            }
            let filtro = format!("{trilha},apad");
            push(&mut args, &["-map", "1:a:0", "-af", &filtro]);
        }
        // Com o fim já marcado, `-t` basta. O `-shortest` guardaria dez
        // segundos de imagem crua na memória.
        if !cano {
            push(&mut args, &AAC);
            push(&mut args, &["-b:a", "192k", "-shortest"]);
        } else if edit.trim_end.is_none() {
            push(&mut args, &["-shortest"]);
        }
    } else if cano {
        // O som cru é decidido no fim, com a imagem.
    } else if reencode {
        push(&mut args, &AAC);
        push(&mut args, &["-b:a", "192k"]);
    } else {
        push(&mut args, &["-c:a", "copy"]);
    }

    destino.fechar(&mut args, &[], edit.strip_metadata);
    args
}

/// Edição conferida contra o vídeo: tudo que falta para montar o comando.
pub(crate) struct Preparada {
    pub edit: EditOptions,
    pub origem: Streams,
    pub inicio: f64,
    pub fim: Option<f64>,
    /// Quanto dura o vídeo editado, em segundos.
    pub duracao: Option<f64>,
}

/// Escreve o som acelerado pela curva na entrada do ffmpeg.
pub(crate) type Alimentador = Box<dyn FnOnce(ChildStdin) + Send>;

impl Preparada {
    pub fn nova(input: &Path, edit: &EditOptions) -> Result<Self, String> {
        let origem = probe_streams(input).unwrap_or_default();
        let total = origem.duracao.or_else(|| probe_duration(input));
        let mut edit = edit.clone();
        if !origem.tem_audio {
            // Sem som original não há o que manter baixo sob a trilha nova.
            edit.keep_original_quiet = false;
        }
        if edit.replace_audio.is_some() && edit.trim_end.is_none() {
            // Trilha nova curta completa com silêncio até o fim do vídeo.
            edit.trim_end = total;
        }
        let inicio = edit.trim_start.unwrap_or(0.0).max(0.0);
        let fim = match (edit.trim_end, total) {
            (Some(fim), Some(d)) => Some(fim.min(d)),
            (fim, d) => fim.or(d),
        };
        let duracao = match edit.curva.take() {
            Some(curva) => {
                let Some(fim) = fim.filter(|f| *f > inicio) else {
                    return Err(
                        "Não consegui ler a duração deste vídeo para aplicar a curva.".into(),
                    );
                };
                let curva = curva.normalizada(total.unwrap_or(fim));
                let duracao = curva.duracao_saida(inicio, fim).max(0.1);
                edit.curva = Some(curva);
                Some(duracao)
            }
            None => fim.map(|f| (f - inicio).max(0.1)),
        };
        Ok(Self {
            edit,
            origem,
            inicio,
            fim,
            duracao,
        })
    }

    /// Argumentos da edição e quem alimenta o som dela, se precisar.
    pub fn comando(
        &self,
        ffmpeg: &Path,
        input: &Path,
        destino: Destino,
    ) -> (Vec<OsString>, Option<Alimentador>) {
        let (Some(curva), Some(fim)) = (&self.edit.curva, self.fim) else {
            return (args_da_edicao(input, destino, &self.edit), None);
        };
        let janela = exportar_curva::Janela {
            inicio: self.inicio,
            fim,
        };
        let args =
            exportar_curva::args_da_curva(input, destino, curva, &self.edit, &self.origem, janela);
        let som = exportar_curva::usa_som_original(&self.edit, &self.origem).then(|| {
            Box::new(exportar_curva::alimentador(ffmpeg, input, curva, janela)) as Alimentador
        });
        (args, som)
    }

    /// O vídeo editado sai com som?
    pub fn tem_som(&self) -> bool {
        !self.edit.mute && (self.origem.tem_audio || self.edit.replace_audio.is_some())
    }
}

/// Edita um vídeo (cortar/mutar/trocar áudio) com progresso e cancelamento.
pub fn edit_video<F: FnMut(f32)>(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    edit: &EditOptions,
    cancel: &Arc<AtomicBool>,
    mut on_progress: F,
) -> JobOutcome {
    if let Some(parent) = output.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return JobOutcome::Failed(format!("Não foi possível criar a pasta de saída: {e}"));
        }
    }
    let edicao = match Preparada::nova(input, edit) {
        Ok(edicao) => edicao,
        Err(e) => return JobOutcome::Failed(e),
    };
    on_progress(0.0);
    let (args, som) = edicao.comando(ffmpeg, input, Destino::Arquivo(output));
    let outcome = rodar_alimentando(ffmpeg, &args, cancel, som, |line| {
        if let (Some(secs), Some(dur)) = (parse_ffmpeg_progress_line(line), edicao.duracao) {
            on_progress((secs / dur).clamp(0.0, 0.99) as f32);
        }
    });
    match &outcome {
        JobOutcome::Done => on_progress(1.0),
        JobOutcome::Cancelled | JobOutcome::Failed(_) => {
            remover_parcial(output);
        }
    }
    outcome
}

// ---------------------------------------------------------------------------
// Prévia do download (yt-dlp --dump-json) e configurações persistentes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct DownloadPreview {
    pub title: String,
    pub duration_secs: Option<f64>,
    /// Alturas de vídeo disponíveis (ex.: 1080, 720), da maior para a menor.
    pub heights: Vec<u32>,
}

impl DownloadPreview {
    pub fn duration_label(&self) -> String {
        match self.duration_secs {
            Some(d) => {
                let d = d as u64;
                if d >= 3600 {
                    format!("{}:{:02}:{:02}", d / 3600, (d % 3600) / 60, d % 60)
                } else {
                    format!("{}:{:02}", d / 60, d % 60)
                }
            }
            None => "duração desconhecida".to_string(),
        }
    }
}

pub fn ytdlp_preview_args(url: &str) -> Vec<OsString> {
    vec![
        "--no-playlist".into(),
        "--dump-single-json".into(),
        "--no-warnings".into(),
        url.into(),
    ]
}

fn json_string_field(json: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\":");
    let start = json.find(&needle)? + needle.len();
    let rest = json[start..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    texto_json(rest)
}

/// Lê o texto JSON entre aspas do começo de `s`. O yt-dlp escreve acentos
/// e emojis como `\uXXXX`, os emojis em dois pedaços.
pub(crate) fn texto_json(s: &str) -> Option<String> {
    let mut unidades: Vec<u16> = Vec::new();
    let mut chars = s.strip_prefix('"')?.chars();
    let mut buf = [0u16; 2];
    while let Some(c) = chars.next() {
        let c = match c {
            '"' => return Some(String::from_utf16_lossy(&unidades)),
            '\\' => match chars.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' | 'f' => ' ',
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    unidades.push(u16::from_str_radix(&hex, 16).ok()?);
                    continue;
                }
                outro => outro,
            },
            outro => outro,
        };
        unidades.extend_from_slice(c.encode_utf16(&mut buf));
    }
    None
}

fn json_number_field(json: &str, field: &str) -> Option<f64> {
    let needle = format!("\"{field}\":");
    let start = json.find(&needle)? + needle.len();
    let rest = json[start..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Parse mínimo do JSON do yt-dlp (sem dependência de serde): título,
/// duração e alturas disponíveis nos formatos.
pub fn parse_ytdlp_preview(json: &str) -> Option<DownloadPreview> {
    let title = json_string_field(json, "title")?;
    let duration_secs = json_number_field(json, "duration");
    let mut heights: Vec<u32> = Vec::new();
    let mut rest = json;
    while let Some(pos) = rest.find("\"height\":") {
        rest = &rest[pos + 9..];
        let trimmed = rest.trim_start();
        let end = trimmed
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(trimmed.len());
        if let Ok(h) = trimmed[..end].parse::<u32>() {
            if h > 0 && !heights.contains(&h) {
                heights.push(h);
            }
        }
    }
    heights.sort_unstable_by(|a, b| b.cmp(a));
    Some(DownloadPreview {
        title,
        duration_secs,
        heights,
    })
}

/// Busca a prévia de uma URL com o yt-dlp (bloqueante; rode em thread).
pub fn fetch_preview(ytdlp: &Path, url: &str) -> Result<DownloadPreview, String> {
    let mut comando = Command::new(ytdlp);
    sem_console(&mut comando);
    let out = comando
        .arg("--ignore-config")
        .args(ytdlp_preview_args(url))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Não foi possível iniciar o yt-dlp: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().last().unwrap_or("erro desconhecido");
        return Err(format!("Não foi possível ler o link: {last}"));
    }
    let json = String::from_utf8_lossy(&out.stdout);
    parse_ytdlp_preview(&json).ok_or_else(|| "Resposta inesperada do yt-dlp.".to_string())
}

/// Atualiza o yt-dlp na cópia da pasta do usuário, nunca na pasta do
/// programa. Bloqueante; rode em thread.
///
/// No Windows copia o embutido para lá e roda `yt-dlp -U`. No Linux o
/// yt-dlp costuma vir da distro, e esse recusa o `-U` ("use o seu
/// gerenciador de pacotes"): aí baixa o programa oficial.
pub fn update_ytdlp(ytdlp: Option<&Path>) -> Result<String, String> {
    if cfg!(target_os = "linux") && !programa_nativo(&user_ytdlp_path()) {
        let nome = match std::env::consts::ARCH {
            "x86_64" => "yt-dlp_linux",
            "aarch64" => "yt-dlp_linux_aarch64",
            _ => {
                return Err("Não há yt-dlp oficial para este processador. Use o da distro.".into())
            }
        };
        return baixar_ytdlp(nome, &user_ytdlp_path());
    }
    let ytdlp = ytdlp.ok_or("Não encontrei o yt-dlp para atualizar.")?;
    let user_copy = prepare_user_ytdlp(ytdlp, &user_tools_dir())?;
    let mut comando = Command::new(&user_copy);
    sem_console(&mut comando);
    let out = comando
        .arg("-U")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Não foi possível iniciar o yt-dlp: {e}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let last = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .next_back()
        .unwrap_or("sem resposta")
        .to_string();
    if out.status.success() {
        Ok(last)
    } else {
        Err(last)
    }
}

/// Executável compilado (ELF), que se atualiza sozinho. O yt-dlp da
/// distro é um script que depende do Python do sistema.
fn programa_nativo(caminho: &Path) -> bool {
    use std::io::Read;
    let mut inicio = [0u8; 4];
    std::fs::File::open(caminho)
        .and_then(|mut f| f.read_exact(&mut inicio))
        .is_ok()
        && inicio == *b"\x7fELF"
}

/// Baixa o yt-dlp oficial, confere o SHA-256 publicado e só então
/// troca a cópia do usuário.
fn baixar_ytdlp(nome: &str, destino: &Path) -> Result<String, String> {
    const ORIGEM: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
    let somas = atualizacao::ler_texto(&format!("{ORIGEM}/SHA2-256SUMS"))?;
    let hash = atualizacao::hash_esperado(&somas, nome)
        .ok_or("A lista de conferência do yt-dlp não traz este arquivo.")?;
    let novo = destino.with_file_name("yt-dlp-novo");
    let cancelar = std::sync::atomic::AtomicBool::new(false);
    atualizacao::baixar(&format!("{ORIGEM}/{nome}"), &novo, &cancelar, |_| {})?;
    let trocar = || {
        if !atualizacao::conferir_arquivo(&novo, &hash) {
            return Err("O yt-dlp baixado não bate com o hash publicado. Tente de novo.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&novo, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("Não consegui liberar o yt-dlp para execução: {e}"))?;
            let teste = Command::new(&novo).arg("--version").output();
            if !teste.is_ok_and(|t| t.status.success()) {
                return Err(
                    "O yt-dlp oficial não roda neste sistema. Atualize pela distro.".into(),
                );
            }
        }
        std::fs::rename(&novo, destino)
            .map_err(|e| format!("Não consegui trocar o yt-dlp: {e}"))?;
        Ok("yt-dlp oficial baixado e conferido.".to_string())
    };
    let resultado = trocar();
    if resultado.is_err() {
        let _ = std::fs::remove_file(&novo);
    }
    resultado
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub out_dir: String,
    pub quality: Quality,
    pub audio_only: bool,
    pub strip_metadata: bool,
    /// Pasta de motores escolhida (opção avançada); vazia = busca normal.
    pub motores_dir: String,
    /// Verificar atualização do app ao abrir (auto-update).
    pub verificar_atualizacoes: bool,
    /// Prévia leve: teto de 854x480 no preview interno.
    pub previa_leve: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            out_dir: display_output_dir(&default_output_dir().to_string_lossy()),
            quality: Quality::Medium,
            audio_only: false,
            strip_metadata: false,
            motores_dir: String::new(),
            verificar_atualizacoes: true,
            previa_leve: true,
        }
    }
}

pub fn settings_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("VertCraft").join("config.txt");
    }
    pasta_config(&home_dir())
        .join("vertcraft")
        .join("config.txt")
}

/// Até a 0.4.0 o Linux gravava sempre em `~/.config`, mesmo com
/// `XDG_CONFIG_HOME` definido: quem vem de lá não perde as preferências.
fn ler_config() -> Option<String> {
    let antigo = home_dir().join(".config/vertcraft/config.txt");
    std::fs::read_to_string(settings_path())
        .or_else(|e| {
            if cfg!(windows) {
                Err(e)
            } else {
                std::fs::read_to_string(antigo)
            }
        })
        .ok()
}

pub fn load_settings() -> Settings {
    let mut settings = Settings::default();
    if let Some(text) = ler_config() {
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') {
                match key.trim() {
                    "pasta_saida" => settings.out_dir = display_output_dir(value.trim()),
                    "qualidade" => {
                        settings.quality = match value.trim() {
                            "alta" => Quality::High,
                            "leve" => Quality::Low,
                            _ => Quality::Medium,
                        }
                    }
                    "somente_audio" => settings.audio_only = value.trim() == "sim",
                    "remover_metadados" => settings.strip_metadata = value.trim() == "sim",
                    "pasta_motores" => settings.motores_dir = value.trim().to_string(),
                    "verificar_atualizacoes" => {
                        settings.verificar_atualizacoes = value.trim() != "nao"
                    }
                    "previa_leve" => settings.previa_leve = value.trim() != "nao",
                    _ => {}
                }
            }
        }
    }
    settings
}

pub fn save_settings(settings: &Settings) {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let quality = match settings.quality {
        Quality::High => "alta",
        Quality::Medium => "equilibrado",
        Quality::Low => "leve",
    };
    let text =
        format!(
        "pasta_saida={}\nqualidade={}\nsomente_audio={}\nremover_metadados={}\npasta_motores={}\nverificar_atualizacoes={}\nprevia_leve={}\n",
        display_output_dir(&settings.out_dir),
        quality,
        if settings.audio_only { "sim" } else { "nao" },
        if settings.strip_metadata { "sim" } else { "nao" },
        settings.motores_dir,
        if settings.verificar_atualizacoes { "sim" } else { "nao" },
        if settings.previa_leve { "sim" } else { "nao" }
    );
    let _ = std::fs::write(path, text);
}

// ---------------------------------------------------------------------------
// Sondagem de streams, suporte do motor e publicação exclusiva
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Streams {
    pub duracao: Option<f64>,
    /// Tamanho como o vídeo aparece na tela, já com a rotação do celular.
    pub largura: u32,
    pub altura: u32,
    /// Largura de um pixel em relação à altura (1 = pixel quadrado).
    pub aspecto_pixel: f64,
    /// Quadros por segundo da origem, como fração.
    pub fps: Option<(u32, u32)>,
    pub tem_audio: bool,
    pub tem_video: bool,
    pub codec_video: Option<String>,
    pub codec_audio: Option<String>,
    /// Etiquetas de cor da origem, na forma das opções do ffmpeg.
    pub cor: Vec<(&'static str, String)>,
}

/// Sonda duração, dimensões e presença de áudio/vídeo via ffprobe.
pub fn probe_streams(input: &Path) -> Option<Streams> {
    let ffprobe = find_tool("ffprobe")?;
    let mut comando = Command::new(ffprobe);
    sem_console(&mut comando);
    let out = comando
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,sample_aspect_ratio,\
             avg_frame_rate,r_frame_rate,color_range,color_space,\
             color_transfer,color_primaries:stream_disposition=attached_pic:\
             stream_tags=rotate:stream_side_data=rotation:format=duration",
            "-of",
            "default",
        ])
        .arg(input)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut streams = ler_streams(&String::from_utf8_lossy(&out.stdout));
    if streams.duracao.is_none()
        && matches!(detect_kind(input), MediaKind::Video | MediaKind::Audio)
    {
        streams.duracao = medir_duracao(input);
    }
    Some(streams)
}

/// Lê o arquivo até o fim, sem decodificar. Gravações feitas no
/// navegador (webm) costumam vir sem a duração escrita.
fn medir_duracao(input: &Path) -> Option<f64> {
    let mut comando = Command::new(find_tool("ffmpeg")?);
    sem_console(&mut comando);
    let out = comando
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(input)
        .args(["-c", "copy", "-f", "null", "-progress", "pipe:1", "-"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(parse_ffmpeg_progress_line)
        .next_back()
        .filter(|d| *d > 0.0)
}

fn fracao(texto: &str, separador: char) -> Option<(u32, u32)> {
    let (n, d) = texto.split_once(separador)?;
    let (n, d) = (n.parse().ok()?, d.parse().ok()?);
    (n > 0 && d > 0).then_some((n, d))
}

/// Interpreta a saída `default` do ffprobe. Vale a primeira faixa de
/// vídeo de verdade: capa de música e miniatura embutida não contam.
fn ler_streams(texto: &str) -> Streams {
    let mut s = Streams {
        aspecto_pixel: 1.0,
        ..Default::default()
    };
    let mut campos: Vec<(&str, &str)> = Vec::new();
    for linha in texto.lines().map(str::trim) {
        match linha {
            "[STREAM]" | "[FORMAT]" => campos.clear(),
            "[/FORMAT]" => {
                s.duracao = campos
                    .iter()
                    .find(|(k, _)| *k == "duration")
                    .and_then(|(_, v)| v.parse().ok())
                    .filter(|d: &f64| d.is_finite() && *d > 0.0);
            }
            "[/STREAM]" => {
                let campo = |nome: &str| {
                    campos
                        .iter()
                        .find(|(k, _)| *k == nome)
                        .map(|(_, v)| *v)
                        .unwrap_or("")
                };
                let codec = Some(campo("codec_name").to_string()).filter(|c| !c.is_empty());
                let capa = campo("DISPOSITION:attached_pic") == "1";
                match campo("codec_type") {
                    "audio" if !s.tem_audio => {
                        s.tem_audio = true;
                        s.codec_audio = codec;
                    }
                    "video" if !s.tem_video && !capa => {
                        s.tem_video = true;
                        s.codec_video = codec;
                        s.largura = campo("width").parse().unwrap_or(0);
                        s.altura = campo("height").parse().unwrap_or(0);
                        s.fps = fracao(campo("avg_frame_rate"), '/')
                            .or_else(|| fracao(campo("r_frame_rate"), '/'))
                            .filter(|(n, d)| (1..=240).contains(&(n / d)));
                        // O RGB vira YUV na edição: as etiquetas dele não valem.
                        let rgb = campo("color_space") == "gbr";
                        s.cor = [
                            ("-color_range", "color_range"),
                            ("-colorspace", "color_space"),
                            ("-color_trc", "color_transfer"),
                            ("-color_primaries", "color_primaries"),
                        ]
                        .into_iter()
                        .map(|(opcao, nome)| (opcao, campo(nome).to_string()))
                        .filter(|(_, v)| !rgb && !matches!(v.as_str(), "" | "unknown" | "reserved"))
                        .collect();
                        if let Some((n, d)) = fracao(campo("sample_aspect_ratio"), ':') {
                            s.aspecto_pixel = n as f64 / d as f64;
                        }
                        let giro: f64 = campo("rotation")
                            .parse()
                            .or_else(|_| campo("TAG:rotate").parse())
                            .unwrap_or(0.0);
                        if (giro.abs() as i64 / 90) % 2 == 1 {
                            std::mem::swap(&mut s.largura, &mut s.altura);
                            s.aspecto_pixel = 1.0 / s.aspecto_pixel;
                        }
                    }
                    _ => {}
                }
            }
            _ => campos.extend(linha.split_once('=')),
        }
    }
    s
}

/// O motor presente tem este encoder? (AVIF/TIFF/ICO dependem do build.)
/// A resposta é guardada por processo: o motor não muda com o app aberto.
pub fn encoder_suportado(nome: &str) -> bool {
    use std::sync::OnceLock;
    static LISTA: OnceLock<String> = OnceLock::new();
    let lista = LISTA.get_or_init(|| {
        let Some(ff) = find_tool("ffmpeg") else {
            return String::new();
        };
        let mut comando = Command::new(ff);
        sem_console(&mut comando);
        comando
            .args(["-hide_banner", "-encoders"])
            .stdin(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    });
    lista
        .lines()
        .any(|l| l.split_whitespace().nth(1) == Some(nome))
}

/// Formatos de saída de imagem que o motor presente realmente entrega.
/// TIFF/AVIF/ICO só aparecem quando o encoder existe no ffmpeg da
/// pessoa; os demais são do caminho clássico.
pub fn formatos_imagem_suportados() -> Vec<&'static str> {
    output_formats(MediaKind::Image)
        .iter()
        .copied()
        .filter(|f| match *f {
            "tiff" => encoder_suportado("tiff"),
            "avif" => encoder_suportado("libaom-av1"),
            "ico" => encoder_suportado("png"),
            _ => true,
        })
        .collect()
}

/// Publica `arquivo` em `pasta` com o nome de `nome_base` + `fmt`, sem
/// nunca sobrescrever: link físico quando o sistema de arquivos
/// permite, senão cópia com criação exclusiva. Colisão vira " (1)".
pub fn publicar_exclusivo(
    arquivo: &Path,
    pasta: &Path,
    nome_base: &Path,
    fmt: &str,
) -> Result<PathBuf, String> {
    loop {
        let destino = output_path(nome_base, pasta, fmt);
        match std::fs::hard_link(arquivo, &destino) {
            Ok(()) => return Ok(destino),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if !destino.exists() {
                    return Err("Nome reservado. Escolha outra pasta de saída.".into());
                }
            }
            Err(_) => {
                let mut origem = std::fs::File::open(arquivo)
                    .map_err(|e| format!("Não foi possível ler o resultado: {e}"))?;
                match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&destino)
                {
                    Ok(mut novo) => {
                        std::io::copy(&mut origem, &mut novo).map_err(|e| {
                            let _ = std::fs::remove_file(&destino);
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

/// Argumentos para a prévia sonora: trecho curto já com velocidade,
/// pitch e filtro aplicados, PCM cru por pipe para o backend de áudio.
pub fn ffmpeg_previa_audio_args(
    input: &Path,
    inicio: f64,
    segundos: f64,
    opts: ConvertOptions,
) -> Vec<OsString> {
    let mut af: Vec<String> = Vec::new();
    if opts.reverse {
        af.push("areverse".into());
    }
    if opts.pitch_semitones.abs() > f64::EPSILON {
        let factor = 2f64.powf(opts.pitch_semitones.clamp(-12.0, 12.0) / 12.0);
        af.push("aresample=48000".into());
        af.push(format!("asetrate=48000*{factor:.5}"));
        af.push("aresample=48000".into());
        af.push(atempo_chain(1.0 / factor));
    }
    if (opts.speed - 1.0).abs() > f64::EPSILON {
        af.push(atempo_chain(opts.speed));
    }
    if let Some(f) = opts.audio_filter.ffmpeg_filter() {
        af.push(f.to_string());
    }
    if opts.psychedelic {
        af.push("vibrato=f=6:d=0.4".into());
        af.push("aphaser=decay=0.55:speed=0.8".into());
    }
    let mut args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-v".into(),
        "error".into(),
        "-ss".into(),
        format!("{inicio:.3}").into(),
        "-t".into(),
        format!("{segundos:.3}").into(),
        "-i".into(),
        input.as_os_str().into(),
        "-vn".into(),
    ];
    if !af.is_empty() {
        args.push("-af".into());
        args.push(af.join(",").into());
    }
    for i in ["-f", "s16le", "-ac", "2", "-ar", "48000", "pipe:1"] {
        args.push(i.into());
    }
    args
}

// ---------------------------------------------------------------------------
// Testes unitários
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn args_as_strings(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    /// Regressão do CI no Windows: o parcial ainda estava aberto pelo
    /// processo encerrado na primeira tentativa de apagar. A remoção
    /// precisa insistir até o arquivo liberar, não desistir de uma vez.
    #[test]
    fn remover_parcial_insiste_ate_o_arquivo_liberar() {
        let dir =
            std::env::temp_dir().join(format!("vertcraft-remover-parcial-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let parcial = dir.join("parcial.webm");
        std::fs::write(&parcial, b"parcial").unwrap();

        let mut tentativas = 0;
        remover_com_paciencia(&parcial, Duration::from_secs(3), |caminho| {
            tentativas += 1;
            if tentativas < 4 {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            } else {
                std::fs::remove_file(caminho)
            }
        });
        assert_eq!(tentativas, 4);
        assert!(!parcial.exists(), "parcial deveria ter sido removido");

        // Arquivo que nem existe não trava nem demora.
        remover_parcial(&parcial);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detecta_tipos_pela_extensao() {
        assert_eq!(detect_kind(Path::new("foto.PNG")), MediaKind::Image);
        assert_eq!(detect_kind(Path::new("clipe.mp4")), MediaKind::Video);
        assert_eq!(detect_kind(Path::new("musica.flac")), MediaKind::Audio);
        assert_eq!(detect_kind(Path::new("animacao.gif")), MediaKind::Image);
        assert_eq!(detect_kind(Path::new("documento.pdf")), MediaKind::Unknown);
        assert_eq!(detect_kind(Path::new("sem-extensao")), MediaKind::Unknown);
    }

    #[test]
    fn formatos_de_saida_por_tipo() {
        assert!(output_formats(MediaKind::Image).contains(&"webp"));
        assert!(output_formats(MediaKind::Video).contains(&"gif"));
        assert!(output_formats(MediaKind::Video).contains(&"mp3")); // extração
        assert!(output_formats(MediaKind::Audio).contains(&"flac"));
        assert!(output_formats(MediaKind::Unknown).is_empty());
    }

    #[test]
    fn formato_padrao_difere_da_entrada() {
        assert_eq!(default_output_format(Path::new("a.png")), "jpg");
        assert_eq!(default_output_format(Path::new("a.mp4")), "webm");
        assert_eq!(default_output_format(Path::new("a.mp3")), "wav");
    }

    #[test]
    fn caminho_de_saida_nao_sobrescreve() {
        let dir = std::env::temp_dir().join("vertcraft-teste-saida");
        let _ = std::fs::create_dir_all(&dir);
        let existing = dir.join("amostra.mp4");
        std::fs::write(&existing, b"x").unwrap();
        let out = output_path(Path::new("/tmp/amostra.mkv"), &dir, "mp4");
        assert_eq!(out.file_name().unwrap(), "amostra (1).mp4");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn comando_ffmpeg_video_para_mp4() {
        let args = args_as_strings(&ffmpeg_args(
            Path::new("entrada.mkv"),
            Path::new("saida.mp4"),
            Quality::Medium,
        ));
        assert!(args.contains(&"libx264".to_string()));
        assert!(args.contains(&"23".to_string())); // CRF média
        assert!(args.windows(2).any(|w| w == ["-progress", "pipe:1"]));
        assert_eq!(args.last().unwrap(), "saida.mp4");
    }

    /// Sem o silêncio antes, o vibrato soltava número inválido de vez em
    /// quando e a conversão caía (4 em 24 medidas com SHITPOST junto).
    #[test]
    fn vibrato_nunca_comeca_no_som_de_verdade() {
        let opcoes = ConvertOptions {
            psychedelic: true,
            ..Default::default()
        };
        let args = args_as_strings(&ffmpeg_args_with_options(
            Path::new("a.mp4"),
            Path::new("b.mp4"),
            opcoes,
        ));
        let som = &args[args.iter().position(|a| a == "-af").unwrap() + 1];
        let filtros: Vec<&str> = som.split(',').collect();
        let k = filtros
            .iter()
            .position(|f| f.starts_with("vibrato"))
            .unwrap();
        assert_eq!(filtros[k - 1], "adelay=1000S:all=1");
        assert_eq!(filtros[k + 1], "atrim=start_sample=1000");
        assert_eq!(filtros[k + 2], "asetpts=PTS-1000/SR/TB");
    }

    #[test]
    fn comando_ffmpeg_video_para_gif_e_audio() {
        let gif = args_as_strings(&ffmpeg_args(
            Path::new("entrada.mp4"),
            Path::new("saida.gif"),
            Quality::High,
        ));
        assert!(gif.iter().any(|a| a.contains("palettegen")));
        assert!(gif.contains(&"-an".to_string()));

        let mp3 = args_as_strings(&ffmpeg_args(
            Path::new("entrada.mp4"),
            Path::new("saida.mp3"),
            Quality::High,
        ));
        assert!(mp3.contains(&"-vn".to_string()));
        assert!(mp3.contains(&"libmp3lame".to_string()));
        assert!(mp3.contains(&"320k".to_string()));
    }

    #[test]
    fn comando_ffmpeg_imagem_e_audio() {
        let webp = args_as_strings(&ffmpeg_args(
            Path::new("foto.png"),
            Path::new("foto.webp"),
            Quality::Low,
        ));
        assert!(webp.contains(&"libwebp".to_string()));
        assert!(webp.contains(&"65".to_string()));

        let flac = args_as_strings(&ffmpeg_args(
            Path::new("musica.wav"),
            Path::new("musica.flac"),
            Quality::Medium,
        ));
        assert!(flac.contains(&"flac".to_string()));
    }

    #[test]
    fn comando_ytdlp_video_e_audio() {
        let video = args_as_strings(&ytdlp_args(
            "https://exemplo.invalid/video",
            Path::new("/tmp/saida"),
            false,
            None,
        ));
        assert!(video.contains(&"--merge-output-format".to_string()));
        assert!(video.contains(&"--ignore-config".to_string()));
        assert!(!video.contains(&"--ffmpeg-location".to_string()));
        assert_eq!(video.last().unwrap(), "https://exemplo.invalid/video");

        let audio = args_as_strings(&ytdlp_args(
            "https://exemplo.invalid/video",
            Path::new("/tmp/saida"),
            true,
            None,
        ));
        assert!(audio.contains(&"-x".to_string()));
        assert!(audio.contains(&"mp3".to_string()));
        assert!(audio.contains(&"--ignore-config".to_string()));
    }

    #[test]
    fn comando_ytdlp_passa_ffmpeg_localizado() {
        // Motor embutido fora do PATH: o yt-dlp precisa do caminho para
        // juntar vídeo+áudio e para extrair MP3.
        let ffmpeg = Path::new("/tmp/pacote-exemplo/ffmpeg");
        for audio_only in [false, true] {
            let args = args_as_strings(&ytdlp_args(
                "https://exemplo.invalid/video",
                Path::new("/tmp/saida"),
                audio_only,
                Some(ffmpeg),
            ));
            assert!(
                args.windows(2)
                    .any(|w| w == ["--ffmpeg-location", "/tmp/pacote-exemplo/ffmpeg"]),
                "audio_only={audio_only}: {args:?}"
            );
            assert_eq!(args.last().unwrap(), "https://exemplo.invalid/video");
        }
    }

    #[test]
    fn pasta_do_usuario_por_sistema() {
        let home = Path::new("/tmp/casa-exemplo");
        assert_eq!(
            user_tools_dir_from(Some(PathBuf::from("/tmp/localappdata-exemplo")), None, home),
            PathBuf::from("/tmp/localappdata-exemplo/VertCraft")
        );
        assert_eq!(
            user_tools_dir_from(None, Some(PathBuf::from("/tmp/xdg-exemplo")), home),
            PathBuf::from("/tmp/xdg-exemplo/vertcraft")
        );
        assert_eq!(
            user_tools_dir_from(None, None, home),
            PathBuf::from("/tmp/casa-exemplo/.local/share/vertcraft")
        );
    }

    #[test]
    fn busca_ytdlp_respeita_a_ordem() {
        let base = std::env::temp_dir().join("vertcraft-teste-busca-ytdlp");
        let _ = std::fs::remove_dir_all(&base);
        let usuario = base.join("usuario");
        let programa = base.join("programa");
        let path_dir = base.join("path");
        for dir in [&usuario, &programa, &path_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let dirs = vec![usuario.clone(), programa.clone(), path_dir.clone()];
        assert_eq!(find_in_dirs("yt-dlp", &dirs), None);
        for dir in [&path_dir, &programa, &usuario] {
            let motor = dir.join(ytdlp_file_name());
            std::fs::write(&motor, b"x").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                // Sem permissão de execução, a busca segue adiante.
                std::fs::set_permissions(&motor, std::fs::Permissions::from_mode(0o644)).unwrap();
                assert_ne!(find_in_dirs("yt-dlp", &dirs), Some(motor.clone()));
                std::fs::set_permissions(&motor, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            assert_eq!(find_in_dirs("yt-dlp", &dirs), Some(motor));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn pasta_de_downloads_do_linux_segue_o_idioma() {
        let home = Path::new("/tmp/casa-exemplo");
        let ler = |linha: &str| downloads_do_xdg(&format!("# comentário\n{linha}\n"), home);
        assert_eq!(
            ler(r#"XDG_DOWNLOAD_DIR="$HOME/Transferências""#),
            Some(home.join("Transferências"))
        );
        assert_eq!(
            ler(r#"XDG_DOWNLOAD_DIR="/dados/baixados""#),
            Some(PathBuf::from("/dados/baixados"))
        );
        assert_eq!(ler(r#"XDG_DOWNLOAD_DIR="$HOME/""#), None);
        assert_eq!(ler(r#"XDG_MUSIC_DIR="$HOME/Músicas""#), None);
    }

    /// `cargo test -p vertcraft-core baixa_o_ytdlp -- --ignored`
    #[test]
    #[ignore = "usa a internet"]
    fn baixa_o_ytdlp_oficial_e_confere_o_hash() {
        let pasta = tempfile::tempdir().unwrap();
        let destino = pasta.path().join("yt-dlp");
        // Um arquivo pequeno da mesma lista; no Linux, o de verdade.
        let nome = if cfg!(target_os = "linux") {
            "yt-dlp_linux"
        } else {
            "yt-dlp"
        };
        baixar_ytdlp(nome, &destino).unwrap();
        assert!(destino.is_file());
        assert_eq!(programa_nativo(&destino), cfg!(target_os = "linux"));
        assert!(baixar_ytdlp("nao-existe", &destino).is_err());
        assert_eq!(std::fs::read_dir(pasta.path()).unwrap().count(), 1);
    }

    #[test]
    fn atualizacao_usa_copia_na_pasta_do_usuario() {
        let base = std::env::temp_dir().join("vertcraft-teste-copia-ytdlp");
        let _ = std::fs::remove_dir_all(&base);
        let programa = base.join("programa");
        let usuario = base.join("usuario");
        std::fs::create_dir_all(&programa).unwrap();
        let embutido = programa.join(ytdlp_file_name());
        std::fs::write(&embutido, b"motor-exemplo").unwrap();

        let copia = prepare_user_ytdlp(&embutido, &usuario).unwrap();
        assert_eq!(copia, usuario.join(ytdlp_file_name()));
        assert_eq!(std::fs::read(&copia).unwrap(), b"motor-exemplo");

        // Segunda vez: a cópia do usuário já existe e não é sobrescrita.
        std::fs::write(&copia, b"atualizado-exemplo").unwrap();
        let de_novo = prepare_user_ytdlp(&embutido, &usuario).unwrap();
        assert_eq!(de_novo, copia);
        assert_eq!(std::fs::read(&copia).unwrap(), b"atualizado-exemplo");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parse_progresso_ffmpeg() {
        assert_eq!(parse_ffmpeg_progress_line("out_time_us=2500000"), Some(2.5));
        assert_eq!(parse_ffmpeg_progress_line("out_time_ms=2500000"), Some(2.5));
        assert_eq!(parse_ffmpeg_progress_line("frame=42"), None);
        assert_eq!(parse_ffmpeg_progress_line("progress=end"), None);
    }

    #[test]
    fn opcoes_avancadas_entram_no_comando() {
        let opts = ConvertOptions {
            quality: Quality::High,
            image_width: Some(800),
            video_height: Some(720),
            fps: Some(30),
            gif_width: Some(480),
            audio_bitrate_kbps: Some(256),
            ..Default::default()
        };
        let img = args_as_strings(&ffmpeg_args_with_options(
            Path::new("foto.png"),
            Path::new("foto.jpg"),
            opts,
        ));
        assert!(img.iter().any(|a| a.contains("min(800,iw)")));

        let video = args_as_strings(&ffmpeg_args_with_options(
            Path::new("clipe.mkv"),
            Path::new("clipe.mp4"),
            opts,
        ));
        assert!(video.iter().any(|a| a.contains("scale=-2:720")));
        assert!(video.iter().any(|a| a.contains("fps=30")));

        let gif = args_as_strings(&ffmpeg_args_with_options(
            Path::new("clipe.mp4"),
            Path::new("clipe.gif"),
            opts,
        ));
        assert!(gif.iter().any(|a| a.contains("fps=30,scale=480:-1")));

        let audio = args_as_strings(&ffmpeg_args_with_options(
            Path::new("musica.wav"),
            Path::new("musica.mp3"),
            opts,
        ));
        assert!(audio.contains(&"256k".to_string()));
    }

    #[test]
    fn expansao_v1_entra_no_comando() {
        let opts = ConvertOptions {
            strip_metadata: true,
            loudnorm: true,
            rotate_degrees: 90,
            flip_horizontal: true,
            social: SocialPreset::Vertical9x16,
            video_bitrate_kbps: Some(800),
            ..Default::default()
        };
        let video = args_as_strings(&ffmpeg_args_with_options(
            Path::new("clipe.mp4"),
            Path::new("clipe-saida.mp4"),
            opts,
        ));
        assert!(video.windows(2).any(|w| w == ["-map_metadata", "-1"]));
        assert!(video.iter().any(|a| a.contains("loudnorm")));
        assert!(video.iter().any(|a| a.contains("gblur=sigma=40")));
        assert!(video.iter().any(|a| a.contains("1080:1920")));
        assert!(video.contains(&"800k".to_string()));
        assert!(!video.contains(&"-crf".to_string()));

        let sem_social = ConvertOptions {
            social: SocialPreset::None,
            ..opts
        };
        let girado = args_as_strings(&ffmpeg_args_with_options(
            Path::new("foto.heic"),
            Path::new("foto.jpg"),
            sem_social,
        ));
        assert!(girado.iter().any(|a| a.contains("transpose=1")));
        assert!(girado.iter().any(|a| a.contains("hflip")));
        assert_eq!(detect_kind(Path::new("foto.heic")), MediaKind::Image);
    }

    #[test]
    fn efeitos_entram_no_comando() {
        assert_eq!(atempo_chain(1.0), "atempo=1.0000");
        assert!(atempo_chain(4.0).contains("atempo=2.0"));
        assert!(atempo_chain(0.25).contains("atempo=0.5"));

        let opts = ConvertOptions {
            speed: 2.0,
            pitch_semitones: 5.0,
            reverse: true,
            audio_filter: AudioFilter::BassBoost,
            shitpost: 80,
            psychedelic: true,
            ..Default::default()
        };
        let video = args_as_strings(&ffmpeg_args_with_options(
            Path::new("clipe.mp4"),
            Path::new("clipe-efeito.mp4"),
            opts,
        ));
        let joined = video.join(" ");
        assert!(joined.contains("setpts=PTS/2.0000,fps=source_fps"));
        assert!(joined.contains("reverse"));
        assert!(joined.contains("areverse"));
        assert!(joined.contains("asetrate=48000*"));
        assert!(joined.contains("bass=g=14"));
        assert!(joined.contains("hue=h="));
        assert!(joined.contains("alimiter"));

        // GIF -> vídeo
        assert!(output_formats(MediaKind::Image).contains(&"mp4"));
        let gif_video = args_as_strings(&ffmpeg_args(
            Path::new("animacao.gif"),
            Path::new("animacao.mp4"),
            Quality::Medium,
        ));
        assert!(gif_video.contains(&"libx264".to_string()));
    }

    #[test]
    fn bitrate_para_tamanho_alvo() {
        // 10 MB em 60 s ≈ 1324 kbps no total.
        let (video, audio) = bitrates_for_target(10.0, 60.0);
        assert!(video + audio <= 1400 && video > 900);
        assert!((48..=192).contains(&audio));
        let (video_curto, _) = bitrates_for_target(10.0, 10.0);
        assert!(video_curto > video);
    }

    #[test]
    fn edicao_rapida_entra_no_comando() {
        let rapido = EditOptions {
            trim_start: Some(5.0),
            trim_end: Some(15.0),
            ..Default::default()
        };
        assert!(rapido.is_active());
        let args = args_as_strings(&ffmpeg_edit_args(
            Path::new("video.mp4"),
            Path::new("corte.mp4"),
            &rapido,
        ));
        // Corte rápido: -ss antes do -i e cópia sem reencode.
        let pos_ss = args.iter().position(|a| a == "-ss").unwrap();
        let pos_i = args.iter().position(|a| a == "-i").unwrap();
        assert!(pos_ss < pos_i);
        assert!(args.windows(2).any(|w| w == ["-c:v", "copy"]));
        assert!(args.windows(2).any(|w| w == ["-t", "10.000"]));

        let preciso = EditOptions {
            precise: true,
            mute: true,
            ..rapido.clone()
        };
        let args = args_as_strings(&ffmpeg_edit_args(
            Path::new("video.mp4"),
            Path::new("corte.mp4"),
            &preciso,
        ));
        assert!(args.contains(&"libx264".to_string()));
        assert!(args.contains(&"-an".to_string()));

        let troca = EditOptions {
            replace_audio: Some(PathBuf::from("musica.mp3")),
            audio_offset_secs: 1.5,
            audio_volume: 0.8,
            keep_original_quiet: true,
            ..Default::default()
        };
        let args = args_as_strings(&ffmpeg_edit_args(
            Path::new("video.mp4"),
            Path::new("trocado.mp4"),
            &troca,
        ));
        let joined = args.join(" ");
        assert!(joined.contains("[1:a:0]adelay=1500:all=1,volume=0.80[novo]"));
        assert!(joined.contains("amix=inputs=2"));
        assert!(joined.contains("volume=0.15"));
    }

    #[test]
    fn parse_previa_ytdlp() {
        let json = r#"{"title": "Vídeo de teste", "duration": 125.0, "formats": [{"height": 360}, {"height": 1080}, {"height": 720}, {"height": 1080}, {"height": null}]}"#;
        let preview = parse_ytdlp_preview(json).unwrap();
        assert_eq!(preview.title, "Vídeo de teste");
        assert_eq!(preview.duration_label(), "2:05");
        assert_eq!(preview.heights, vec![1080, 720, 360]);
    }

    #[test]
    fn parse_progresso_ytdlp() {
        assert_eq!(
            parse_ytdlp_percent("[download]  42.3% of ~10.00MiB at 1.00MiB/s ETA 00:05"),
            Some(42.3)
        );
        assert_eq!(
            parse_ytdlp_percent("[download] 100% of 10.00MiB"),
            Some(100.0)
        );
        assert_eq!(parse_ytdlp_percent("[youtube] Extraindo informações"), None);
    }

    #[test]
    fn pasta_saida_abrevia_e_expande_home() {
        let home = Path::new("/home/exemplo");
        assert_eq!(
            abbreviate_home("/home/exemplo/Downloads/VertCraft", home),
            "~/Downloads/VertCraft"
        );
        assert_eq!(abbreviate_home("/home/exemplo", home), "~");
        assert_eq!(
            abbreviate_home("/home/exemplo2/Downloads", home),
            "/home/exemplo2/Downloads"
        );
        assert_eq!(abbreviate_home("/tmp/saida", home), "/tmp/saida");
        assert_eq!(
            expand_home("~/Downloads/VertCraft", home),
            PathBuf::from("/home/exemplo/Downloads/VertCraft")
        );
        assert_eq!(expand_home("~", home), PathBuf::from("/home/exemplo"));
        assert_eq!(expand_home("/tmp/saida", home), PathBuf::from("/tmp/saida"));
    }

    #[test]
    fn sonda_respeita_rotacao_e_ignora_capa() {
        let celular = "[STREAM]\ncodec_name=mjpeg\ncodec_type=video\nwidth=500\nheight=500\n\
            avg_frame_rate=0/0\nDISPOSITION:attached_pic=1\n[/STREAM]\n\
            [STREAM]\ncodec_name=h264\ncodec_type=video\nwidth=1920\nheight=1080\n\
            sample_aspect_ratio=1:1\navg_frame_rate=30000/1001\nr_frame_rate=60/1\n\
            DISPOSITION:attached_pic=0\n[SIDE_DATA]\nrotation=-90\n[/SIDE_DATA]\n[/STREAM]\n\
            [STREAM]\ncodec_name=aac\ncodec_type=audio\navg_frame_rate=0/0\n[/STREAM]\n\
            [FORMAT]\nduration=12.500000\n[/FORMAT]\n";
        let s = ler_streams(celular);
        assert_eq!((s.largura, s.altura), (1080, 1920));
        assert_eq!(s.fps, Some((30000, 1001)));
        assert_eq!(s.duracao, Some(12.5));
        assert_eq!(s.codec_video.as_deref(), Some("h264"));
        assert_eq!(s.codec_audio.as_deref(), Some("aac"));
        // Música com capa não vira vídeo.
        let musica = "[STREAM]\r\ncodec_type=audio\r\ncodec_name=mp3\r\n[/STREAM]\r\n\
            [STREAM]\r\ncodec_type=video\r\nDISPOSITION:attached_pic=1\r\n[/STREAM]\r\n";
        let s = ler_streams(musica);
        assert!(s.tem_audio && !s.tem_video);
    }

    #[test]
    fn trilha_adiantada_e_tom_em_44100() {
        let edit = EditOptions {
            trim_start: Some(3.0),
            precise: true,
            replace_audio: Some(PathBuf::from("musica.mp3")),
            audio_offset_secs: -1.5,
            ..Default::default()
        };
        let args = args_as_strings(&ffmpeg_edit_args(
            Path::new("video.mp4"),
            Path::new("saida.mp4"),
            &edit,
        ))
        .join(" ");
        // O corte vale só para o vídeo; a trilha começa adiantada.
        assert!(args.contains("-ss 3.000 -i video.mp4 -ss 1.500 -i musica.mp3"));
        let tom = ConvertOptions {
            pitch_semitones: 3.0,
            ..Default::default()
        };
        let args =
            args_as_strings(&ffmpeg_previa_audio_args(Path::new("a.mp3"), 0.0, 6.0, tom)).join(" ");
        assert!(args.contains("aresample=48000,asetrate=48000*"));
    }

    #[test]
    fn mede_a_duracao_que_o_arquivo_nao_traz() {
        let Some(ffmpeg) = find_tool("ffmpeg") else {
            return;
        };
        let pasta = tempfile::tempdir().unwrap();
        let arquivo = pasta.path().join("gravação de tela.webm");
        // Pela saída padrão o webm não volta para escrever a duração.
        let saida = Command::new(ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=64x64:r=10:d=3"])
            .args(["-c:v", "libvpx", "-f", "webm", "pipe:1"])
            .output()
            .unwrap();
        std::fs::write(&arquivo, saida.stdout).unwrap();
        let duracao = probe_streams(&arquivo).unwrap().duracao.unwrap();
        assert!((duracao - 3.0).abs() < 0.2, "{duracao}");
    }
}
