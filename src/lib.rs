//! VertCraft — núcleo de conversão e download de mídia.
//!
//! A lógica fica separada da interface para poder ser testada sem janela:
//! detecção de tipo, montagem dos comandos do ffmpeg/yt-dlp, parse de
//! progresso e execução com cancelamento.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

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
        MediaKind::Image => &["png", "jpg", "webp", "bmp", "gif", "mp4", "webm"],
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
    fn audio_bitrate(&self) -> &'static str {
        match self {
            Quality::High => "320k",
            Quality::Medium => "192k",
            Quality::Low => "128k",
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
    /// Psicodélico simples: rotação de matiz ao longo do tempo.
    pub psychedelic: bool,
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
            speed: 1.0,
            pitch_semitones: 0.0,
            reverse: false,
            audio_filter: AudioFilter::None,
            shitpost: 0,
            worsen: 0,
            denoise: false,
            sharpen: false,
            psychedelic: false,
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
/// `target_mb` dada a duração. Reserva ~3% para o contêiner.
pub fn bitrates_for_target(target_mb: f64, duration_secs: f64) -> (u32, u32) {
    if duration_secs <= 0.0 || target_mb <= 0.0 {
        return (1000, 128);
    }
    let total_kbps = (target_mb * 8192.0 * 0.97 / duration_secs) as u32;
    let audio = (total_kbps / 8).clamp(48, 192);
    let video = total_kbps.saturating_sub(audio).max(100);
    (video, audio)
}

/// Caminho de saída: mesma base do arquivo, nova extensão, na pasta escolhida.
/// Se já existir, acrescenta " (1)", " (2)"... para não sobrescrever.
pub fn output_path(input: &Path, out_dir: &Path, format: &str) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "saida".to_string());
    let mut candidate = out_dir.join(format!("{stem}.{format}"));
    let mut n = 1;
    while candidate.exists() || candidate == input {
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
    let quality = opts.quality;
    let fmt = output
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let kind = detect_kind(input);
    let mut args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-y".into(),
        "-i".into(),
        input.as_os_str().into(),
    ];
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
        let graph = format!(
            "[0:v]split[a][b];[a]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},gblur=sigma=40[bg];[b]scale={w}:{h}:force_original_aspect_ratio=decrease[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1[vout]"
        );
        push(
            &mut args,
            &["-filter_complex", &graph, "-map", "[vout]", "-map", "0:a?"],
        );
    } else if kind != MediaKind::Audio
        && !(kind == MediaKind::Video && audio_output)
        && fmt != "gif"
    {
        // Cadeia de filtros de vídeo/imagem: girar, espelhar, escala, fps.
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
            if let Some(h) = opts.video_height {
                filters.push(format!("scale=-2:{h}"));
            }
            if let Some(fps) = opts.fps {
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
        }
        if opts.denoise {
            filters.push("hqdn3d".into());
        }
        if opts.sharpen {
            filters.push("unsharp=5:5:1.0:5:5:0.0".into());
        }
        if opts.psychedelic && kind == MediaKind::Video {
            filters.push("hue=h='mod(t*90,360)':s=1.6".into());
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
        if opts.loudnorm {
            af.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
        }
        if !af.is_empty() {
            push(&mut args, &["-af", &af.join(",")]);
        }
    }
    if opts.strip_metadata {
        push(&mut args, &["-map_metadata", "-1"]);
    }

    match (kind, fmt.as_str()) {
        // Vídeo -> GIF animado
        (MediaKind::Video, "gif") => {
            push(
                &mut args,
                &[
                    "-vf",
                    &format!(
                        "{}fps={},scale={}:-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse",
                        if opts.reverse { "reverse," } else { "" },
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
                    quality.audio_bitrate(),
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
                    "-c:a",
                    "aac",
                    "-b:a",
                    quality.audio_bitrate(),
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
            push(
                &mut args,
                &[
                    "-b:v",
                    &format!("{kbps}k"),
                    "-maxrate",
                    &format!("{kbps}k"),
                    "-bufsize",
                    &format!("{}k", kbps * 2),
                ],
            );
        }
    }
    push(&mut args, &["-progress", "pipe:1", "-nostats"]);
    args.push(output.as_os_str().into());
    args
}

fn audio_codec_args(args: &mut Vec<OsString>, fmt: &str, opts: ConvertOptions) {
    let bitrate = opts
        .audio_bitrate_kbps
        .map(|k| format!("{k}k"))
        .unwrap_or_else(|| opts.quality.audio_bitrate().to_string());
    let items: &[&str] = match fmt {
        "mp3" => &["-c:a", "libmp3lame", "-b:a", &bitrate],
        "m4a" => &["-c:a", "aac", "-b:a", &bitrate],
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
    for dir in dirs {
        for cand in [dir.join(name), dir.join(format!("{name}.exe"))] {
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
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
    mut on_line: F,
) -> JobOutcome {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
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
            let _ = child.kill();
            let _ = child.wait();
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
    outcome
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
    if let (Some(target_mb), Some(dur)) = (opts.target_size_mb, duration) {
        let (video_kbps, audio_kbps) = bitrates_for_target(target_mb, dur);
        if detect_kind(input) == MediaKind::Video {
            opts.video_bitrate_kbps = Some(video_kbps);
        }
        if opts.audio_bitrate_kbps.is_none() {
            opts.audio_bitrate_kbps = Some(audio_kbps);
        }
    }
    let args = ffmpeg_args_with_options(input, output, opts);
    on_progress(0.0);
    let outcome = run_with_progress(ffmpeg, &args, cancel, |line| {
        if let (Some(secs), Some(dur)) = (parse_ffmpeg_progress_line(line), duration) {
            on_progress((secs / dur).clamp(0.0, 0.99) as f32);
        }
    });
    match &outcome {
        JobOutcome::Done => on_progress(1.0),
        JobOutcome::Cancelled | JobOutcome::Failed(_) => {
            // Não deixa arquivo parcial para trás.
            let _ = std::fs::remove_file(output);
        }
    }
    outcome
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
    mut on_progress: F,
) -> JobOutcome {
    if let Err(e) = std::fs::create_dir_all(out_dir) {
        return JobOutcome::Failed(format!("Não foi possível criar a pasta de saída: {e}"));
    }
    let args = ytdlp_args(url, out_dir, audio_only, ffmpeg);
    on_progress(0.0);
    let outcome = run_with_progress(ytdlp, &args, cancel, |line| {
        if let Some(pct) = parse_ytdlp_percent(line) {
            on_progress((pct / 100.0).clamp(0.0, 0.99));
        }
    });
    if outcome == JobOutcome::Done {
        on_progress(1.0);
    }
    outcome
}

/// Abre uma pasta no gerenciador de arquivos do sistema.
pub fn open_folder(path: &Path) {
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(path).spawn();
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
    let downloads = home.join("Downloads");
    if downloads.is_dir() {
        downloads.join("VertCraft")
    } else {
        home.join("VertCraft")
    }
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
}

impl EditOptions {
    pub fn is_active(&self) -> bool {
        self.trim_start.is_some()
            || self.trim_end.is_some()
            || self.mute
            || self.replace_audio.is_some()
    }
}

/// Argumentos do ffmpeg para a edição rápida de um vídeo.
pub fn ffmpeg_edit_args(input: &Path, output: &Path, edit: &EditOptions) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-hide_banner".into(), "-nostdin".into(), "-y".into()];
    let push = |args: &mut Vec<OsString>, items: &[&str]| {
        for i in items {
            args.push((*i).into());
        }
    };
    // Corte rápido: -ss antes do -i (busca por keyframe, sem reencode).
    // Corte preciso: -ss depois do -i com reencode.
    if !edit.precise {
        if let Some(start) = edit.trim_start {
            push(&mut args, &["-ss", &format!("{start:.3}")]);
        }
    }
    push(&mut args, &["-i"]);
    args.push(input.as_os_str().into());
    if let Some(audio) = &edit.replace_audio {
        if edit.audio_offset_secs > 0.0 {
            push(
                &mut args,
                &["-itsoffset", &format!("{:.3}", edit.audio_offset_secs)],
            );
        }
        push(&mut args, &["-i"]);
        args.push(audio.as_os_str().into());
    }
    if edit.precise {
        if let Some(start) = edit.trim_start {
            push(&mut args, &["-ss", &format!("{start:.3}")]);
        }
    }
    if let Some(end) = edit.trim_end {
        let duration = match edit.trim_start {
            Some(start) if end > start => end - start,
            _ => end,
        };
        push(&mut args, &["-t", &format!("{duration:.3}")]);
    }

    let reencode = edit.precise || edit.replace_audio.is_some();
    if reencode {
        push(
            &mut args,
            &[
                "-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p",
            ],
        );
    } else {
        push(&mut args, &["-c:v", "copy"]);
    }

    if edit.mute {
        push(&mut args, &["-an"]);
    } else if edit.replace_audio.is_some() {
        let volume = if edit.audio_volume > 0.0 {
            edit.audio_volume
        } else {
            1.0
        };
        if edit.keep_original_quiet {
            let graph = format!(
                "[0:a]volume=0.15[orig];[1:a]volume={volume:.2}[novo];[orig][novo]amix=inputs=2:duration=first:dropout_transition=0[aout]"
            );
            push(
                &mut args,
                &[
                    "-filter_complex",
                    &graph,
                    "-map",
                    "0:v",
                    "-map",
                    "[aout]",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "192k",
                    "-shortest",
                ],
            );
        } else {
            push(
                &mut args,
                &[
                    "-map",
                    "0:v",
                    "-map",
                    "1:a",
                    "-af",
                    &format!("volume={volume:.2}"),
                    "-c:a",
                    "aac",
                    "-b:a",
                    "192k",
                    "-shortest",
                ],
            );
        }
    } else if reencode {
        push(&mut args, &["-c:a", "aac", "-b:a", "192k"]);
    } else {
        push(&mut args, &["-c:a", "copy"]);
    }

    push(&mut args, &["-progress", "pipe:1", "-nostats"]);
    args.push(output.as_os_str().into());
    args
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
    let duration = probe_duration(input).map(|d| {
        let start = edit.trim_start.unwrap_or(0.0);
        let end = edit.trim_end.unwrap_or(d).min(d);
        (end - start).max(0.1)
    });
    let args = ffmpeg_edit_args(input, output, edit);
    on_progress(0.0);
    let outcome = run_with_progress(ffmpeg, &args, cancel, |line| {
        if let (Some(secs), Some(dur)) = (parse_ffmpeg_progress_line(line), duration) {
            on_progress((secs / dur).clamp(0.0, 0.99) as f32);
        }
    });
    match &outcome {
        JobOutcome::Done => on_progress(1.0),
        JobOutcome::Cancelled | JobOutcome::Failed(_) => {
            let _ = std::fs::remove_file(output);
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
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            },
            other => out.push(other),
        }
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

/// Atualiza o yt-dlp (`yt-dlp -U`) na cópia da pasta do usuário,
/// copiando o executável atual para lá antes se ainda não houver cópia.
/// Assim a atualização grava em pasta gravável, nunca na pasta do
/// programa. Bloqueante; rode em thread.
pub fn update_ytdlp(ytdlp: &Path) -> Result<String, String> {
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

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub out_dir: String,
    pub quality: Quality,
    pub audio_only: bool,
    pub strip_metadata: bool,
    /// Pasta de motores escolhida (opção avançada); vazia = busca normal.
    pub motores_dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            out_dir: display_output_dir(&default_output_dir().to_string_lossy()),
            quality: Quality::Medium,
            audio_only: false,
            strip_metadata: false,
            motores_dir: String::new(),
        }
    }
}

pub fn settings_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("VertCraft").join("config.txt");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("vertcraft").join("config.txt")
}

pub fn load_settings() -> Settings {
    let mut settings = Settings::default();
    if let Ok(text) = std::fs::read_to_string(settings_path()) {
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
        "pasta_saida={}\nqualidade={}\nsomente_audio={}\nremover_metadados={}\npasta_motores={}\n",
        display_output_dir(&settings.out_dir),
        quality,
        if settings.audio_only { "sim" } else { "nao" },
        if settings.strip_metadata { "sim" } else { "nao" },
        settings.motores_dir
    );
    let _ = std::fs::write(path, text);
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

        std::fs::write(path_dir.join("yt-dlp"), b"x").unwrap();
        assert_eq!(find_in_dirs("yt-dlp", &dirs), Some(path_dir.join("yt-dlp")));

        std::fs::write(programa.join("yt-dlp.exe"), b"x").unwrap();
        assert_eq!(
            find_in_dirs("yt-dlp", &dirs),
            Some(programa.join("yt-dlp.exe"))
        );

        std::fs::write(usuario.join("yt-dlp"), b"x").unwrap();
        assert_eq!(find_in_dirs("yt-dlp", &dirs), Some(usuario.join("yt-dlp")));
        let _ = std::fs::remove_dir_all(&base);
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
        assert!(joined.contains("setpts=PTS/2.0000"));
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
        assert!(joined.contains("-itsoffset 1.500"));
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
}
