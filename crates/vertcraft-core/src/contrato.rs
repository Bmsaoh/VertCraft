//! Contrato de integração v1 (docs/automacao/): tipos públicos sem
//! egui nem parser de terminal, e o motor local que os executa sobre
//! o mesmo núcleo da GUI. Quem embutir o VertCraft usa esta fronteira.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use crate::curva::Curva;
use crate::executor;
use crate::receitas::{receitas_para, ReceitaPronta};
use crate::trecho::{sondar_link, Trecho};
use crate::{
    convert_file_with_options, detect_kind, edit_video, find_tool, find_ytdlp, output_formats,
    probe_duration, probe_streams, publicar_exclusivo, AudioFilter as FiltroAudio, ConvertOptions,
    EditOptions, JobOutcome, MediaKind, Quality as Qualidade, SocialPreset, Streams,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Video,
    Audio,
}

impl Kind {
    pub fn id(&self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Audio => "audio",
        }
    }
    fn media(&self) -> MediaKind {
        match self {
            Kind::Image => MediaKind::Image,
            Kind::Video => MediaKind::Video,
            Kind::Audio => MediaKind::Audio,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpg,
    Webp,
    Bmp,
    Gif,
    Tiff,
    Avif,
    Ico,
    Mp4,
    Webm,
    Mkv,
    Mov,
    Mp3,
    Wav,
    Flac,
    Ogg,
    M4a,
}

impl Format {
    pub fn id(&self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
            Format::Webp => "webp",
            Format::Bmp => "bmp",
            Format::Gif => "gif",
            Format::Tiff => "tiff",
            Format::Avif => "avif",
            Format::Ico => "ico",
            Format::Mp4 => "mp4",
            Format::Webm => "webm",
            Format::Mkv => "mkv",
            Format::Mov => "mov",
            Format::Mp3 => "mp3",
            Format::Wav => "wav",
            Format::Flac => "flac",
            Format::Ogg => "ogg",
            Format::M4a => "m4a",
        }
    }
    pub fn de_id(id: &str) -> Option<Self> {
        Some(match id {
            "png" => Format::Png,
            "jpg" | "jpeg" => Format::Jpg,
            "webp" => Format::Webp,
            "bmp" => Format::Bmp,
            "gif" => Format::Gif,
            "tiff" | "tif" => Format::Tiff,
            "avif" => Format::Avif,
            "ico" => Format::Ico,
            "mp4" => Format::Mp4,
            "webm" => Format::Webm,
            "mkv" => Format::Mkv,
            "mov" => Format::Mov,
            "mp3" => Format::Mp3,
            "wav" => Format::Wav,
            "flac" => Format::Flac,
            "ogg" => Format::Ogg,
            "m4a" => Format::M4a,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    High,
    Balanced,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Social {
    Vertical,
    Square,
    Wide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetGroup {
    Quality,
    Social,
    Effect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFilter {
    BassBoost,
    Muffled,
    Radio,
    Echo,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preset {
    Nightcore,
    Daycore,
    Shitpost { intensity: u8 },
    Psychedelic { intensity: u8 },
}

#[derive(Clone, Debug)]
pub struct Conversion {
    pub format: Format,
    pub quality: Quality,
    pub strip_metadata: bool,
    pub target_mib: Option<f64>,
    pub social: Option<Social>,
    /// Ampliar para esta altura com redimensionamento aprimorado.
    pub upscale_height: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Effects {
    pub preset: Option<Preset>,
    pub speed: Option<f64>,
    pub pitch_st: Option<f64>,
    pub reverse: bool,
    pub filter: Option<AudioFilter>,
    /// Curva de velocidade (tempo:velocidade) do CapCutzinho.
    pub curve: Option<Curva>,
}

#[derive(Clone, Debug)]
pub enum Sound {
    Keep,
    Mute,
    Replace {
        input: PathBuf,
        delay_ms: u32,
        volume: f64,
        mix_original: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Edit {
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub precise: bool,
    pub sound: Sound,
}

/// Parte de um link, em milissegundos desde o começo da mídia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Aceita ler a fonte desde o começo quando ela não deixa pular.
    pub allow_full_read: bool,
}

impl Section {
    /// Monta o trecho a partir do que veio de fora. Sem fim não há
    /// trecho; o início padrão é o zero.
    pub fn from_parts(
        start_ms: Option<u64>,
        end_ms: Option<u64>,
        allow_full_read: bool,
    ) -> Outcome<Option<Section>> {
        match end_ms {
            Some(end_ms) => Ok(Some(Section {
                start_ms: start_ms.unwrap_or(0),
                end_ms,
                allow_full_read,
            })),
            None if start_ms.is_some() => Err(invalido(
                "Um trecho precisa do fim (end_ms). Sonde o link para saber a duração.",
            )),
            None if allow_full_read => Err(invalido(
                "Aceitar a leitura completa (allow_full_read) só vale com um trecho.",
            )),
            None => Ok(None),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Job {
    Convert {
        input: PathBuf,
        options: Conversion,
    },
    Download {
        url: String,
        format: Format,
        /// `None` baixa inteiro.
        section: Option<Section>,
    },
    Effect {
        input: PathBuf,
        format: Format,
        effects: Effects,
    },
    Edit {
        input: PathBuf,
        edit: Edit,
    },
    /// Uma das receitas prontas da interface, com o mesmo resultado.
    Recipe {
        input: PathBuf,
        recipe: ReceitaPronta,
    },
}

impl Job {
    /// A mesma tarefa sobre outro arquivo. Num download não muda nada.
    pub fn with_input(&self, novo: impl Into<PathBuf>) -> Job {
        let mut job = self.clone();
        match &mut job {
            Job::Convert { input, .. }
            | Job::Effect { input, .. }
            | Job::Edit { input, .. }
            | Job::Recipe { input, .. } => *input = novo.into(),
            Job::Download { .. } => {}
        }
        job
    }
    /// Receita e trecho nasceram com o resultado detalhado. No resto, só
    /// quem pede recebe campos além dos do v1 original.
    pub fn always_detailed(&self) -> bool {
        matches!(
            self,
            Job::Recipe { .. }
                | Job::Download {
                    section: Some(_),
                    ..
                }
        )
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub job: Job,
    pub output_dir: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Ffmpeg,
    Ffprobe,
    YtDlp,
}

impl Tool {
    pub fn id(&self) -> &'static str {
        match self {
            Tool::Ffmpeg => "ffmpeg",
            Tool::Ffprobe => "ffprobe",
            Tool::YtDlp => "yt-dlp",
        }
    }
}

#[derive(Clone, Debug)]
pub struct EngineVersion {
    pub name: Tool,
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub candidate: Option<PathBuf>,
    pub format: Format,
    pub engines: Vec<Tool>,
    pub network: bool,
    /// O que convém saber antes de executar.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Output {
    pub path: PathBuf,
    pub bytes: u64,
    pub format: Format,
    pub elapsed_ms: u64,
    /// Tamanho do arquivo de entrada. Num link, `None`.
    pub input_bytes: Option<u64>,
    /// A origem já atendia ao pedido e foi copiada sem refazer.
    pub unchanged: bool,
    /// Intervalo que valeu, em milissegundos, quando se pediu um trecho.
    pub section: Option<(u64, u64)>,
    pub notes: Vec<String>,
}

/// O que se sabe de um arquivo local.
#[derive(Clone, Debug)]
pub struct MediaInfo {
    pub kind: MediaKind,
    pub bytes: u64,
    /// `None` quando o ffprobe não conseguiu ler.
    pub streams: Option<Streams>,
    pub outputs: Vec<Format>,
}

/// O que se sabe de um link antes de baixar. O endereço direto da mídia
/// fica de fora: costuma ser assinado e vale como senha.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkInfo {
    pub title: Option<String>,
    pub duration_secs: Option<f64>,
    /// Se a fonte deixa pular para um ponto. `None`: não deu para saber.
    pub seekable: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Probe,
    Download,
    Encode,
    Merge,
    Publish,
}

impl Phase {
    pub fn id(&self) -> &'static str {
        match self {
            Phase::Probe => "probe",
            Phase::Download => "download",
            Phase::Encode => "encode",
            Phase::Merge => "merge",
            Phase::Publish => "publish",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub phase: Phase,
    pub fraction: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    InvalidArgument,
    Conflict,
    Unsupported,
    EngineMissing,
    EngineUnusable,
    InputNotFound,
    InputUnreadable,
    OutputDenied,
    NoSpace,
    PublishFailed,
    ProcessFailed,
    TargetExceeded,
    SourceUnavailable,
    NetworkFailed,
    Internal,
    Cancelled,
    /// Só segue se quem chamou escolher: nada foi baixado nem gravado.
    ChoiceRequired,
    /// O lote terminou, mas nem todas as tarefas deram certo.
    BatchIncomplete,
}

impl Code {
    pub fn id(&self) -> &'static str {
        match self {
            Code::InvalidArgument => "INVALID_ARGUMENT",
            Code::Conflict => "CONFLICT",
            Code::Unsupported => "UNSUPPORTED",
            Code::EngineMissing => "ENGINE_MISSING",
            Code::EngineUnusable => "ENGINE_UNUSABLE",
            Code::InputNotFound => "INPUT_NOT_FOUND",
            Code::InputUnreadable => "INPUT_UNREADABLE",
            Code::OutputDenied => "OUTPUT_DENIED",
            Code::NoSpace => "NO_SPACE",
            Code::PublishFailed => "PUBLISH_FAILED",
            Code::ProcessFailed => "PROCESS_FAILED",
            Code::TargetExceeded => "TARGET_EXCEEDED",
            Code::SourceUnavailable => "SOURCE_UNAVAILABLE",
            Code::NetworkFailed => "NETWORK_FAILED",
            Code::Internal => "INTERNAL",
            Code::Cancelled => "CANCELLED",
            Code::ChoiceRequired => "CHOICE_REQUIRED",
            Code::BatchIncomplete => "BATCH_INCOMPLETE",
        }
    }
    pub fn saida(&self) -> i32 {
        match self {
            Code::InvalidArgument | Code::Conflict | Code::Unsupported | Code::ChoiceRequired => 2,
            Code::EngineMissing | Code::EngineUnusable => 3,
            Code::InputNotFound | Code::InputUnreadable => 4,
            Code::OutputDenied | Code::NoSpace | Code::PublishFailed => 5,
            Code::ProcessFailed | Code::TargetExceeded | Code::BatchIncomplete => 6,
            Code::SourceUnavailable | Code::NetworkFailed => 7,
            Code::Internal => 8,
            Code::Cancelled => 130,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Failure {
    pub code: Code,
    pub message: String,
    pub detail: Option<String>,
}

impl Failure {
    pub fn novo(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }
    pub fn com_detalhe(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

pub type Outcome<T> = Result<T, Failure>;

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub fn flag(&self) -> &Arc<AtomicBool> {
        &self.0
    }
}

pub trait Engine: Send + Sync {
    fn formats(&self, kind: Kind) -> Vec<Format>;
    fn presets(&self, group: PresetGroup) -> &'static [&'static str];
    fn check(&self, required: &[Tool]) -> Outcome<Vec<EngineVersion>>;
    fn plan(&self, request: &Request) -> Outcome<Plan>;
    fn run(
        &self,
        request: Request,
        cancel: &Cancel,
        on_event: &mut dyn FnMut(Progress),
    ) -> Outcome<Output>;
}

/// Motor local: ffmpeg/ffprobe/yt-dlp como processos separados,
/// descobertos na pasta escolhida, ao lado do executável e no PATH.
pub struct MotorLocal;

fn qualidade(q: Quality) -> Qualidade {
    match q {
        Quality::High => Qualidade::High,
        Quality::Balanced => Qualidade::Medium,
        Quality::Light => Qualidade::Low,
    }
}

fn opcoes_conversao(c: &Conversion) -> ConvertOptions {
    ConvertOptions {
        quality: qualidade(c.quality),
        strip_metadata: c.strip_metadata,
        target_size_mb: c.target_mib,
        social: match c.social {
            None => SocialPreset::None,
            Some(Social::Vertical) => SocialPreset::Vertical9x16,
            Some(Social::Square) => SocialPreset::Square1x1,
            Some(Social::Wide) => SocialPreset::Wide16x9,
        },
        upscale_height: c.upscale_height,
        ..Default::default()
    }
}

fn opcoes_efeito(e: &Effects) -> ConvertOptions {
    let mut o = ConvertOptions::default();
    match e.preset {
        Some(Preset::Nightcore) => {
            o.speed = 1.25;
            o.pitch_semitones = 4.0;
        }
        Some(Preset::Daycore) => {
            o.speed = 0.85;
            o.pitch_semitones = -3.0;
        }
        Some(Preset::Shitpost { intensity }) => o.shitpost = intensity as u32,
        Some(Preset::Psychedelic { intensity }) => {
            o.psychedelic = true;
            o.psychedelic_intensity = intensity as u32;
        }
        None => {}
    }
    if let Some(v) = e.speed {
        o.speed = v;
    }
    if let Some(p) = e.pitch_st {
        o.pitch_semitones = p;
    }
    o.reverse = e.reverse;
    o.audio_filter = match e.filter {
        None => FiltroAudio::None,
        Some(AudioFilter::BassBoost) => FiltroAudio::BassBoost,
        Some(AudioFilter::Muffled) => FiltroAudio::Muffled,
        Some(AudioFilter::Radio) => FiltroAudio::Radio,
        Some(AudioFilter::Echo) => FiltroAudio::Echo,
    };
    o
}

fn entrada_valida(input: &Path) -> Outcome<MediaKind> {
    if !input.exists() {
        return Err(Failure::novo(
            Code::InputNotFound,
            "Arquivo de entrada não encontrado.",
        ));
    }
    if std::fs::File::open(input).is_err() {
        return Err(Failure::novo(
            Code::InputUnreadable,
            "Arquivo de entrada sem permissão de leitura.",
        ));
    }
    let kind = detect_kind(input);
    if kind == MediaKind::Unknown {
        return Err(Failure::novo(
            Code::Unsupported,
            "Extensão de entrada não reconhecida como imagem, vídeo ou áudio.",
        ));
    }
    Ok(kind)
}

fn formato_compativel(kind: MediaKind, format: Format) -> Outcome<()> {
    if output_formats(kind).contains(&format.id()) {
        Ok(())
    } else {
        Err(Failure::novo(
            Code::Unsupported,
            format!(
                "Saída {} não é oferecida para este tipo de entrada.",
                format.id()
            ),
        ))
    }
}

fn motores_do_job(job: &Job) -> Vec<Tool> {
    match job {
        Job::Download { .. } => vec![Tool::Ffmpeg, Tool::Ffprobe, Tool::YtDlp],
        _ => vec![Tool::Ffmpeg, Tool::Ffprobe],
    }
}

fn formato_do_job(job: &Job) -> Format {
    match job {
        Job::Convert { options, .. } => options.format,
        Job::Download { format, .. } => *format,
        Job::Effect { format, .. } => *format,
        Job::Edit { .. } => Format::Mp4,
        Job::Recipe { input, recipe } => {
            Format::de_id(recipe.formato(input)).unwrap_or(Format::Mp4)
        }
    }
}

fn invalido(mensagem: &str) -> Failure {
    Failure::novo(Code::InvalidArgument, mensagem)
}

fn conflito(mensagem: &str) -> Failure {
    Failure::novo(Code::Conflict, mensagem)
}

fn conferir_faixa(valor: Option<f64>, faixa: (f64, f64), nome: &str) -> Outcome<()> {
    match valor {
        Some(v) if !(faixa.0..=faixa.1).contains(&v) => Err(invalido(&format!(
            "{nome} vai de {} a {}.",
            faixa.0, faixa.1
        ))),
        _ => Ok(()),
    }
}

/// Uma URL que dá para entregar ao yt-dlp.
fn conferir_link(url: &str) -> Outcome<()> {
    let resto = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    let ok = resto.is_some_and(|r| !r.split('/').next().unwrap_or("").is_empty())
        && !url.contains(char::is_whitespace)
        && !url.contains('@');
    if ok {
        return Ok(());
    }
    Err(invalido("Use uma URL pública HTTP(S), sem credenciais."))
}

/// Última linha do motor, sem endereços: os de mídia vêm assinados.
fn detalhe_curto(texto: &str) -> String {
    let linha = texto.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
    let limpo: Vec<&str> = linha
        .split_whitespace()
        .map(|p| if p.contains("://") { "<link>" } else { p })
        .collect();
    limpo.join(" ").chars().take(240).collect()
}

/// Traduz o erro de um motor para o código que diz o que fazer.
fn falha_do_motor(texto: &str, rede: bool) -> Failure {
    const SEM_REDE: [&str; 9] = [
        "getaddrinfo",
        "name resolution",
        "Name or service not known",
        "timed out",
        "Connection refused",
        "Connection reset",
        "Network is unreachable",
        "WinError 10061",
        "WinError 10060",
    ];
    let tem = |lista: &[&str]| lista.iter().any(|p| texto.contains(p));
    let (code, mensagem) = if tem(&["No space left", "not enough space"]) {
        (Code::NoSpace, "Acabou o espaço na pasta de saída.")
    } else if rede && tem(&SEM_REDE) {
        (
            Code::NetworkFailed,
            "Não consegui falar com o site do link.",
        )
    } else if rede {
        (
            Code::SourceUnavailable,
            "O motor não conseguiu concluir a operação.",
        )
    } else {
        (
            Code::ProcessFailed,
            "O motor não conseguiu concluir a operação.",
        )
    };
    let falha = Failure::novo(code, mensagem);
    match detalhe_curto(texto) {
        d if d.is_empty() => falha,
        d => falha.com_detalhe(d),
    }
}

impl MotorLocal {
    fn validar(&self, request: &Request) -> Outcome<()> {
        match &request.job {
            Job::Convert { input, options } => {
                if options
                    .upscale_height
                    .is_some_and(|h| !(144..=4320).contains(&h))
                {
                    return Err(invalido("A altura para ampliar vai de 144 a 4320."));
                }
                let kind = entrada_valida(input)?;
                formato_compativel(kind, options.format)?;
                if options.social.is_some()
                    && !(kind == MediaKind::Video
                        && matches!(
                            options.format,
                            Format::Mp4 | Format::Webm | Format::Mkv | Format::Mov
                        ))
                {
                    return Err(Failure::novo(
                        Code::Unsupported,
                        "Preset social só vale para vídeo para vídeo.",
                    ));
                }
                if let Some(alvo) = options.target_mib {
                    if !(alvo > 0.0 && alvo.is_finite()) {
                        return Err(Failure::novo(
                            Code::InvalidArgument,
                            "Tamanho alvo precisa ser positivo.",
                        ));
                    }
                    if kind != MediaKind::Video
                        || !matches!(options.format, Format::Mp4 | Format::Mkv | Format::Mov)
                    {
                        return Err(Failure::novo(
                            Code::Unsupported,
                            "Tamanho alvo só vale para vídeo MP4, MKV ou MOV.",
                        ));
                    }
                }
            }
            Job::Download {
                url,
                format,
                section,
            } => {
                if !matches!(format, Format::Mp4 | Format::Mp3) {
                    return Err(Failure::novo(
                        Code::Unsupported,
                        "Download sai em MP4 ou MP3.",
                    ));
                }
                conferir_link(url)?;
                if let Some(s) = section {
                    if s.end_ms < s.start_ms.saturating_add(100) {
                        return Err(invalido(
                            "O fim do trecho precisa ficar ao menos 100 ms depois do início.",
                        ));
                    }
                }
            }
            Job::Recipe { input, recipe } => {
                let kind = entrada_valida(input)?;
                if !receitas_para(kind).contains(recipe) {
                    let servem: Vec<_> = receitas_para(kind).iter().map(|r| r.id()).collect();
                    return Err(Failure::novo(
                        Code::Unsupported,
                        format!("A receita {} não serve para este arquivo.", recipe.id()),
                    )
                    .com_detalhe(format!("Servem: {}.", servem.join(", "))));
                }
            }
            Job::Effect {
                input,
                format,
                effects,
            } => {
                conferir_faixa(effects.speed, (0.25, 4.0), "A velocidade")?;
                conferir_faixa(effects.pitch_st, (-12.0, 12.0), "O tom")?;
                if let Some(
                    Preset::Shitpost { intensity: i } | Preset::Psychedelic { intensity: i },
                ) = effects.preset
                {
                    conferir_faixa(Some(f64::from(i)), (1.0, 100.0), "A intensidade")?;
                }
                let ajusta = effects.speed.is_some() || effects.pitch_st.is_some();
                if matches!(effects.preset, Some(Preset::Nightcore | Preset::Daycore)) && ajusta {
                    return Err(conflito(
                        "Nightcore e Daycore já definem velocidade e tom; não combine com outro ajuste deles.",
                    ));
                }
                let outros = ajusta
                    || effects.preset.is_some()
                    || effects.reverse
                    || effects.filter.is_some();
                if effects.curve.is_some() && outros {
                    return Err(conflito(
                        "A curva de velocidade roda sozinha; aplique o outro efeito em seguida, sobre o resultado.",
                    ));
                }
                if effects.curve.is_none() && !outros {
                    return Err(invalido("Informe pelo menos um efeito."));
                }
                let kind = entrada_valida(input)?;
                let ok = match kind {
                    MediaKind::Audio => matches!(
                        format,
                        Format::Mp3 | Format::Wav | Format::Flac | Format::Ogg | Format::M4a
                    ),
                    MediaKind::Video => matches!(
                        format,
                        Format::Mp4 | Format::Webm | Format::Mkv | Format::Mov
                    ),
                    _ => false,
                };
                if !ok {
                    return Err(Failure::novo(
                        Code::Unsupported,
                        "Efeito vale para áudio para áudio e vídeo para vídeo.",
                    ));
                }
                if matches!(
                    effects.preset,
                    Some(Preset::Shitpost { .. } | Preset::Psychedelic { .. })
                ) && kind != MediaKind::Video
                {
                    return Err(Failure::novo(
                        Code::Unsupported,
                        "SHITPOST e psicodélico exigem vídeo.",
                    ));
                }
                if effects.curve.is_some() && kind != MediaKind::Video {
                    return Err(Failure::novo(
                        Code::Unsupported,
                        "Curva de velocidade exige vídeo.",
                    ));
                }
            }
            Job::Edit { input, edit } => {
                if let Sound::Replace {
                    delay_ms, volume, ..
                } = &edit.sound
                {
                    conferir_faixa(Some(f64::from(*delay_ms)), (0.0, 10_000.0), "O atraso")?;
                    conferir_faixa(Some(*volume), (0.05, 2.0), "O volume")?;
                }
                let corta = edit.start_ms.is_some() || edit.end_ms.is_some();
                if !corta && matches!(edit.sound, Sound::Keep) {
                    return Err(invalido("Informe um corte ou uma mudança no som."));
                }
                let kind = entrada_valida(input)?;
                if kind != MediaKind::Video {
                    return Err(Failure::novo(
                        Code::Unsupported,
                        "Edição rápida exige vídeo de entrada.",
                    ));
                }
                if let (Some(i), Some(f)) = (edit.start_ms, edit.end_ms) {
                    if f <= i {
                        return Err(Failure::novo(
                            Code::InvalidArgument,
                            "O fim precisa ser maior que o início.",
                        ));
                    }
                }
                if let Sound::Replace { input: audio, .. } = &edit.sound {
                    entrada_valida(audio)?;
                }
            }
        }
        Ok(())
    }
}

impl MotorLocal {
    /// Tudo o que dá para saber de um arquivo sem mexer nele.
    pub fn inspect_file(&self, input: &Path) -> Outcome<MediaInfo> {
        let bytes = input
            .metadata()
            .ok()
            .filter(|m| m.is_file())
            .ok_or_else(|| {
                Failure::novo(Code::InputNotFound, "Arquivo de entrada não encontrado.")
            })?
            .len();
        let kind = detect_kind(input);
        Ok(MediaInfo {
            kind,
            bytes,
            streams: probe_streams(input),
            outputs: output_formats(kind)
                .iter()
                .filter_map(|id| Format::de_id(id))
                .collect(),
        })
    }

    /// Consulta um link sem baixar a mídia. Usa a rede.
    pub fn inspect_link(&self, url: &str, cancel: &Cancel) -> Outcome<LinkInfo> {
        conferir_link(url)?;
        let yt = find_ytdlp()
            .ok_or_else(|| Failure::novo(Code::EngineMissing, "Motor yt-dlp não encontrado."))?;
        let link = sondar_link(&yt, url, cancel.flag());
        if cancel.is_cancelled() {
            return Err(Failure::novo(Code::Cancelled, "Operação cancelada."));
        }
        let link = link.map_err(|e| falha_do_motor(&e, true))?;
        Ok(LinkInfo {
            title: link.titulo,
            duration_secs: link.duracao,
            seekable: link.fonte.pula,
        })
    }

    /// Confere o trecho contra a fonte de verdade antes de baixar. Uma
    /// fonte que não deixa pular seria lida desde o começo: isso só
    /// acontece se quem chamou aceitar.
    fn conferir_trecho(&self, url: &str, s: Section, cancel: &Cancel) -> Outcome<Trecho> {
        let link = self.inspect_link(url, cancel)?;
        if link.seekable != Some(true) && !s.allow_full_read {
            let motivo = match link.seekable {
                Some(_) => "A fonte não deixa pular até o trecho",
                None => "Não deu para saber se a fonte deixa pular até o trecho",
            };
            return Err(Failure::novo(
                Code::ChoiceRequired,
                format!("{motivo}: seria preciso ler desde o começo da mídia. Nada foi baixado."),
            )
            .com_detalhe(
                "Escolha: aceitar a leitura desde o começo (allow_full_read), baixar inteiro ou desistir.",
            ));
        }
        let ms = |v: u64| v as f64 / 1000.0;
        Trecho::novo(ms(s.start_ms), ms(s.end_ms), link.duration_secs).ok_or_else(|| {
            let total = link.duration_secs.unwrap_or(0.0);
            invalido("O trecho começa depois do fim da mídia.")
                .com_detalhe(format!("A mídia dura {:.0} ms.", total * 1000.0))
        })
    }

    /// Avisos que valem a pena antes de gravar qualquer coisa.
    fn avisos(&self, job: &Job) -> Vec<String> {
        match job {
            Job::Recipe { input, recipe }
                if executor::basta_copiar(
                    input,
                    recipe.formato(input),
                    &recipe.opcoes(Default::default()),
                ) =>
            {
                vec!["O arquivo já cabe no limite: será copiado sem refazer.".into()]
            }
            Job::Download {
                section: Some(s), ..
            } if !s.allow_full_read => vec![
                "A fonte só é consultada na execução. Se ela não deixar pular até o trecho, a tarefa para com CHOICE_REQUIRED antes de baixar.".into(),
            ],
            _ => Vec::new(),
        }
    }

    /// Planeja várias tarefas para a mesma pasta. Reserva os nomes entre
    /// elas: dois arquivos de mesmo nome não prometem o mesmo destino.
    pub fn plan_batch(&self, jobs: &[Job], output_dir: &Path) -> Vec<Outcome<Plan>> {
        let mut reservados: Vec<PathBuf> = Vec::new();
        jobs.iter()
            .map(|job| {
                let mut plano = self.plan(&Request {
                    job: job.clone(),
                    output_dir: output_dir.to_path_buf(),
                })?;
                if let (Some(c), Some(entrada)) = (&mut plano.candidate, entrada_do_job(job)) {
                    *c = crate::output_path_livre(entrada, output_dir, plano.format.id(), |p| {
                        reservados.contains(&p.to_path_buf())
                    });
                    reservados.push(c.clone());
                }
                Ok(plano)
            })
            .collect()
    }

    /// Roda as tarefas uma de cada vez, na ordem. Uma falha não derruba
    /// as outras; cancelar encerra a atual e não começa as seguintes.
    pub fn run_batch(
        &self,
        jobs: Vec<Job>,
        output_dir: &Path,
        cancel: &Cancel,
        on_event: &mut dyn FnMut(usize, BatchEvent),
    ) -> Vec<Outcome<Output>> {
        let mut saidas = Vec::with_capacity(jobs.len());
        for (i, job) in jobs.into_iter().enumerate() {
            let resultado = if cancel.is_cancelled() {
                Err(Failure::novo(Code::Cancelled, "Operação cancelada."))
            } else {
                on_event(i, BatchEvent::Started);
                let pedido = Request {
                    job,
                    output_dir: output_dir.to_path_buf(),
                };
                self.run(pedido, cancel, &mut |p| {
                    on_event(i, BatchEvent::Progress(p))
                })
            };
            on_event(i, BatchEvent::Finished(situacao(&resultado)));
            saidas.push(resultado);
        }
        saidas
    }
}

/// O que acontece com cada tarefa de um lote.
#[derive(Clone, Copy, Debug)]
pub enum BatchEvent {
    Started,
    Progress(Progress),
    Finished(&'static str),
}

/// Situação final de uma tarefa: done, failed ou cancelled.
pub fn situacao<T>(resultado: &Outcome<T>) -> &'static str {
    match resultado {
        Ok(_) => "done",
        Err(f) if f.code == Code::Cancelled => "cancelled",
        Err(_) => "failed",
    }
}

/// Falha que resume um lote. `None` quando tudo deu certo.
pub fn falha_do_lote<T>(resultados: &[Outcome<T>]) -> Option<Failure> {
    let ruins = resultados.iter().filter(|r| r.is_err()).count();
    if ruins == 0 {
        return None;
    }
    if resultados.iter().any(|r| situacao(r) == "cancelled") {
        return Some(Failure::novo(Code::Cancelled, "Lote cancelado."));
    }
    let total = resultados.len();
    Some(
        Failure::novo(
            Code::BatchIncomplete,
            format!("{ruins} de {total} tarefas falharam."),
        )
        .com_detalhe("Cada tarefa traz o próprio resultado ou erro em result.jobs."),
    )
}

/// Arquivo local de onde a tarefa parte.
pub fn entrada_do_job(job: &Job) -> Option<&Path> {
    match job {
        Job::Convert { input, .. }
        | Job::Effect { input, .. }
        | Job::Edit { input, .. }
        | Job::Recipe { input, .. } => Some(input),
        Job::Download { .. } => None,
    }
}

impl Engine for MotorLocal {
    fn formats(&self, kind: Kind) -> Vec<Format> {
        output_formats(kind.media())
            .iter()
            .filter_map(|id| Format::de_id(id))
            .collect()
    }

    fn presets(&self, group: PresetGroup) -> &'static [&'static str] {
        match group {
            PresetGroup::Quality => &["high", "balanced", "light"],
            PresetGroup::Social => &["vertical", "square", "wide"],
            PresetGroup::Effect => &["nightcore", "daycore", "shitpost", "psychedelic"],
        }
    }

    fn check(&self, required: &[Tool]) -> Outcome<Vec<EngineVersion>> {
        let mut saida = Vec::new();
        for tool in required {
            let caminho = match tool {
                Tool::YtDlp => find_ytdlp(),
                _ => find_tool(tool.id()),
            };
            let Some(caminho) = caminho else {
                return Err(Failure::novo(
                    Code::EngineMissing,
                    format!("Motor {} não encontrado.", tool.id()),
                ));
            };
            let mut cmd = std::process::Command::new(&caminho);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let arg = if *tool == Tool::YtDlp {
                "--version"
            } else {
                "-version"
            };
            let resultado = cmd.arg(arg).stdin(std::process::Stdio::null()).output();
            match resultado {
                Ok(o) if o.status.success() => {
                    let texto = String::from_utf8_lossy(&o.stdout);
                    let primeira = texto.lines().next().unwrap_or("").trim().to_string();
                    let versao = primeira
                        .split_whitespace()
                        .nth(2)
                        .unwrap_or(&primeira)
                        .to_string();
                    saida.push(EngineVersion {
                        name: *tool,
                        version: versao,
                    });
                }
                _ => {
                    return Err(Failure::novo(
                        Code::EngineUnusable,
                        format!("Motor {} não respondeu à sondagem de versão.", tool.id()),
                    ))
                }
            }
        }
        Ok(saida)
    }

    fn plan(&self, request: &Request) -> Outcome<Plan> {
        self.validar(request)?;
        let format = formato_do_job(&request.job);
        let candidate = entrada_do_job(&request.job)
            .map(|input| crate::output_path(input, &request.output_dir, format.id()));
        Ok(Plan {
            candidate,
            format,
            engines: motores_do_job(&request.job),
            network: matches!(request.job, Job::Download { .. }),
            notes: self.avisos(&request.job),
        })
    }

    fn run(
        &self,
        request: Request,
        cancel: &Cancel,
        on_event: &mut dyn FnMut(Progress),
    ) -> Outcome<Output> {
        let comeco = Instant::now();
        self.validar(&request)?;
        let format = formato_do_job(&request.job);
        let notes = self.avisos(&request.job);
        std::fs::create_dir_all(&request.output_dir).map_err(|_| {
            Failure::novo(
                Code::OutputDenied,
                "Pasta de saída sem permissão de escrita.",
            )
        })?;
        let ffmpeg = find_tool("ffmpeg")
            .ok_or_else(|| Failure::novo(Code::EngineMissing, "Motor ffmpeg não encontrado."))?;
        let tmp = tempfile::Builder::new()
            .prefix(".vertcraft-")
            .tempdir_in(&request.output_dir)
            .map_err(|_| {
                Failure::novo(
                    Code::OutputDenied,
                    "Sem espaço ou permissão na pasta de saída.",
                )
            })?;
        let mut arquivo = tmp.path().join(format!("resultado.{}", format.id()));
        let mut saida = Output {
            path: PathBuf::new(),
            bytes: 0,
            format,
            elapsed_ms: 0,
            input_bytes: entrada_do_job(&request.job)
                .and_then(|e| e.metadata().ok())
                .map(|m| m.len()),
            unchanged: false,
            section: None,
            notes,
        };
        on_event(Progress {
            phase: Phase::Probe,
            fraction: None,
        });
        let mut codificando = |p| {
            on_event(Progress {
                phase: Phase::Encode,
                fraction: Some(p),
            })
        };
        let alvo_inviavel = |e: String| Failure::novo(Code::TargetExceeded, e);
        let resultado = match &request.job {
            Job::Convert { input, options } => {
                let opcoes = opcoes_conversao(options);
                executor::conferir_alvo(input, format.id(), None, &opcoes)
                    .map_err(alvo_inviavel)?;
                convert_file_with_options(
                    &ffmpeg,
                    input,
                    &arquivo,
                    opcoes,
                    cancel.flag(),
                    codificando,
                )
            }
            Job::Recipe { input, recipe } => {
                if let Some(edicao) = recipe.edicao() {
                    edit_video(
                        &ffmpeg,
                        input,
                        &arquivo,
                        &edicao,
                        cancel.flag(),
                        codificando,
                    )
                } else {
                    let opcoes = recipe.opcoes(ConvertOptions::default());
                    executor::conferir_alvo(input, format.id(), None, &opcoes)
                        .map_err(alvo_inviavel)?;
                    saida.unchanged = executor::basta_copiar(input, format.id(), &opcoes);
                    executor::converter(
                        &ffmpeg,
                        input,
                        &arquivo,
                        opcoes,
                        cancel.flag(),
                        codificando,
                    )
                }
            }
            Job::Effect { input, effects, .. } => {
                if let Some(curva) = &effects.curve {
                    let duracao = probe_duration(input).unwrap_or(0.0);
                    let edicao = EditOptions {
                        curva: Some(curva.clone().normalizada(duracao.max(0.1))),
                        ..Default::default()
                    };
                    edit_video(
                        &ffmpeg,
                        input,
                        &arquivo,
                        &edicao,
                        cancel.flag(),
                        codificando,
                    )
                } else {
                    // Efeito de tom/filtro exige faixa de áudio de verdade.
                    let precisa_audio = effects.pitch_st.is_some()
                        || effects.filter.is_some()
                        || matches!(effects.preset, Some(Preset::Nightcore | Preset::Daycore));
                    if precisa_audio && !probe_streams(input).map(|s| s.tem_audio).unwrap_or(false)
                    {
                        return Err(Failure::novo(
                            Code::Unsupported,
                            "Este efeito exige uma faixa de áudio na origem.",
                        ));
                    }
                    convert_file_with_options(
                        &ffmpeg,
                        input,
                        &arquivo,
                        opcoes_efeito(effects),
                        cancel.flag(),
                        codificando,
                    )
                }
            }
            Job::Edit { input, edit } => {
                let edicao = EditOptions {
                    trim_start: edit.start_ms.map(|v| v as f64 / 1000.0),
                    trim_end: edit.end_ms.map(|v| v as f64 / 1000.0),
                    precise: edit.precise,
                    mute: matches!(edit.sound, Sound::Mute),
                    replace_audio: match &edit.sound {
                        Sound::Replace { input, .. } => Some(input.clone()),
                        _ => None,
                    },
                    audio_offset_secs: match &edit.sound {
                        Sound::Replace { delay_ms, .. } => *delay_ms as f64 / 1000.0,
                        _ => 0.0,
                    },
                    audio_volume: match &edit.sound {
                        Sound::Replace { volume, .. } => *volume,
                        _ => 1.0,
                    },
                    keep_original_quiet: match &edit.sound {
                        Sound::Replace { mix_original, .. } => *mix_original,
                        _ => false,
                    },
                    curva: None,
                    strip_metadata: false,
                };
                edit_video(
                    &ffmpeg,
                    input,
                    &arquivo,
                    &edicao,
                    cancel.flag(),
                    &mut codificando,
                )
            }
            Job::Download {
                url,
                format,
                section,
            } => {
                let yt = find_ytdlp().ok_or_else(|| {
                    Failure::novo(Code::EngineMissing, "Motor yt-dlp não encontrado.")
                })?;
                let trecho = match section {
                    None => None,
                    Some(s) => Some(self.conferir_trecho(url, *s, cancel)?),
                };
                if let (Some(t), Some(pedido)) = (trecho, section) {
                    let ms = |s: f64| (s * 1000.0).round() as u64;
                    saida.section = Some((ms(t.inicio()), ms(t.fim())));
                    saida.notes.clear();
                    if ms(t.fim()) < pedido.end_ms {
                        saida
                            .notes
                            .push("O fim pedido passava do final da mídia e foi ajustado.".into());
                    }
                    if *format == Format::Mp4 {
                        saida.notes.push(
                            "O corte copia os dados: o MP4 pode guardar, marcados como ocultos, quadros desde o quadro-chave anterior ao início. Para um arquivo sem essa sobra, use edit com corte preciso sobre o resultado.".into(),
                        );
                    }
                }
                executor::baixar(
                    &yt,
                    Some(&ffmpeg),
                    url,
                    tmp.path(),
                    *format == Format::Mp3,
                    trecho,
                    cancel.flag(),
                    |p| {
                        on_event(Progress {
                            phase: Phase::Download,
                            fraction: Some(p),
                        });
                    },
                )
            }
        };
        if cancel.is_cancelled() {
            return Err(Failure::novo(Code::Cancelled, "Operação cancelada."));
        }
        match resultado {
            JobOutcome::Cancelled => Err(Failure::novo(Code::Cancelled, "Operação cancelada.")),
            JobOutcome::Failed(detalhe) => Err(falha_do_motor(
                &detalhe,
                matches!(request.job, Job::Download { .. }),
            )),
            JobOutcome::Done => {
                let nome_base = match entrada_do_job(&request.job) {
                    Some(entrada) => entrada.to_path_buf(),
                    None => {
                        arquivo = std::fs::read_dir(tmp.path())
                            .map_err(|_| {
                                Failure::novo(Code::PublishFailed, "Saída não encontrada.")
                            })?
                            .flatten()
                            .map(|e| e.path())
                            .find(|a| a.extension().is_some_and(|x| x == format.id()))
                            .ok_or_else(|| {
                                Failure::novo(
                                    Code::SourceUnavailable,
                                    "A origem não entregou o formato pedido.",
                                )
                            })?;
                        arquivo.clone()
                    }
                };
                saida.bytes = arquivo.metadata().map(|m| m.len()).unwrap_or(0);
                if saida.bytes == 0 {
                    return Err(Failure::novo(Code::ProcessFailed, "A saída ficou vazia."));
                }
                let alvo = match &request.job {
                    Job::Convert { options, .. } => options.target_mib,
                    Job::Recipe { recipe, .. } => {
                        recipe.opcoes(ConvertOptions::default()).target_size_mb
                    }
                    _ => None,
                };
                if alvo.is_some_and(|a| saida.bytes > (a * 1_048_576.0).floor() as u64) {
                    return Err(Failure::novo(
                        Code::TargetExceeded,
                        "A saída passou do tamanho alvo pedido.",
                    ));
                }
                on_event(Progress {
                    phase: Phase::Publish,
                    fraction: None,
                });
                saida.path =
                    publicar_exclusivo(&arquivo, &request.output_dir, &nome_base, format.id())
                        .map_err(|e| Failure::novo(Code::PublishFailed, e))?;
                saida.elapsed_ms = comeco.elapsed().as_millis() as u64;
                Ok(saida)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigos_e_saidas() {
        assert_eq!(Code::InvalidArgument.saida(), 2);
        assert_eq!(Code::EngineMissing.saida(), 3);
        assert_eq!(Code::Cancelled.saida(), 130);
        assert_eq!(Format::de_id("avif"), Some(Format::Avif));
        assert_eq!(Format::de_id("xyz"), None);
    }

    #[test]
    fn plano_sem_escrever() {
        let pasta = tempfile::tempdir().unwrap();
        let entrada = pasta.path().join("cena exemplo.png");
        std::fs::write(&entrada, b"ficticio").unwrap();
        let req = Request {
            job: Job::Convert {
                input: entrada,
                options: Conversion {
                    format: Format::Webp,
                    quality: Quality::Balanced,
                    strip_metadata: true,
                    target_mib: None,
                    social: None,
                    upscale_height: None,
                },
            },
            output_dir: pasta.path().join("saida"),
        };
        let plano = MotorLocal.plan(&req).unwrap();
        assert_eq!(plano.format, Format::Webp);
        assert!(!plano.network);
        assert!(!pasta.path().join("saida").exists());
    }

    fn efeito(e: Effects) -> Code {
        let job = Job::Effect {
            input: "nao-existe-exemplo.mp4".into(),
            format: Format::Mp4,
            effects: e,
        };
        let pedido = Request {
            job,
            output_dir: "saida".into(),
        };
        MotorLocal.plan(&pedido).unwrap_err().code
    }

    /// As faixas valem para quem chamar, não só para a CLI.
    #[test]
    fn regras_dos_efeitos_moram_no_nucleo() {
        let nada = Effects::default();
        assert_eq!(efeito(nada.clone()), Code::InvalidArgument);
        for speed in [0.2, 4.1, f64::NAN] {
            let e = Effects {
                speed: Some(speed),
                ..nada.clone()
            };
            assert_eq!(efeito(e), Code::InvalidArgument, "{speed}");
        }
        let tom = Effects {
            pitch_st: Some(13.0),
            ..nada.clone()
        };
        assert_eq!(efeito(tom), Code::InvalidArgument);
        let curva = Curva::de_texto("0:1,2:2").unwrap();
        for e in [
            Effects {
                curve: Some(curva.clone()),
                pitch_st: Some(2.0),
                ..nada.clone()
            },
            Effects {
                curve: Some(curva),
                reverse: true,
                ..nada.clone()
            },
            Effects {
                preset: Some(Preset::Nightcore),
                speed: Some(1.1),
                ..nada.clone()
            },
        ] {
            assert_eq!(efeito(e.clone()), Code::Conflict, "{e:?}");
        }
        let certo = Effects {
            speed: Some(2.0),
            ..nada
        };
        assert_eq!(efeito(certo), Code::InputNotFound, "só falta o arquivo");
    }

    #[test]
    fn trecho_e_link_sao_conferidos_antes_da_rede() {
        let plano = |url: &str, section| {
            MotorLocal.plan(&Request {
                job: Job::Download {
                    url: url.into(),
                    format: Format::Mp4,
                    section,
                },
                output_dir: "saida".into(),
            })
        };
        let trecho = |start_ms, end_ms| {
            Some(Section {
                start_ms,
                end_ms,
                allow_full_read: false,
            })
        };
        let bom = "https://example.org/filme";
        for (url, s) in [
            ("--exec=calc", None),
            ("https:///", None),
            ("file:///c:/x", None),
            ("https://eu:senha@example.org/", None),
            (bom, trecho(5000, 5000)),
            (bom, trecho(9000, 5000)),
            (bom, trecho(u64::MAX, 1)),
        ] {
            let erro = plano(url, s).unwrap_err();
            assert_eq!(erro.code, Code::InvalidArgument, "{url} {s:?}");
        }
        assert!(plano(bom, None).unwrap().notes.is_empty());
        let com = plano(bom, trecho(1000, 2000)).unwrap();
        assert!(com.network && com.notes[0].contains("CHOICE_REQUIRED"));
    }

    #[test]
    fn plano_do_lote_nao_promete_o_mesmo_nome_duas_vezes() {
        let pasta = tempfile::tempdir().unwrap();
        let saida = pasta.path().join("saida");
        let jobs: Vec<Job> = ["a.mov", "a.mkv", "foto.png", "sumiu.mp4"]
            .iter()
            .map(|n| {
                let input = pasta.path().join(n);
                if *n != "sumiu.mp4" {
                    std::fs::write(&input, b"ficticio").unwrap();
                }
                Job::Recipe {
                    input,
                    recipe: ReceitaPronta::Vertical,
                }
            })
            .collect();
        let planos = MotorLocal.plan_batch(&jobs, &saida);
        let destino = |i: usize| planos[i].as_ref().unwrap().candidate.clone().unwrap();
        assert_eq!(destino(0), saida.join("a.mp4"));
        assert_eq!(destino(1), saida.join("a (1).mp4"));
        let foto = planos[2].as_ref().unwrap_err();
        assert_eq!(foto.code, Code::Unsupported);
        assert!(foto.detail.as_ref().unwrap().contains("light-image"));
        assert_eq!(planos[3].as_ref().unwrap_err().code, Code::InputNotFound);
        assert!(!saida.exists());
        let resumo = falha_do_lote(&planos).unwrap();
        assert_eq!(resumo.code, Code::BatchIncomplete);
        assert_eq!(resumo.code.saida(), 6);
        assert!(falha_do_lote(&planos[..2]).is_none());
    }

    #[test]
    fn erro_do_motor_vira_codigo_util_e_nao_vaza_link() {
        let f = falha_do_motor(
            "ERROR: [generic] Unable to download webpage: getaddrinfo failed\n",
            true,
        );
        assert_eq!(f.code, Code::NetworkFailed);
        let f = falha_do_motor(
            "aviso\nERROR: https://cdn.example.org/a?sig=segredo HTTP Error 404: Not Found",
            true,
        );
        assert_eq!(f.code, Code::SourceUnavailable);
        assert_eq!(
            f.detail.as_deref(),
            Some("ERROR: <link> HTTP Error 404: Not Found")
        );
        let f = falha_do_motor(
            "av_interleaved_write_frame(): No space left on device",
            false,
        );
        assert_eq!((f.code, f.code.saida()), (Code::NoSpace, 5));
        assert_eq!(falha_do_motor("", false).detail, None);
    }

    #[test]
    fn sinal_compartilhado() {
        let a = Cancel::default();
        let b = a.clone();
        assert!(!a.is_cancelled());
        b.cancel();
        assert!(a.is_cancelled());
    }
}
