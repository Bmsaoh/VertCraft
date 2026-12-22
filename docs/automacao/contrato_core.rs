//! Contrato proposto para vertcraft-core v1. Só tipos e interfaces.
//! Esta unidade não vinculada à GUI pode ser compilada como biblioteca.
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Video,
    Audio,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpg,
    Webp,
    Bmp,
    Gif,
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
pub enum Quality {
    High,
    Balanced,
    Light,
}
pub enum Social {
    Vertical,
    Square,
    Wide,
}
pub enum PresetGroup {
    Quality,
    Social,
    Effect,
}
pub enum AudioFilter {
    BassBoost,
    Muffled,
    Radio,
    Echo,
}
pub enum Preset {
    Nightcore,
    Daycore,
    Shitpost { intensity: u8 },
    Psychedelic,
}
pub struct Conversion {
    pub format: Format,
    pub quality: Quality,
    pub strip_metadata: bool,
    pub target_mib: Option<f64>,
    pub social: Option<Social>,
}
pub struct Effects {
    pub preset: Option<Preset>,
    pub speed: Option<f64>,
    pub pitch_st: Option<f64>,
    pub reverse: bool,
    pub filter: Option<AudioFilter>,
}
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
pub struct Edit {
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub precise: bool,
    pub sound: Sound,
}
pub enum Job {
    Convert {
        input: PathBuf,
        options: Conversion,
    },
    Download {
        url: String,
        format: Format,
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
}
pub struct Request {
    pub job: Job,
    pub output_dir: PathBuf,
}
pub enum Tool {
    Ffmpeg,
    Ffprobe,
    YtDlp,
}
pub struct EngineVersion {
    pub name: Tool,
    pub version: String,
}
pub struct Plan {
    pub candidate: Option<PathBuf>,
    pub format: Format,
    pub engines: Vec<Tool>,
    pub network: bool,
}
pub struct Output {
    pub path: PathBuf,
    pub bytes: u64,
    pub format: Format,
}
pub enum Phase {
    Probe,
    Download,
    Encode,
    Merge,
    Publish,
}
pub struct Progress {
    pub phase: Phase,
    pub fraction: Option<f32>,
}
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
}
pub struct Failure {
    pub code: Code,
    pub message: String,
    pub detail: Option<String>,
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
    fn formats(&self, kind: Kind) -> &'static [Format];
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
// Exemplo de consumidor, sem depender do eframe ou de um parser de terminal.
pub fn imagem_webp(
    core: &dyn Engine,
    arquivo: &Path,
    destino: &Path,
    cancel: &Cancel,
    emitir: &mut dyn FnMut(Progress),
) -> Outcome<Output> {
    let options = Conversion {
        format: Format::Webp,
        quality: Quality::Balanced,
        strip_metadata: true,
        target_mib: None,
        social: None,
    };
    let req = Request {
        job: Job::Convert {
            input: arquivo.to_owned(),
            options,
        },
        output_dir: destino.to_owned(),
    };
    core.plan(&req)?;
    core.run(req, cancel, emitir)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sinal_compartilhado() {
        let a = Cancel::default();
        let b = a.clone();
        assert!(!a.is_cancelled());
        b.cancel();
        assert!(a.is_cancelled());
    }
}
