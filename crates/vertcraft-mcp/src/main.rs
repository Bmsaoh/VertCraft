//! Servidor MCP local do VertCraft, por stdio (JSON-RPC 2.0, uma
//! mensagem JSON por linha). Casca fina sobre o `vertcraft-core`: as
//! ferramentas espelham o contrato do CLI, sem duplicar lógica.
//!
//! Sem rede exposta, sem token, sem porta: quem chama é o cliente MCP
//! local que lançou este processo, e só os caminhos passados nas
//! chamadas são tocados. Nunca sobrescreve saída (o core publica com
//! sufixo em colisão).

mod fila;

use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fila::Fila;
use serde_json::{json, Map, Value};
use vertcraft_core::contrato::*;
use vertcraft_core::receitas::{todas, ReceitaPronta};
use vertcraft_core::{atualizacao, resposta, Curva, MediaKind};

/// Quanto se espera os motores pararem quando o cliente vai embora.
const PRAZO_FIM: Duration = Duration::from_secs(10);
/// Quanto um pedido de status ou cancelamento pode segurar a resposta.
const ESPERA_MAXIMA_MS: u64 = 60_000;

fn erro(code: Code, mensagem: impl Into<String>) -> Failure {
    Failure::novo(code, mensagem)
}

fn invalido(mensagem: impl Into<String>) -> Failure {
    erro(Code::InvalidArgument, mensagem)
}

/// Falha de uma chamada. Um lote traz junto o que deu certo.
#[derive(Clone)]
struct Falha {
    erro: Failure,
    lote: Option<Value>,
}

impl From<Failure> for Falha {
    fn from(erro: Failure) -> Self {
        Self { erro, lote: None }
    }
}

type Resposta = Result<Value, Falha>;

/// Onde uma tarefa está. `tarefa` é a posição e o total, só num lote.
#[derive(Clone, Copy)]
struct Passo {
    tarefa: Option<(usize, usize)>,
    fase: Phase,
    fracao: Option<f32>,
}

/// O texto JSON do núcleo, o mesmo que a CLI imprime.
fn valor(texto: String) -> Value {
    serde_json::from_str(&texto).expect("o núcleo escreve JSON válido")
}

/// Argumentos validados de uma ferramenta: objeto JSON com chaves
/// conhecidas; chave desconhecida é erro, nunca ignorada em silêncio.
struct Args<'a>(&'a Map<String, Value>);

impl<'a> Args<'a> {
    fn novo(valor: &'a Value, permitidas: &[&str]) -> Result<Self, Failure> {
        let mapa = valor
            .as_object()
            .ok_or_else(|| invalido("arguments precisa ser um objeto JSON."))?;
        for chave in mapa.keys() {
            if !permitidas.contains(&chave.as_str()) {
                return Err(invalido(format!("Argumento desconhecido: {chave}.")));
            }
        }
        Ok(Self(mapa))
    }
    fn texto(&self, chave: &str) -> Result<Option<&str>, Failure> {
        match self.0.get(chave) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_str()
                .map(Some)
                .ok_or_else(|| invalido(format!("{chave} precisa ser texto."))),
        }
    }
    fn texto_obrigatorio(&self, chave: &str) -> Result<&str, Failure> {
        self.texto(chave)?
            .ok_or_else(|| invalido(format!("Falta o argumento obrigatório {chave}.")))
    }
    fn caminho(&self, chave: &str) -> Result<PathBuf, Failure> {
        Ok(PathBuf::from(self.texto_obrigatorio(chave)?))
    }
    fn numero(&self, chave: &str) -> Result<Option<f64>, Failure> {
        match self.0.get(chave) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_f64()
                .map(Some)
                .ok_or_else(|| invalido(format!("{chave} precisa ser número."))),
        }
    }
    fn inteiro(&self, chave: &str) -> Result<Option<i64>, Failure> {
        match self.numero(chave)? {
            None => Ok(None),
            Some(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => Ok(Some(n as i64)),
            Some(_) => Err(invalido(format!("{chave} precisa ser inteiro."))),
        }
    }
    /// Milissegundos: inteiro que não pode ser negativo.
    fn milissegundos(&self, chave: &str) -> Result<Option<u64>, Failure> {
        self.inteiro(chave)?
            .map(|v| {
                u64::try_from(v).map_err(|_| invalido(format!("{chave} não pode ser negativo.")))
            })
            .transpose()
    }
    fn tem(&self, chave: &str) -> bool {
        self.0.get(chave).is_some_and(|v| !v.is_null())
    }
    fn textos(&self, chave: &str) -> Result<Vec<String>, Failure> {
        let itens = self.0.get(chave).and_then(Value::as_array);
        itens
            .filter(|l| !l.is_empty())
            .and_then(|l| l.iter().map(|v| v.as_str().map(String::from)).collect())
            .ok_or_else(|| {
                invalido(format!(
                    "{chave} precisa ser uma lista de textos, com ao menos um."
                ))
            })
    }
    fn booleano(&self, chave: &str) -> Result<bool, Failure> {
        match self.0.get(chave) {
            None | Some(Value::Null) => Ok(false),
            Some(v) => v
                .as_bool()
                .ok_or_else(|| invalido(format!("{chave} precisa ser true ou false."))),
        }
    }
}

fn formato(args: &Args, chave: &str) -> Result<Format, Failure> {
    let id = args.texto_obrigatorio(chave)?;
    Format::de_id(id).ok_or_else(|| invalido(format!("Formato desconhecido: {id}.")))
}

/// O que uma ferramenta de trabalho vai fazer, já conferido.
enum Acao {
    Uma {
        pedido: Request,
        detalhes: bool,
    },
    Lote {
        jobs: Vec<Job>,
        entradas: Vec<String>,
        pasta: PathBuf,
    },
}

struct Preparada {
    acao: Acao,
    dry_run: bool,
    segundo_plano: bool,
}

const OPCOES_DE_CONVERSAO: [&str; 7] = [
    "to",
    "quality",
    "strip_metadata",
    "social",
    "target_mib",
    "upscale_height",
    "recipe",
];
const OPCOES_DE_EFEITO: [&str; 7] = [
    "speed",
    "pitch_st",
    "reverse",
    "curve",
    "pitch_follow",
    "preset",
    "intensity",
];
/// Valem em toda ferramenta que grava um arquivo.
const COMUNS: [&str; 4] = ["output_dir", "dry_run", "details", "background"];

fn permitidas<'a>(listas: &[&[&'a str]]) -> Vec<&'a str> {
    listas.concat()
}

fn conversao(args: &Args) -> Result<Conversion, Failure> {
    let quality = match args.texto("quality")?.unwrap_or("balanced") {
        "high" => Quality::High,
        "balanced" => Quality::Balanced,
        "light" => Quality::Light,
        outro => return Err(invalido(format!("quality desconhecida: {outro}."))),
    };
    let social = match args.texto("social")? {
        None => None,
        Some("vertical") => Some(Social::Vertical),
        Some("square") => Some(Social::Square),
        Some("wide") => Some(Social::Wide),
        Some(outro) => return Err(invalido(format!("social desconhecido: {outro}."))),
    };
    let target_mib = args.numero("target_mib")?;
    if target_mib.is_some() && !matches!(quality, Quality::Balanced) {
        return Err(erro(
            Code::Conflict,
            "O tamanho alvo já define a qualidade; não combine target_mib com quality.",
        ));
    }
    let upscale_height = match args.inteiro("upscale_height")? {
        None => None,
        Some(h) => {
            Some(u32::try_from(h).map_err(|_| invalido("upscale_height vai de 144 a 4320."))?)
        }
    };
    Ok(Conversion {
        format: formato(args, "to")?,
        quality,
        strip_metadata: args.booleano("strip_metadata")?,
        target_mib,
        social,
        upscale_height,
    })
}

/// Opções que mudariam o resultado se fossem atendidas. O valor padrão
/// escrito por extenso não conta: muitos clientes mandam todos.
fn pedidas<'a>(args: &Args, opcoes: &[&'a str]) -> Vec<&'a str> {
    let padrao = |v: &Value| matches!(v, Value::Null | Value::Bool(false)) || v == "balanced";
    let pedida = |o: &&&str| args.0.get(**o).is_some_and(|v| !padrao(v));
    opcoes.iter().filter(pedida).copied().collect()
}

fn sem_mistura(args: &Args, com: &str, opcoes: &[&str]) -> Result<(), Failure> {
    match pedidas(args, opcoes).first() {
        None => Ok(()),
        Some(o) => Err(erro(
            Code::Conflict,
            format!("Não combine {com} com {o}; faça em duas chamadas."),
        )),
    }
}

/// Receita pronta ou conversão com opções. O arquivo entra depois.
fn tarefa_de_conversao(args: &Args) -> Result<Job, Failure> {
    let input = PathBuf::new();
    if let Some(id) = args.texto("recipe")? {
        let recipe = ReceitaPronta::de_id(id).ok_or_else(|| {
            let ids: Vec<_> = todas().map(|r| r.id()).collect();
            invalido(format!("recipe desconhecida: {id}."))
                .com_detalhe(format!("Existem: {}.", ids.join(", ")))
        })?;
        sem_mistura(args, "recipe", &OPCOES_DE_CONVERSAO[..6])?;
        return Ok(Job::Recipe { input, recipe });
    }
    if !args.tem("to") {
        return Err(invalido(
            "Diga o que fazer: to (formato) ou recipe (receita pronta).",
        ));
    }
    Ok(Job::Convert {
        input,
        options: conversao(args)?,
    })
}

fn preset(args: &Args) -> Result<Option<Preset>, Failure> {
    let intensidade = match args.inteiro("intensity")? {
        None => None,
        Some(i) if (1..=100).contains(&i) => Some(i as u8),
        Some(_) => return Err(invalido("intensity vai de 1 a 100.")),
    };
    let preset = match args.texto("preset")? {
        None => None,
        Some("nightcore") => Some(Preset::Nightcore),
        Some("daycore") => Some(Preset::Daycore),
        Some("shitpost") => Some(Preset::Shitpost {
            intensity: intensidade
                .ok_or_else(|| invalido("preset shitpost exige intensity de 1 a 100."))?,
        }),
        Some("psychedelic") => Some(Preset::Psychedelic {
            intensity: intensidade.unwrap_or(50),
        }),
        Some(outro) => return Err(invalido(format!("preset desconhecido: {outro}."))),
    };
    if intensidade.is_some() && preset.is_none() {
        return Err(invalido(
            "intensity só vale com preset shitpost ou psychedelic.",
        ));
    }
    Ok(preset)
}

fn efeitos(args: &Args) -> Result<Effects, Failure> {
    let filter = match args.texto("audio_filter")? {
        None => None,
        Some("bass-boost") => Some(AudioFilter::BassBoost),
        Some("muffled") => Some(AudioFilter::Muffled),
        Some("radio") => Some(AudioFilter::Radio),
        Some("echo") => Some(AudioFilter::Echo),
        Some(outro) => return Err(invalido(format!("audio_filter desconhecido: {outro}."))),
    };
    let curve = match args.texto("curve")? {
        None => None,
        Some(texto) => {
            let mut curva =
                Curva::de_texto(texto).map_err(|e| invalido(format!("curve inválida: {e}")))?;
            curva.pitch_acompanha = args.booleano("pitch_follow")?;
            Some(curva)
        }
    };
    Ok(Effects {
        preset: preset(args)?,
        speed: args.numero("speed")?,
        pitch_st: args.numero("pitch_st")?,
        reverse: args.booleano("reverse")?,
        filter,
        curve,
    })
}

/// `vertcraft_convert` também aceita efeito ou corte (spec MCP). Cada
/// chamada faz uma coisa só: a mistura é recusada, nunca ignorada.
fn job_de_convert(args: &Args) -> Result<Job, Failure> {
    const CORTE: [&str; 2] = ["trim_start_ms", "trim_end_ms"];
    let tem_corte = !pedidas(args, &CORTE).is_empty();
    let tem_efeito = !pedidas(args, &OPCOES_DE_EFEITO).is_empty();
    let input = args.caminho("input")?;
    if args.tem("recipe") {
        sem_mistura(args, "recipe", &OPCOES_DE_EFEITO)?;
        sem_mistura(args, "recipe", &CORTE)?;
    }
    if tem_efeito && tem_corte {
        return Err(erro(
            Code::Conflict,
            "Efeito e corte na mesma chamada não combinam; faça em duas chamadas.",
        ));
    }
    if tem_corte {
        sem_mistura(args, "corte", &OPCOES_DE_CONVERSAO[1..])?;
        if formato(args, "to")? != Format::Mp4 {
            return Err(invalido("Corte (trim) sai em mp4."));
        }
        return Ok(Job::Edit {
            input,
            edit: Edit {
                start_ms: args.milissegundos("trim_start_ms")?,
                end_ms: args.milissegundos("trim_end_ms")?,
                precise: true,
                sound: Sound::Keep,
            },
        });
    }
    if tem_efeito {
        sem_mistura(args, "efeito", &OPCOES_DE_CONVERSAO[1..])?;
        return Ok(Job::Effect {
            input,
            format: formato(args, "to")?,
            effects: efeitos(args)?,
        });
    }
    Ok(tarefa_de_conversao(args)?.with_input(input))
}

fn job_de_edit(args: &Args) -> Result<Job, Failure> {
    let mute = args.booleano("mute")?;
    let sound = match args.texto("replace_audio")? {
        Some(_) if mute => {
            return Err(erro(
                Code::Conflict,
                "Escolha entre remover o áudio e trocar a trilha.",
            )
            .com_detalhe("mute e replace_audio são incompatíveis."))
        }
        Some(audio) => Sound::Replace {
            input: PathBuf::from(audio),
            delay_ms: u32::try_from(args.milissegundos("delay_ms")?.unwrap_or(0))
                .map_err(|_| invalido("delay_ms vai de 0 a 10000."))?,
            volume: args.numero("volume")?.unwrap_or(1.0),
            mix_original: args.booleano("mix_original")?,
        },
        None if mute => Sound::Mute,
        None => Sound::Keep,
    };
    Ok(Job::Edit {
        input: args.caminho("input")?,
        edit: Edit {
            start_ms: args.milissegundos("start_ms")?,
            end_ms: args.milissegundos("end_ms")?,
            precise: args.booleano("precise")?,
            sound,
        },
    })
}

/// Lê os argumentos de uma ferramenta que trabalha em arquivos. `None`
/// quando `nome` é uma consulta.
fn preparar(nome: &str, argumentos: &Value) -> Result<Option<Preparada>, Failure> {
    let novo = |listas: &[&[&str]]| {
        Args::novo(argumentos, &permitidas(&[&permitidas(listas), &COMUNS[..]]))
    };
    let (args, job) = match nome {
        "vertcraft_convert" => {
            let args = novo(&[
                &["input", "trim_start_ms", "trim_end_ms"],
                &OPCOES_DE_CONVERSAO,
                &OPCOES_DE_EFEITO,
            ])?;
            let job = job_de_convert(&args)?;
            (args, job)
        }
        "vertcraft_download" => {
            let args = novo(&[&[
                "url",
                "to",
                "quality",
                "start_ms",
                "end_ms",
                "allow_full_read",
            ]])?;
            match args.texto("quality")?.unwrap_or("best") {
                "best" => {}
                outro => {
                    return Err(erro(
                        Code::Unsupported,
                        format!("quality {outro} ainda não é suportada no download; use best."),
                    ))
                }
            }
            let job = Job::Download {
                url: args.texto_obrigatorio("url")?.to_string(),
                format: formato(&args, "to")?,
                section: Section::from_parts(
                    args.milissegundos("start_ms")?,
                    args.milissegundos("end_ms")?,
                    args.booleano("allow_full_read")?,
                )?,
            };
            (args, job)
        }
        "vertcraft_effect" => {
            let args = novo(&[&["input", "to", "audio_filter"], &OPCOES_DE_EFEITO])?;
            let job = Job::Effect {
                input: args.caminho("input")?,
                format: formato(&args, "to")?,
                effects: efeitos(&args)?,
            };
            (args, job)
        }
        "vertcraft_edit" => {
            let args = novo(&[&[
                "input",
                "start_ms",
                "end_ms",
                "precise",
                "mute",
                "replace_audio",
                "delay_ms",
                "volume",
                "mix_original",
            ]])?;
            let job = job_de_edit(&args)?;
            (args, job)
        }
        "vertcraft_batch" => {
            // Um lote sempre vem com detalhes: `details` não existe aqui.
            let extras = ["inputs", "output_dir", "dry_run", "background"];
            let args = Args::novo(argumentos, &permitidas(&[&extras, &OPCOES_DE_CONVERSAO]))?;
            let job = tarefa_de_conversao(&args)?;
            (args, job)
        }
        _ => return Ok(None),
    };
    let output_dir = args.caminho("output_dir")?;
    let acao = if nome == "vertcraft_batch" {
        let entradas = args.textos("inputs")?;
        Acao::Lote {
            jobs: entradas.iter().map(|e| job.with_input(e)).collect(),
            entradas,
            pasta: output_dir,
        }
    } else {
        Acao::Uma {
            detalhes: args.booleano("details")? || job.always_detailed(),
            pedido: Request { job, output_dir },
        }
    };
    let preparada = Preparada {
        acao,
        dry_run: args.booleano("dry_run")?,
        segundo_plano: args.booleano("background")?,
    };
    if preparada.dry_run && preparada.segundo_plano {
        return Err(erro(
            Code::Conflict,
            "dry_run responde na hora; não combine com background.",
        ));
    }
    Ok(Some(preparada))
}

fn fechar_lote<T>(resultados: &[Outcome<T>], lote: Value) -> Resposta {
    match falha_do_lote(resultados) {
        None => Ok(lote),
        Some(erro) => Err(Falha {
            erro,
            lote: Some(lote),
        }),
    }
}

fn planejar(acao: &Acao) -> Resposta {
    match acao {
        Acao::Uma { pedido, .. } => Ok(valor(resposta::plano(&MotorLocal.plan(pedido)?))),
        Acao::Lote {
            jobs,
            entradas,
            pasta,
        } => {
            let planos = MotorLocal.plan_batch(jobs, pasta);
            fechar_lote(&planos, valor(resposta::plano_do_lote(entradas, &planos)))
        }
    }
}

fn rodar(acao: Acao, cancel: &Cancel, passo: &mut dyn FnMut(Passo)) -> Resposta {
    let motor = MotorLocal;
    match acao {
        Acao::Uma { pedido, detalhes } => {
            let saida = motor.run(pedido, cancel, &mut |p| {
                passo(Passo {
                    tarefa: None,
                    fase: p.phase,
                    fracao: p.fraction,
                })
            })?;
            Ok(valor(if detalhes {
                resposta::arquivo_com_detalhes(&motor, &saida)
            } else {
                resposta::arquivo(&saida, None)
            }))
        }
        Acao::Lote {
            jobs,
            entradas,
            pasta,
        } => {
            let total = jobs.len();
            let resultados = motor.run_batch(jobs, &pasta, cancel, &mut |i, evento| {
                if let BatchEvent::Progress(p) = evento {
                    passo(Passo {
                        tarefa: Some((i, total)),
                        fase: p.phase,
                        fracao: p.fraction,
                    });
                }
            });
            let lote = valor(resposta::lote(&motor, &entradas, &resultados));
            fechar_lote(&resultados, lote)
        }
    }
}

/// Um pânico vira resposta de erro: o cliente nunca fica esperando.
fn protegido(tarefa: impl FnOnce() -> Resposta) -> Resposta {
    catch_unwind(AssertUnwindSafe(tarefa)).unwrap_or_else(|_| {
        Err(erro(
            Code::Internal,
            "Erro interno inesperado; nada foi publicado.",
        )
        .into())
    })
}

fn chamar(
    nome: &str,
    argumentos: &Value,
    fila: &Fila,
    cancel: &Cancel,
    passo: &mut dyn FnMut(Passo),
) -> Resposta {
    match preparar(nome, argumentos)? {
        None => consultar(nome, argumentos, cancel),
        Some(p) if p.dry_run => planejar(&p.acao),
        Some(p) if p.segundo_plano => {
            // Erro que dá para ver já aparece agora, não no status.
            if let Acao::Uma { pedido, .. } = &p.acao {
                MotorLocal.plan(pedido)?;
            }
            Ok(fila.entrar(nome, p.acao))
        }
        Some(p) => rodar(p.acao, cancel, passo),
    }
}

fn consultar(nome: &str, argumentos: &Value, cancel: &Cancel) -> Resposta {
    let motor = MotorLocal;
    let versoes = |lista: &[EngineVersion]| {
        lista
            .iter()
            .map(|v| json!({"name": v.name.id(), "version": v.version}))
            .collect::<Vec<_>>()
    };
    match nome {
        "vertcraft_formats" => {
            let args = Args::novo(argumentos, &["kind"])?;
            let kind = match args.texto_obrigatorio("kind")? {
                "image" => Kind::Image,
                "video" => Kind::Video,
                "audio" => Kind::Audio,
                outro => return Err(invalido(format!("kind desconhecido: {outro}.")).into()),
            };
            let motores = motor
                .check(&[Tool::Ffmpeg, Tool::Ffprobe, Tool::YtDlp])
                .map(|v| versoes(&v))
                .unwrap_or_default();
            Ok(json!({
                "type": "formats",
                "kind": kind.id(),
                "outputs": motor.formats(kind).iter().map(|f| f.id()).collect::<Vec<_>>(),
                "engines": motores,
            }))
        }
        "vertcraft_presets" => {
            let args = Args::novo(argumentos, &["group"])?;
            let id = args.texto_obrigatorio("group")?;
            let grupo = match id {
                "quality" => PresetGroup::Quality,
                "social" => PresetGroup::Social,
                "effect" => PresetGroup::Effect,
                outro => return Err(invalido(format!("group desconhecido: {outro}.")).into()),
            };
            Ok(json!({"type": "presets", "group": id, "ids": motor.presets(grupo)}))
        }
        "vertcraft_recipes" => {
            let args = Args::novo(argumentos, &["kind", "input"])?;
            let kind = match args.texto("kind")? {
                None => None,
                Some("image") => Some(MediaKind::Image),
                Some("video") => Some(MediaKind::Video),
                Some("audio") => Some(MediaKind::Audio),
                Some(outro) => return Err(invalido(format!("kind desconhecido: {outro}.")).into()),
            };
            let Some(input) = args.texto("input")? else {
                return Ok(valor(resposta::receitas(kind, None)));
            };
            if kind.is_some() {
                return Err(erro(
                    Code::Conflict,
                    "Use kind ou input: o arquivo já diz o tipo.",
                )
                .into());
            }
            let input = PathBuf::from(input);
            let bytes = motor.inspect_file(&input)?.bytes;
            Ok(valor(resposta::receitas(None, Some((&input, bytes)))))
        }
        "vertcraft_check" => {
            let args = Args::novo(argumentos, &["for"])?;
            let ferramentas: &[Tool] = match args.texto("for")?.unwrap_or("all") {
                "convert" | "effect" | "edit" => &[Tool::Ffmpeg, Tool::Ffprobe],
                "download" | "all" => &[Tool::Ffmpeg, Tool::Ffprobe, Tool::YtDlp],
                outro => return Err(invalido(format!("for desconhecido: {outro}.")).into()),
            };
            Ok(json!({"type": "check", "tools": versoes(&motor.check(ferramentas)?)}))
        }
        "vertcraft_probe" => {
            let args = Args::novo(argumentos, &["input", "url"])?;
            match (args.texto("input")?, args.texto("url")?) {
                (Some(_), Some(_)) => Err(erro(
                    Code::Conflict,
                    "Sonde um arquivo (input) ou um link (url), um de cada vez.",
                )
                .into()),
                (None, None) => Err(invalido("Informe input (arquivo) ou url (link).").into()),
                (None, Some(url)) => Ok(valor(resposta::link(&motor.inspect_link(url, cancel)?))),
                (Some(input), None) => {
                    let info = motor.inspect_file(&PathBuf::from(input))?;
                    if info.kind == MediaKind::Unknown {
                        return Err(erro(
                            Code::Unsupported,
                            "Não reconheci o tipo deste arquivo pela extensão.",
                        )
                        .into());
                    }
                    Ok(valor(resposta::sonda(&info)))
                }
            }
        }
        "vertcraft_update_check" => {
            let _ = Args::novo(argumentos, &[])?;
            let release = atualizacao::buscar_release().map_err(|e| {
                erro(
                    Code::NetworkFailed,
                    format!("Não foi possível verificar atualizações: {e}"),
                )
            })?;
            let notas = release
                .notas
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with('#'))
                .unwrap_or("")
                .chars()
                .take(200)
                .collect::<String>();
            Ok(json!({
                "type": "update",
                "current": atualizacao::VERSAO_ATUAL,
                "latest": release.versao,
                "available": atualizacao::versao_maior(&release.versao, atualizacao::VERSAO_ATUAL),
                "notes": notas,
            }))
        }
        outro => Err(invalido(format!("Ferramenta desconhecida: {outro}.")).into()),
    }
}

fn schema(propriedades: Value, obrigatorias: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": propriedades,
        "required": obrigatorias,
        "additionalProperties": false,
    })
}

fn texto(descricao: &str) -> Value {
    json!({"type": "string", "description": descricao})
}
fn booleano(descricao: &str) -> Value {
    json!({"type": "boolean", "description": descricao})
}
fn numero(descricao: &str) -> Value {
    json!({"type": "number", "description": descricao})
}
fn enumeracao(valores: &[&str], descricao: &str) -> Value {
    json!({"type": "string", "enum": valores, "description": descricao})
}

const FORMATOS: &[&str] = &[
    "mp4", "webm", "mkv", "mov", "gif", "png", "jpg", "webp", "bmp", "tiff", "avif", "ico", "mp3",
    "m4a", "wav", "ogg", "flac",
];

const INSTRUCOES: &str = "Conversor e downloader de mídia local. Use vertcraft_probe antes de converter (input para arquivo, url para link), dry_run para planejar sem escrever, e confira structuredContent. vertcraft_recipes lista receitas prontas; vertcraft_batch aplica uma receita ou conversão a vários arquivos. Tarefa longa: background true, depois vertcraft_job_status e vertcraft_job_cancel. Saídas nunca sobrescrevem arquivos existentes. CHOICE_REQUIRED pede uma decisão da pessoa: pergunte, não escolha por ela.";

fn inteiro(minimo: u64, descricao: &str) -> Value {
    json!({"type": "integer", "minimum": minimo, "description": descricao})
}

/// Junta às propriedades de uma ferramenta as que valem em todas.
fn com_comuns(mut propriedades: Value, detalhes: bool) -> Value {
    propriedades["output_dir"] = texto("Pasta de saída");
    propriedades["dry_run"] = booleano("Só validar e planejar, sem escrever nem usar a rede");
    propriedades["background"] = booleano(
        "Roda em segundo plano e devolve um job_id na hora; acompanhe com vertcraft_job_status",
    );
    if detalhes {
        propriedades["details"] =
            booleano("Acrescenta ao resultado tempo, tamanho de entrada e medidas da mídia");
    }
    propriedades
}

fn opcoes_de_conversao() -> Value {
    let ids: Vec<_> = todas().map(|r| r.id()).collect();
    json!({
        "to": enumeracao(FORMATOS, "Formato de saída. Obrigatório sem recipe"),
        "recipe": enumeracao(&ids, "Receita pronta, no lugar de to e das outras opções. Veja vertcraft_recipes"),
        "quality": enumeracao(&["high","balanced","light"], "Qualidade (padrão balanced)"),
        "strip_metadata": booleano("Remover metadados EXIF/GPS"),
        "social": enumeracao(&["vertical","square","wide"], "Preset social 9:16, 1:1 ou 16:9 (vídeo para vídeo)"),
        "target_mib": numero("Tamanho alvo em MiB (vídeo MP4/MKV/MOV)"),
        "upscale_height": numero("Ampliar até esta altura (720, 1080, 2160) com redimensionamento aprimorado, sem inventar detalhe"),
    })
}

fn unir(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

fn ferramentas() -> Value {
    json!([
        {
            "name": "vertcraft_formats",
            "description": "Formatos de saída para uma classe de mídia (image, video ou audio). TIFF/AVIF/ICO só onde o motor suporta.",
            "inputSchema": schema(json!({"kind": enumeracao(&["image","video","audio"], "Classe da mídia de entrada")}), &["kind"])
        },
        {
            "name": "vertcraft_presets",
            "description": "Presets disponíveis por grupo (quality, social ou effect).",
            "inputSchema": schema(json!({"group": enumeracao(&["quality","social","effect"], "Grupo de presets")}), &["group"])
        },
        {
            "name": "vertcraft_check",
            "description": "Confere presença e versão dos motores (ffmpeg, ffprobe, yt-dlp).",
            "inputSchema": schema(json!({"for": enumeracao(&["convert","download","effect","edit","all"], "Operação alvo")}), &[])
        },
        {
            "name": "vertcraft_probe",
            "description": "Sonda um arquivo (tipo, duração, dimensões, codecs, tamanho) ou um link (título, duração e se dá para baixar só um trecho). Informe input ou url.",
            "inputSchema": schema(json!({
                "input": texto("Caminho do arquivo"),
                "url": texto("Link público HTTP(S). Usa a rede, não baixa a mídia")
            }), &[])
        },
        {
            "name": "vertcraft_recipes",
            "description": "Receitas prontas, as mesmas da interface. Com input, só as que servem para o arquivo, com o formato de saída e se vale a pena (needed).",
            "inputSchema": schema(json!({
                "kind": enumeracao(&["image","video","audio"], "Só as deste tipo"),
                "input": texto("Só as que servem para este arquivo")
            }), &[])
        },
        {
            "name": "vertcraft_convert",
            "description": "Converte um arquivo na pasta de saída, sem sobrescrever: com to (formato e opções) ou recipe (receita pronta). Efeito, corte e conversão com opções não se misturam na mesma chamada. dry_run só planeja.",
            "inputSchema": schema(com_comuns(unir(opcoes_de_conversao(), json!({
                "input": texto("Caminho do arquivo de entrada"),
                "speed": numero("Velocidade 0.25 a 4 (efeito)"),
                "pitch_st": numero("Tom em semitons, -12 a 12 (efeito)"),
                "reverse": booleano("Reproduzir ao contrário (efeito)"),
                "curve": texto("Curva de velocidade \"tempo:velocidade,...\" (efeito)"),
                "pitch_follow": booleano("Tom acompanha a curva"),
                "preset": enumeracao(&["nightcore","daycore","shitpost","psychedelic"], "Preset de efeito"),
                "intensity": numero("Intensidade 1-100 do preset"),
                "trim_start_ms": inteiro(0, "Corte: início em ms (sai em mp4)"),
                "trim_end_ms": inteiro(0, "Corte: fim em ms (sai em mp4)")
            })), true), &["input","output_dir"])
        },
        {
            "name": "vertcraft_batch",
            "description": "Aplica a mesma conversão ou receita a vários arquivos, um de cada vez. Uma falha não para os outros; o resultado traz cada tarefa com seu arquivo ou erro.",
            "inputSchema": schema(com_comuns(unir(opcoes_de_conversao(), json!({
                "inputs": {"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "Caminhos dos arquivos de entrada, na ordem"}
            })), false), &["inputs","output_dir"])
        },
        {
            "name": "vertcraft_download",
            "description": "Baixa mídia de um link público HTTP(S) já convertida (mp4 ou mp3), inteira ou só um trecho (end_ms), sem sobrescrever. Se a fonte não deixa pular até o trecho, para com CHOICE_REQUIRED antes de baixar.",
            "inputSchema": schema(com_comuns(json!({
                "url": texto("Link público da mídia"),
                "to": enumeracao(&["mp4","mp3"], "Formato de saída"),
                "quality": enumeracao(&["best"], "Qualidade do download (best = melhor disponível)"),
                "start_ms": inteiro(0, "Trecho: início em ms (padrão 0)"),
                "end_ms": inteiro(1, "Trecho: fim em ms. Sem ele, baixa inteiro"),
                "allow_full_read": booleano("Trecho: aceita ler a fonte desde o começo quando ela não deixa pular. Pergunte antes")
            }), true), &["url","to","output_dir"])
        },
        {
            "name": "vertcraft_effect",
            "description": "Aplica efeito: preset, velocidade, tom, reverso, filtro de áudio ou curva de velocidade (speed ramp).",
            "inputSchema": schema(com_comuns(json!({
                "input": texto("Caminho do arquivo de entrada"),
                "to": enumeracao(FORMATOS, "Formato de saída"),
                "preset": enumeracao(&["nightcore","daycore","shitpost","psychedelic"], "Preset de efeito"),
                "intensity": numero("Intensidade 1-100 (obrigatória no shitpost, opcional no psychedelic progressivo)"),
                "speed": numero("Velocidade 0.25 a 4"),
                "pitch_st": numero("Tom em semitons, -12 a 12"),
                "reverse": booleano("Reproduzir ao contrário"),
                "audio_filter": enumeracao(&["bass-boost","muffled","radio","echo"], "Filtro de áudio"),
                "curve": texto("Curva de velocidade \"tempo:velocidade,...\" em segundos, ex.: \"0:1.5,8:0.4,12:0.4,20:1.5\""),
                "pitch_follow": booleano("Tom acompanha a velocidade da curva, como fita acelerando")
            }), true), &["input","to","output_dir"])
        },
        {
            "name": "vertcraft_edit",
            "description": "Edição rápida de vídeo: cortar, mutar ou trocar o áudio, saindo em MP4 sem sobrescrever.",
            "inputSchema": schema(com_comuns(json!({
                "input": texto("Caminho do vídeo"),
                "start_ms": numero("Início do corte em milissegundos"),
                "end_ms": numero("Fim do corte em milissegundos (absoluto)"),
                "precise": booleano("Corte preciso com reencode (padrão: rápido no quadro-chave)"),
                "mute": booleano("Remover o áudio"),
                "replace_audio": texto("Caminho do áudio que substitui a trilha"),
                "delay_ms": numero("Atraso do áudio trocado, 0 a 10000 ms"),
                "volume": numero("Volume do áudio trocado, 0.05 a 2"),
                "mix_original": booleano("Manter o som original baixo por baixo")
            }), true), &["input","output_dir"])
        },
        {
            "name": "vertcraft_job_status",
            "description": "Situação de uma tarefa em segundo plano (queued, running, done, failed ou cancelled), com progresso e, no fim, o resultado ou o erro. Sem job_id, lista todas. Responde mesmo com outra chamada em curso.",
            "inputSchema": schema(json!({
                "job_id": texto("Tarefa devolvida por background"),
                "wait_ms": {"type": "integer", "minimum": 0, "maximum": ESPERA_MAXIMA_MS, "description": "Espera a tarefa terminar por até este tempo antes de responder (padrão 0)"}
            }), &[])
        },
        {
            "name": "vertcraft_job_cancel",
            "description": "Cancela uma tarefa em segundo plano e espera o motor parar. Nada parcial fica na pasta de saída; num lote, o que já terminou fica.",
            "inputSchema": schema(json!({"job_id": texto("Tarefa devolvida por background")}), &["job_id"])
        },
        {
            "name": "vertcraft_update_check",
            "description": "Verifica se há versão nova do VertCraft (manifesto da release, sem token).",
            "inputSchema": schema(json!({}), &[])
        }
    ])
}

/// Resultado de `tools/call` no formato do MCP.
fn resultado_mcp(r: &Resposta) -> Value {
    match r {
        Ok(v) => json!({
            "content": [{"type": "text", "text": v.to_string()}],
            "structuredContent": v,
            "isError": false,
        }),
        Err(f) => {
            // Quem só lê o texto também precisa saber o que fazer.
            let mut texto = format!("{} ({})", f.erro.message, f.erro.code.id());
            if let Some(d) = &f.erro.detail {
                texto += &format!("\n{d}");
            }
            let mut conteudo = json!({"error": valor(resposta::falha(&f.erro))});
            if let Some(lote) = &f.lote {
                texto += &format!("\n{lote}");
                conteudo["result"] = lote.clone();
            }
            json!({
                "content": [{"type": "text", "text": texto}],
                "structuredContent": conteudo,
                "isError": true,
            })
        }
    }
}

fn escrever(mensagem: &Value) {
    let mut saida = std::io::stdout().lock();
    let _ = writeln!(saida, "{mensagem}");
    let _ = saida.flush();
}

fn responder(id: &Value, resultado: Value) {
    escrever(&json!({"jsonrpc": "2.0", "id": id, "result": resultado}));
}

fn recusar(id: &Value, codigo: i32, mensagem: &str) {
    escrever(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": codigo, "message": mensagem}}));
}

/// Avisa o progresso a quem mandou `progressToken`. Só anda para a
/// frente, como o MCP pede; num lote cada tarefa vale 1.
fn avisar_progresso(token: Option<Value>) -> impl FnMut(Passo) {
    let mut ultimo = -1.0f32;
    move |p: Passo| {
        let (Some(token), Some(fracao)) = (&token, p.fracao) else {
            return;
        };
        let (i, total) = p.tarefa.unwrap_or((0, 1));
        let feito = i as f32 + fracao;
        if feito < ultimo + 0.05 && !(fracao >= 1.0 && feito > ultimo) {
            return;
        }
        ultimo = feito;
        let fase = p.fase.id();
        escrever(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/progress",
            "params": {
                "progressToken": token,
                "progress": feito,
                "total": total,
                "message": if p.tarefa.is_some() {
                    format!("{}/{total} {fase}", i + 1)
                } else {
                    fase.to_string()
                },
            }
        }));
    }
}

/// Chamada que roda numa thread enquanto o servidor segue ouvindo.
struct EmAndamento {
    id: Value,
    cancel: Cancel,
    resultado: Receiver<Resposta>,
}

/// Pedido de status que espera a tarefa terminar, até o prazo.
struct Espera {
    id: Value,
    tarefa: String,
    prazo: Instant,
}

/// Status e cancelamento respondem mesmo com outra chamada em curso.
fn acompanhar(
    id: &Value,
    nome: &str,
    argumentos: &Value,
    fila: &Fila,
) -> Result<Option<Espera>, Falha> {
    let cancelar = nome == "vertcraft_job_cancel";
    let args = Args::novo(
        argumentos,
        if cancelar {
            &["job_id"]
        } else {
            &["job_id", "wait_ms"]
        },
    )?;
    let espera_ms = args.milissegundos("wait_ms")?;
    if espera_ms.is_some_and(|ms| ms > ESPERA_MAXIMA_MS) {
        return Err(invalido(format!("wait_ms vai de 0 a {ESPERA_MAXIMA_MS}.")).into());
    }
    let tarefa = match args.texto("job_id")? {
        None if cancelar || espera_ms.is_some() => {
            return Err(invalido("Falta o argumento obrigatório job_id.").into())
        }
        None => {
            responder(id, resultado_mcp(&Ok(fila.listar())));
            return Ok(None);
        }
        Some(t) => t.to_string(),
    };
    if cancelar {
        fila.cancelar(&tarefa)?;
    }
    fila.descrever(&tarefa)?;
    // Cancelar espera o motor parar de verdade antes de responder.
    let espera = if cancelar {
        PRAZO_FIM
    } else {
        Duration::from_millis(espera_ms.unwrap_or(0))
    };
    Ok(Some(Espera {
        id: id.clone(),
        tarefa,
        prazo: Instant::now() + espera,
    }))
}

fn main() {
    // Leitura em thread própria: assim um `notifications/cancelled`
    // chega mesmo com uma conversão longa rodando, e o cancelamento
    // mata os subprocessos (ffmpeg/yt-dlp) pelo token do core.
    let (tx_linhas, rx_linhas) = channel::<String>();
    std::thread::spawn(move || {
        let entrada = std::io::stdin();
        for linha in entrada.lock().lines() {
            let Ok(linha) = linha else { break };
            if tx_linhas.send(linha).is_err() {
                break;
            }
        }
    });
    let fila = Arc::new(Fila::nova());
    let mut em_andamento: Option<EmAndamento> = None;
    let mut esperas: Vec<Espera> = Vec::new();
    loop {
        // Resultado da chamada em andamento, se já terminou.
        if let Some(chamada) = &em_andamento {
            match chamada.resultado.try_recv() {
                Ok(r) => {
                    responder(&chamada.id, resultado_mcp(&r));
                    em_andamento = None;
                }
                Err(TryRecvError::Disconnected) => em_andamento = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        esperas.retain(|e| {
            let pronta = fila.terminou(&e.tarefa) || Instant::now() >= e.prazo;
            if pronta {
                let r = fila.descrever(&e.tarefa).map_err(Falha::from);
                responder(&e.id, resultado_mcp(&r));
            }
            !pronta
        });
        let linha = match rx_linhas.recv_timeout(Duration::from_millis(50)) {
            Ok(linha) => linha,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let linha = linha.trim();
        if linha.is_empty() {
            continue;
        }
        let Ok(mensagem) = serde_json::from_str::<Value>(linha) else {
            recusar(&Value::Null, -32700, "JSON inválido.");
            continue;
        };
        let metodo = mensagem.get("method").and_then(Value::as_str).unwrap_or("");
        let params = mensagem.get("params").cloned().unwrap_or_else(|| json!({}));
        if metodo == "notifications/cancelled" {
            let alvo = params.get("requestId");
            if let Some(chamada) = em_andamento.as_ref().filter(|c| alvo == Some(&c.id)) {
                chamada.cancel.cancel();
            }
            esperas.retain(|e| alvo != Some(&e.id));
            continue;
        }
        let Some(id) = mensagem.get("id").cloned() else {
            continue;
        };
        match metodo {
            "initialize" => responder(
                &id,
                json!({
                    "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or("2025-06-18"),
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "vertcraft", "version": atualizacao::VERSAO_ATUAL},
                    "instructions": INSTRUCOES,
                }),
            ),
            "ping" => responder(&id, json!({})),
            "tools/list" => responder(&id, json!({"tools": ferramentas()})),
            "tools/call" => {
                let nome = params.get("name").and_then(Value::as_str).unwrap_or("");
                let argumentos = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if matches!(nome, "vertcraft_job_status" | "vertcraft_job_cancel") {
                    match acompanhar(&id, nome, &argumentos, &fila) {
                        Ok(espera) => esperas.extend(espera),
                        Err(f) => responder(&id, resultado_mcp(&Err(f))),
                    }
                    continue;
                }
                let cancel = Cancel::default();
                // Mandar para o segundo plano é imediato: nem precisa de
                // thread, nem espera a chamada em curso.
                if argumentos.get("background") == Some(&Value::Bool(true)) {
                    let r = protegido(|| chamar(nome, &argumentos, &fila, &cancel, &mut |_| {}));
                    responder(&id, resultado_mcp(&r));
                    continue;
                }
                if em_andamento.is_some() {
                    recusar(
                        &id,
                        -32000,
                        "Já há uma chamada em andamento; cancele, espere terminar ou use background.",
                    );
                    continue;
                }
                let token = params
                    .get("_meta")
                    .and_then(|m| m.get("progressToken"))
                    .cloned();
                let (nome, fila, sinal) = (nome.to_string(), fila.clone(), cancel.clone());
                let (tx, resultado) = channel();
                std::thread::spawn(move || {
                    let mut passo = avisar_progresso(token);
                    let r = protegido(|| chamar(&nome, &argumentos, &fila, &sinal, &mut passo));
                    let _ = tx.send(r);
                });
                em_andamento = Some(EmAndamento {
                    id,
                    cancel,
                    resultado,
                });
            }
            outro => recusar(&id, -32601, &format!("Método desconhecido: {outro}.")),
        }
    }
    // stdin fechou: cancela tudo e espera os motores pararem. Sair antes
    // deixaria ffmpeg órfão e pasta temporária para trás.
    if let Some(chamada) = &em_andamento {
        chamada.cancel.cancel();
    }
    fila.cancelar_todas();
    let prazo = Instant::now() + PRAZO_FIM;
    if let Some(chamada) = em_andamento {
        if let Ok(r) = chamada.resultado.recv_timeout(PRAZO_FIM) {
            responder(&chamada.id, resultado_mcp(&r));
        }
    }
    while !fila.vazia() && Instant::now() < prazo {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panico_vira_erro_interno() {
        let r = protegido(|| panic!("teste"));
        assert_eq!(r.err().unwrap().erro.code, Code::Internal);
    }

    fn job(argumentos: Value) -> Result<Job, Code> {
        let mut a = json!({"input": "exemplo.mp4", "output_dir": "saida"});
        for (k, v) in argumentos.as_object().unwrap() {
            a[k] = v.clone();
        }
        match preparar("vertcraft_convert", &a) {
            Ok(Some(Preparada {
                acao: Acao::Uma { pedido, .. },
                ..
            })) => Ok(pedido.job),
            Ok(_) => panic!("não é uma tarefa"),
            Err(f) => Err(f.code),
        }
    }

    #[test]
    fn convert_recusa_mistura_em_vez_de_ignorar() {
        for a in [
            json!({"recipe": "vertical", "to": "mp4"}),
            json!({"recipe": "vertical", "speed": 2}),
            json!({"recipe": "vertical", "trim_end_ms": 500}),
            json!({"to": "mp4", "speed": 2, "quality": "high"}),
            json!({"to": "mp4", "speed": 2, "target_mib": 5}),
            json!({"to": "mp4", "trim_end_ms": 500, "social": "square"}),
            json!({"to": "mp4", "trim_end_ms": 500, "speed": 2}),
            json!({"to": "mp4", "target_mib": 5, "quality": "light"}),
        ] {
            assert_eq!(job(a.clone()).unwrap_err(), Code::Conflict, "{a}");
        }
        for a in [
            json!({}),
            json!({"recipe": "turbo"}),
            json!({"to": "mp4", "trim_start_ms": -5}),
            json!({"to": "mp4", "preset": "psychedelic", "intensity": 300}),
            json!({"to": "mp4", "intensity": 30}),
            json!({"to": "mp4", "upscale_height": -1}),
        ] {
            assert_eq!(job(a.clone()).unwrap_err(), Code::InvalidArgument, "{a}");
        }
        // Valor padrão escrito por extenso não atrapalha.
        let a = json!({"to": "mp4", "speed": 2, "quality": "balanced", "strip_metadata": false,
            "social": null, "reverse": false});
        assert!(matches!(job(a), Ok(Job::Effect { .. })));
        let a = json!({"recipe": "vertical", "quality": "balanced", "reverse": false});
        assert!(matches!(job(a), Ok(Job::Recipe { .. })));
    }
}
