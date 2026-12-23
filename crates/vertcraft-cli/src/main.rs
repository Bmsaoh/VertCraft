//! vertcraft-cli: o VertCraft no terminal, para agentes e automação.
//! Contrato v1 em docs/automacao/: --json (um objeto final), --dry-run
//! sem escrita nem rede, progresso JSONL no stderr, códigos de saída
//! estáveis por classe de erro. Uma operação por processo, sem
//! confirmação, sem ler stdin, sem sobrescrever arquivo.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use vertcraft_core::contrato::*;
use vertcraft_core::receitas::{todas, ReceitaPronta};
use vertcraft_core::resposta;
use vertcraft_core::Curva;
use vertcraft_core::{atualizacao, MediaKind};

const COMANDOS: [&str; 11] = [
    "convert", "download", "effect", "edit", "batch", "recipes", "formats", "presets", "check",
    "update", "probe",
];

struct Args {
    comando: Option<String>,
    valores: HashMap<String, String>,
    bandeiras: Vec<String>,
    /// Arquivos do lote, na ordem em que vieram.
    entradas: Vec<String>,
    json: bool,
    dry_run: bool,
    progress_jsonl: bool,
}

fn erro(comando: Option<&str>, dry_run: bool, json: bool, falha: &Failure) -> ExitCode {
    if json {
        let comando = comando.map_or_else(|| "null".into(), resposta::texto);
        println!(
            "{{\"v\":1,\"command\":{comando},\"ok\":false,\"dry_run\":{dry_run},\"error\":{}}}",
            resposta::falha(falha)
        );
    } else {
        eprintln!("Erro ({}): {}", falha.code.id(), falha.message);
        if let Some(d) = &falha.detail {
            eprintln!("{d}");
        }
    }
    ExitCode::from(falha.code.saida() as u8)
}

fn invalido(msg: impl Into<String>) -> Failure {
    Failure::novo(Code::InvalidArgument, msg)
}

fn analisar(argv: &[String]) -> Result<Args, (Option<String>, bool, bool, Failure)> {
    let json = argv.iter().any(|a| a == "--json");
    let dry_run = argv.iter().any(|a| a == "--dry-run");
    let comando = argv.first().cloned();
    let falha = |f: Failure| (comando.clone(), dry_run, json, f);
    let Some(comando_nome) = comando.clone() else {
        return Err(falha(invalido(format!(
            "Informe um comando: {}.",
            COMANDOS.join(", ")
        ))));
    };
    if !COMANDOS.contains(&comando_nome.as_str()) {
        return Err((
            None,
            dry_run,
            json,
            invalido(format!("Comando desconhecido: {comando_nome}")),
        ));
    }
    let com_valor = [
        "--input",
        "--to",
        "--output-dir",
        "--quality",
        "--social",
        "--target-mib",
        "--upscale-height",
        "--url",
        "--preset",
        "--intensity",
        "--speed",
        "--pitch-st",
        "--audio-filter",
        "--curve",
        "--start-ms",
        "--end-ms",
        "--cut",
        "--replace-audio",
        "--delay-ms",
        "--volume",
        "--kind",
        "--group",
        "--for",
        "--progress",
        "--out",
        "--recipe",
    ];
    let sem_valor = [
        "--json",
        "--dry-run",
        "--strip-metadata",
        "--reverse",
        "--mute",
        "--mix-original",
        "--pitch-follow",
        "--check",
        "--audio",
        "--video",
        "--details",
        "--allow-full-read",
    ];
    let mut valores = HashMap::new();
    let mut bandeiras = Vec::new();
    let mut entradas = Vec::new();
    let mut progress_jsonl = false;
    // Depois de "--" tudo é arquivo, mesmo que o nome comece com traço.
    let mut so_arquivos = false;
    let mut i = 1;
    while i < argv.len() {
        let arg = &argv[i];
        // Atalhos da spec para IA: entrada posicional, --out, --audio/--video.
        if arg == "--" && !so_arquivos {
            so_arquivos = true;
            i += 1;
            continue;
        }
        if so_arquivos || !arg.starts_with("--") {
            if comando_nome == "batch" {
                entradas.push(arg.clone());
                i += 1;
                continue;
            }
            let destino = match comando_nome.as_str() {
                "download" => "--url",
                "convert" | "effect" | "edit" | "probe" => "--input",
                _ => return Err(falha(invalido(format!("Argumento inesperado: {arg}")))),
            };
            if valores.insert(destino.into(), arg.clone()).is_some() {
                return Err(falha(invalido(format!(
                    "Entrada informada duas vezes: {arg}"
                ))));
            }
            i += 1;
            continue;
        }
        if arg == "--audio" || arg == "--video" {
            let formato = if arg == "--audio" { "mp3" } else { "mp4" };
            if valores.insert("--to".into(), formato.into()).is_some() {
                return Err(falha(invalido("Formato informado duas vezes.")));
            }
            i += 1;
            continue;
        }
        if com_valor.contains(&arg.as_str()) {
            let Some(valor) = argv.get(i + 1) else {
                return Err(falha(invalido(format!(
                    "A flag {arg} precisa de um valor."
                ))));
            };
            let chave = if arg == "--out" {
                "--output-dir"
            } else {
                arg.as_str()
            };
            if valores.insert(chave.to_string(), valor.clone()).is_some() {
                return Err(falha(invalido(format!("Flag repetida: {arg}"))));
            }
            if arg == "--progress" {
                match valor.as_str() {
                    "none" => {}
                    "jsonl" => progress_jsonl = true,
                    _ => return Err(falha(invalido("--progress aceita none ou jsonl."))),
                }
            }
            i += 2;
        } else if sem_valor.contains(&arg.as_str()) {
            if bandeiras.contains(arg) {
                return Err(falha(invalido(format!("Flag repetida: {arg}"))));
            }
            bandeiras.push(arg.clone());
            i += 1;
        } else {
            return Err(falha(invalido(format!("Flag desconhecida: {arg}"))));
        }
    }
    Ok(Args {
        comando: Some(comando_nome),
        valores,
        bandeiras,
        entradas,
        json,
        dry_run,
        progress_jsonl,
    })
}

impl Args {
    fn valor(&self, nome: &str) -> Option<&str> {
        self.valores.get(nome).map(|s| s.as_str())
    }
    fn obrigatorio(&self, nome: &str) -> Result<&str, Failure> {
        self.valor(nome)
            .ok_or_else(|| invalido(format!("Falta a flag obrigatória {nome}.")))
    }
    fn tem(&self, nome: &str) -> bool {
        self.bandeiras.iter().any(|b| b == nome)
    }
    fn numero(&self, nome: &str) -> Result<Option<f64>, Failure> {
        match self.valor(nome) {
            None => Ok(None),
            Some(v) => v
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Some)
                .ok_or_else(|| invalido(format!("Valor numérico inválido em {nome}: {v}"))),
        }
    }
    fn inteiro(&self, nome: &str) -> Result<Option<u64>, Failure> {
        match self.valor(nome) {
            None => Ok(None),
            Some(v) => v
                .parse::<u64>()
                .map(Some)
                .map_err(|_| invalido(format!("Valor inteiro inválido em {nome}: {v}"))),
        }
    }
    fn formato(&self) -> Result<Format, Failure> {
        let id = self.obrigatorio("--to")?;
        Format::de_id(id).ok_or_else(|| invalido(format!("Formato de saída desconhecido: {id}")))
    }
    fn pasta_saida(&self) -> Result<PathBuf, Failure> {
        Ok(PathBuf::from(self.obrigatorio("--output-dir")?))
    }
    fn recusar(&self, permitidas: &[&str]) -> Result<(), Failure> {
        for nome in self.valores.keys() {
            if !permitidas.contains(&nome.as_str()) && nome != "--progress" {
                return Err(invalido(format!(
                    "A flag {nome} não vale para o comando {}.",
                    self.comando.as_deref().unwrap_or("")
                )));
            }
        }
        for nome in &self.bandeiras {
            if !permitidas.contains(&nome.as_str())
                && !matches!(nome.as_str(), "--json" | "--dry-run")
            {
                return Err(invalido(format!(
                    "A flag {nome} não vale para o comando {}.",
                    self.comando.as_deref().unwrap_or("")
                )));
            }
        }
        Ok(())
    }
}

const OPCOES_DE_CONVERSAO: [&str; 7] = [
    "--to",
    "--quality",
    "--strip-metadata",
    "--social",
    "--target-mib",
    "--upscale-height",
    "--recipe",
];

fn opcoes_de_conversao(args: &Args) -> Result<Conversion, Failure> {
    let qualidade_explicita = args.valor("--quality");
    let quality = match qualidade_explicita {
        None | Some("balanced") => Quality::Balanced,
        Some("high") => Quality::High,
        Some("light") => Quality::Light,
        Some(outro) => return Err(invalido(format!("--quality desconhecida: {outro}"))),
    };
    let social = match args.valor("--social") {
        None => None,
        Some("vertical") => Some(Social::Vertical),
        Some("square") => Some(Social::Square),
        Some("wide") => Some(Social::Wide),
        Some(outro) => return Err(invalido(format!("--social desconhecido: {outro}"))),
    };
    let target_mib = args.numero("--target-mib")?;
    if target_mib.is_some() && qualidade_explicita.is_some() {
        return Err(Failure::novo(
            Code::Conflict,
            "Não combine --target-mib com --quality explícita.",
        ));
    }
    let upscale_height = match args.inteiro("--upscale-height")? {
        None => None,
        Some(h) => {
            Some(u32::try_from(h).map_err(|_| invalido("--upscale-height vai de 144 a 4320."))?)
        }
    };
    Ok(Conversion {
        format: args.formato()?,
        quality,
        strip_metadata: args.tem("--strip-metadata"),
        target_mib,
        social,
        upscale_height,
    })
}

/// O que fazer com cada arquivo: uma receita pronta ou uma conversão com
/// as opções dadas. Uma receita já traz as opções dela. O arquivo entra
/// depois, com `with_input`.
fn tarefa_de_conversao(args: &Args) -> Result<Job, Failure> {
    let receita = match args.valor("--recipe") {
        None => None,
        Some(id) => Some(ReceitaPronta::de_id(id).ok_or_else(|| {
            let ids: Vec<_> = todas().map(|r| r.id()).collect();
            invalido(format!("--recipe desconhecida: {id}"))
                .com_detalhe(format!("Existem: {}.", ids.join(", ")))
        })?),
    };
    let sobra = OPCOES_DE_CONVERSAO
        .iter()
        .find(|o| **o != "--recipe" && (args.valor(o).is_some() || args.tem(o)));
    if let (Some(_), Some(opcao)) = (receita, sobra) {
        return Err(Failure::novo(
            Code::Conflict,
            format!("A receita já define a saída; não combine --recipe com {opcao}."),
        ));
    }
    let input = PathBuf::new();
    match receita {
        Some(recipe) => Ok(Job::Recipe { input, recipe }),
        None if args.valor("--to").is_none() => {
            Err(invalido("Diga o que fazer: --to FORMATO ou --recipe ID."))
        }
        None => Ok(Job::Convert {
            input,
            options: opcoes_de_conversao(args)?,
        }),
    }
}

fn montar_pedido(args: &Args) -> Result<Request, Failure> {
    let comando = args.comando.as_deref().unwrap_or("");
    match comando {
        "convert" => {
            let mut permitidas = vec!["--input", "--output-dir", "--details"];
            permitidas.extend(OPCOES_DE_CONVERSAO);
            args.recusar(&permitidas)?;
            let tarefa = tarefa_de_conversao(args)?;
            Ok(Request {
                job: tarefa.with_input(args.obrigatorio("--input")?),
                output_dir: args.pasta_saida()?,
            })
        }
        "download" => {
            args.recusar(&[
                "--url",
                "--to",
                "--output-dir",
                "--start-ms",
                "--end-ms",
                "--allow-full-read",
                "--details",
            ])?;
            Ok(Request {
                job: Job::Download {
                    url: args.obrigatorio("--url")?.to_string(),
                    format: args.formato()?,
                    section: Section::from_parts(
                        args.inteiro("--start-ms")?,
                        args.inteiro("--end-ms")?,
                        args.tem("--allow-full-read"),
                    )?,
                },
                output_dir: args.pasta_saida()?,
            })
        }
        "effect" => {
            args.recusar(&[
                "--input",
                "--to",
                "--output-dir",
                "--preset",
                "--intensity",
                "--speed",
                "--pitch-st",
                "--reverse",
                "--audio-filter",
                "--curve",
                "--pitch-follow",
                "--details",
            ])?;
            let intensidade = args.inteiro("--intensity")?;
            let preset = match args.valor("--preset") {
                None => None,
                Some("nightcore") => Some(Preset::Nightcore),
                Some("daycore") => Some(Preset::Daycore),
                Some("shitpost") => {
                    let i = intensidade.ok_or_else(|| {
                        invalido("--preset shitpost exige --intensity de 1 a 100.")
                    })?;
                    if !(1..=100).contains(&i) {
                        return Err(invalido("--intensity vai de 1 a 100."));
                    }
                    Some(Preset::Shitpost { intensity: i as u8 })
                }
                Some("psychedelic") => {
                    let i = intensidade.unwrap_or(50);
                    if !(1..=100).contains(&i) {
                        return Err(invalido("--intensity vai de 1 a 100."));
                    }
                    Some(Preset::Psychedelic { intensity: i as u8 })
                }
                Some(outro) => return Err(invalido(format!("--preset desconhecido: {outro}"))),
            };
            if intensidade.is_some()
                && !matches!(
                    preset,
                    Some(Preset::Shitpost { .. } | Preset::Psychedelic { .. })
                )
            {
                return Err(invalido("--intensity só vale com shitpost ou psychedelic."));
            }
            let speed = args.numero("--speed")?;
            if let Some(v) = speed {
                if !(0.25..=4.0).contains(&v) {
                    return Err(invalido("--speed vai de 0.25 a 4."));
                }
            }
            let pitch_st = args.numero("--pitch-st")?;
            if let Some(p) = pitch_st {
                if !(-12.0..=12.0).contains(&p) {
                    return Err(invalido("--pitch-st vai de -12 a 12."));
                }
            }
            if matches!(preset, Some(Preset::Nightcore | Preset::Daycore))
                && (speed.is_some() || pitch_st.is_some())
            {
                return Err(Failure::novo(
                    Code::Conflict,
                    "Nightcore/Daycore já definem velocidade e tom; não combine com --speed/--pitch-st.",
                ));
            }
            let filter = match args.valor("--audio-filter") {
                None => None,
                Some("bass-boost") => Some(AudioFilter::BassBoost),
                Some("muffled") => Some(AudioFilter::Muffled),
                Some("radio") => Some(AudioFilter::Radio),
                Some("echo") => Some(AudioFilter::Echo),
                Some(outro) => {
                    return Err(invalido(format!("--audio-filter desconhecido: {outro}")));
                }
            };
            let curve = match args.valor("--curve") {
                None => None,
                Some(texto) => {
                    let mut curva = Curva::de_texto(texto).map_err(invalido)?;
                    curva.pitch_acompanha = args.tem("--pitch-follow");
                    Some(curva)
                }
            };
            if curve.is_some() && (speed.is_some() || preset.is_some()) {
                return Err(Failure::novo(
                    Code::Conflict,
                    "A curva já define a velocidade; não combine com --speed ou --preset.",
                ));
            }
            let effects = Effects {
                preset,
                speed,
                pitch_st,
                reverse: args.tem("--reverse"),
                filter,
                curve,
            };
            if effects.preset.is_none()
                && effects.speed.is_none()
                && effects.pitch_st.is_none()
                && !effects.reverse
                && effects.filter.is_none()
                && effects.curve.is_none()
            {
                return Err(invalido(
                    "Informe pelo menos um efeito: --preset, --speed, --pitch-st, --reverse, --audio-filter ou --curve.",
                ));
            }
            Ok(Request {
                job: Job::Effect {
                    input: PathBuf::from(args.obrigatorio("--input")?),
                    format: args.formato()?,
                    effects,
                },
                output_dir: args.pasta_saida()?,
            })
        }
        "edit" => {
            args.recusar(&[
                "--input",
                "--to",
                "--output-dir",
                "--start-ms",
                "--end-ms",
                "--cut",
                "--mute",
                "--replace-audio",
                "--delay-ms",
                "--volume",
                "--mix-original",
                "--details",
            ])?;
            if args.formato()? != Format::Mp4 {
                return Err(Failure::novo(
                    Code::Unsupported,
                    "Edição rápida sai em MP4.",
                ));
            }
            let start_ms = args.inteiro("--start-ms")?;
            let end_ms = args.inteiro("--end-ms")?;
            let precise = match args.valor("--cut") {
                None | Some("fast") => false,
                Some("precise") => true,
                Some(outro) => return Err(invalido(format!("--cut desconhecido: {outro}"))),
            };
            if args.valor("--cut").is_some() && start_ms.is_none() && end_ms.is_none() {
                return Err(invalido("--cut só vale junto com um corte."));
            }
            let mute = args.tem("--mute");
            let replace = args.valor("--replace-audio");
            if mute && replace.is_some() {
                return Err(Failure::novo(
                    Code::Conflict,
                    "Escolha entre remover o áudio e trocar a trilha.",
                )
                .com_detalhe("--mute e --replace-audio são incompatíveis."));
            }
            let delay_ms = args.inteiro("--delay-ms")?.unwrap_or(0);
            if delay_ms > 10_000 {
                return Err(invalido("--delay-ms vai de 0 a 10000."));
            }
            let volume = args.numero("--volume")?.unwrap_or(1.0);
            if !(0.05..=2.0).contains(&volume) {
                return Err(invalido("--volume vai de 0.05 a 2."));
            }
            if replace.is_none()
                && (args.valor("--delay-ms").is_some()
                    || args.valor("--volume").is_some()
                    || args.tem("--mix-original"))
            {
                return Err(invalido(
                    "--delay-ms, --volume e --mix-original só valem com --replace-audio.",
                ));
            }
            if start_ms.is_none() && end_ms.is_none() && !mute && replace.is_none() {
                return Err(invalido(
                    "Informe pelo menos uma transformação: corte, --mute ou --replace-audio.",
                ));
            }
            Ok(Request {
                job: Job::Edit {
                    input: PathBuf::from(args.obrigatorio("--input")?),
                    edit: Edit {
                        start_ms,
                        end_ms,
                        precise,
                        sound: if mute {
                            Sound::Mute
                        } else if let Some(audio) = replace {
                            Sound::Replace {
                                input: PathBuf::from(audio),
                                delay_ms: delay_ms as u32,
                                volume,
                                mix_original: args.tem("--mix-original"),
                            }
                        } else {
                            Sound::Keep
                        },
                    },
                },
                output_dir: args.pasta_saida()?,
            })
        }
        _ => Err(invalido("Comando sem pedido de mídia.")),
    }
}

fn sucesso_json(comando: &str, dry_run: bool, resultado: String) {
    println!(
        "{{\"v\":1,\"command\":\"{comando}\",\"ok\":true,\"dry_run\":{dry_run},\"result\":{resultado}}}"
    );
}

fn plano_consulta(args: &Args, comando: &str, rotulo: &str) -> ExitCode {
    if args.json {
        sucesso_json(
            comando,
            true,
            "{\"type\":\"plan\",\"format\":null,\"candidate\":null,\"engines\":[],\"network\":false}"
                .into(),
        );
    } else {
        println!("Plano: {rotulo}.");
    }
    ExitCode::SUCCESS
}

fn executar(args: Args) -> ExitCode {
    let comando = args.comando.clone().unwrap_or_default();
    let motor = MotorLocal;
    match comando.as_str() {
        "formats" => {
            if let Err(f) = args.recusar(&["--kind"]) {
                return erro(Some(&comando), args.dry_run, args.json, &f);
            }
            let kind = match args.valor("--kind") {
                Some("image") => Kind::Image,
                Some("video") => Kind::Video,
                Some("audio") => Kind::Audio,
                _ => {
                    return erro(
                        Some(&comando),
                        args.dry_run,
                        args.json,
                        &invalido("--kind aceita image, video ou audio."),
                    )
                }
            };
            if args.dry_run {
                return plano_consulta(&args, &comando, "listar formatos");
            }
            let formatos = motor.formats(kind);
            if args.json {
                sucesso_json(
                    &comando,
                    false,
                    format!(
                        "{{\"type\":\"formats\",\"kind\":\"{}\",\"outputs\":[{}]}}",
                        kind.id(),
                        formatos
                            .iter()
                            .map(|f| format!("\"{}\"", f.id()))
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                );
            } else {
                println!(
                    "{}",
                    formatos
                        .iter()
                        .map(|f| f.id())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            ExitCode::SUCCESS
        }
        "presets" => {
            if let Err(f) = args.recusar(&["--group"]) {
                return erro(Some(&comando), args.dry_run, args.json, &f);
            }
            let group = match args.valor("--group") {
                Some("quality") => PresetGroup::Quality,
                Some("social") => PresetGroup::Social,
                Some("effect") => PresetGroup::Effect,
                _ => {
                    return erro(
                        Some(&comando),
                        args.dry_run,
                        args.json,
                        &invalido("--group aceita quality, social ou effect."),
                    )
                }
            };
            if args.dry_run {
                return plano_consulta(&args, &comando, "listar presets");
            }
            let ids = motor.presets(group);
            if args.json {
                sucesso_json(
                    &comando,
                    false,
                    format!(
                        "{{\"type\":\"presets\",\"group\":\"{}\",\"ids\":[{}]}}",
                        args.valor("--group").unwrap_or(""),
                        ids.iter()
                            .map(|i| format!("\"{i}\""))
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                );
            } else {
                println!("{}", ids.join(", "));
            }
            ExitCode::SUCCESS
        }
        "check" => {
            if let Err(f) = args.recusar(&["--for"]) {
                return erro(Some(&comando), args.dry_run, args.json, &f);
            }
            let ferramentas: Vec<Tool> = match args.valor("--for") {
                Some("convert") | Some("effect") | Some("edit") => {
                    vec![Tool::Ffmpeg, Tool::Ffprobe]
                }
                Some("download") | Some("all") => vec![Tool::Ffmpeg, Tool::Ffprobe, Tool::YtDlp],
                _ => {
                    return erro(
                        Some(&comando),
                        args.dry_run,
                        args.json,
                        &invalido("--for aceita convert, download, effect, edit ou all."),
                    )
                }
            };
            if args.dry_run {
                if args.json {
                    sucesso_json(
                        &comando,
                        true,
                        format!(
                            "{{\"type\":\"plan\",\"format\":null,\"candidate\":null,\"engines\":[{}],\"network\":false}}",
                            ferramentas
                                .iter()
                                .map(|t| format!("\"{}\"", t.id()))
                                .collect::<Vec<_>>()
                                .join(",")
                        ),
                    );
                } else {
                    println!(
                        "Plano: verificar {}.",
                        ferramentas
                            .iter()
                            .map(|t| t.id())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
                return ExitCode::SUCCESS;
            }
            match motor.check(&ferramentas) {
                Ok(versoes) => {
                    if args.json {
                        sucesso_json(
                            &comando,
                            false,
                            format!(
                                "{{\"type\":\"check\",\"tools\":[{}]}}",
                                versoes
                                    .iter()
                                    .map(|v| format!(
                                        "{{\"name\":\"{}\",\"version\":{}}}",
                                        v.name.id(),
                                        resposta::texto(&v.version)
                                    ))
                                    .collect::<Vec<_>>()
                                    .join(",")
                            ),
                        );
                    } else {
                        for v in &versoes {
                            println!("{} {}", v.name.id(), v.version);
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(f) => erro(Some(&comando), false, args.json, &f),
            }
        }
        "update" => {
            if let Err(f) = args.recusar(&["--check"]) {
                return erro(Some(&comando), args.dry_run, args.json, &f);
            }
            if args.dry_run {
                if args.json {
                    sucesso_json(
                        &comando,
                        true,
                        "{\"type\":\"plan\",\"format\":null,\"candidate\":null,\"engines\":[],\"network\":true}"
                            .into(),
                    );
                } else {
                    println!("Plano: verificar atualização (rede na execução real).");
                }
                return ExitCode::SUCCESS;
            }
            match atualizacao::buscar_release() {
                Ok(release) => {
                    let disponivel =
                        atualizacao::versao_maior(&release.versao, atualizacao::VERSAO_ATUAL);
                    if args.json {
                        sucesso_json(
                            &comando,
                            false,
                            format!(
                                "{{\"type\":\"update\",\"current\":\"{}\",\"latest\":{},\"available\":{disponivel}}}",
                                atualizacao::VERSAO_ATUAL,
                                resposta::texto(&release.versao)
                            ),
                        );
                    } else if disponivel {
                        println!(
                            "Atualização disponível: v{} (atual v{}). Abra o VertCraft para atualizar por dentro do app.",
                            release.versao,
                            atualizacao::VERSAO_ATUAL
                        );
                    } else {
                        println!(
                            "VertCraft v{} já é a versão mais recente.",
                            atualizacao::VERSAO_ATUAL
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(msg) => erro(
                    Some(&comando),
                    false,
                    args.json,
                    &Failure::novo(Code::NetworkFailed, msg),
                ),
            }
        }
        "recipes" => receitas(&args),
        "batch" => lote(&args),
        "probe" => sondar(&args),
        _ => {
            let pedido = match montar_pedido(&args) {
                Ok(p) => p,
                Err(f) => return erro(Some(&comando), args.dry_run, args.json, &f),
            };
            if args.dry_run {
                return match motor.plan(&pedido) {
                    Ok(plano) => {
                        if args.json {
                            sucesso_json(&comando, true, resposta::plano(&plano));
                        } else {
                            println!(
                                "Plano: {} para {} (rede: {}). Nada foi escrito.",
                                comando,
                                plano
                                    .candidate
                                    .as_ref()
                                    .map(|c| c.display().to_string())
                                    .unwrap_or_else(|| "destino a conhecer".into()),
                                if plano.network { "sim" } else { "não" }
                            );
                            for nota in &plano.notes {
                                println!("{nota}");
                            }
                        }
                        ExitCode::SUCCESS
                    }
                    Err(f) => erro(Some(&comando), true, args.json, &f),
                };
            }
            let cancel = cancelar_com_ctrl_c();
            let detalhes = args.tem("--details") || pedido.job.always_detailed();
            let mut avisar = Avisos::novo(&args, None);
            match motor.run(pedido, &cancel, &mut |p| avisar.progresso(p)) {
                Ok(saida) => {
                    if args.json {
                        let resultado = if detalhes {
                            resposta::arquivo_com_detalhes(&motor, &saida)
                        } else {
                            resposta::arquivo(&saida, None)
                        };
                        sucesso_json(&comando, false, resultado);
                    } else {
                        println!("Pronto: {} ({} bytes)", saida.path.display(), saida.bytes);
                        for nota in &saida.notes {
                            println!("{nota}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(f) => erro(Some(&comando), false, args.json, &f),
            }
        }
    }
}

fn cancelar_com_ctrl_c() -> Cancel {
    let cancel = Cancel::default();
    let sinal = cancel.clone();
    let _ = ctrlc::set_handler(move || sinal.cancel());
    cancel
}

/// Eventos em stderr, no máximo dez por segundo. Mudança de fase ou de
/// tarefa sai sempre.
struct Avisos {
    ligado: bool,
    comando: String,
    /// Tarefa atual e total, só num lote.
    tarefa: Option<(usize, usize)>,
    ultimo: Instant,
    fase: Option<Phase>,
}

impl Avisos {
    fn novo(args: &Args, tarefa: Option<(usize, usize)>) -> Self {
        Self {
            ligado: args.progress_jsonl,
            comando: args.comando.clone().unwrap_or_default(),
            tarefa,
            ultimo: Instant::now(),
            fase: None,
        }
    }
    fn escrever(&self, evento: &str, resto: &str) {
        let tarefa = self
            .tarefa
            .map(|(i, n)| format!(",\"job\":{i},\"jobs\":{n}"))
            .unwrap_or_default();
        let _ = writeln!(
            std::io::stderr(),
            "{{\"v\":1,\"event\":\"{evento}\",\"command\":\"{}\"{resto}{tarefa}}}",
            self.comando
        );
    }
    fn progresso(&mut self, p: Progress) {
        let mudou = self.fase != Some(p.phase);
        if !self.ligado || (!mudou && self.ultimo.elapsed() < Duration::from_millis(100)) {
            return;
        }
        self.fase = Some(p.phase);
        self.ultimo = Instant::now();
        let fracao = p
            .fraction
            .map(|f| format!("{:.4}", f.clamp(0.0, 1.0)))
            .unwrap_or_else(|| "null".into());
        let fase = p.phase.id();
        self.escrever(
            "progress",
            &format!(",\"phase\":\"{fase}\",\"fraction\":{fracao}"),
        );
    }
    fn tarefa(&mut self, i: usize, situacao: &str) {
        self.tarefa = self.tarefa.map(|(_, n)| (i, n));
        self.fase = None;
        if self.ligado {
            self.escrever("job", &format!(",\"status\":\"{situacao}\""));
        }
    }
}

fn sondar(args: &Args) -> ExitCode {
    let falhou = |f: &Failure| erro(Some("probe"), args.dry_run, args.json, f);
    if let Err(f) = args.recusar(&["--input", "--url"]) {
        return falhou(&f);
    }
    let motor = MotorLocal;
    if let Some(url) = args.valor("--url") {
        if args.valor("--input").is_some() {
            return falhou(&Failure::novo(
                Code::Conflict,
                "Sonde um arquivo (--input) ou um link (--url), um de cada vez.",
            ));
        }
        if args.dry_run {
            if args.json {
                let plano = "{\"type\":\"plan\",\"format\":null,\"candidate\":null,\"engines\":[\"yt-dlp\"],\"network\":true}";
                sucesso_json("probe", true, plano.into());
            } else {
                println!("Plano: consultar o link (rede na execução real).");
            }
            return ExitCode::SUCCESS;
        }
        return match motor.inspect_link(url, &cancelar_com_ctrl_c()) {
            Ok(link) => {
                if args.json {
                    sucesso_json("probe", false, resposta::link(&link));
                } else {
                    println!(
                        "{}: duração {}, {}",
                        link.title.as_deref().unwrap_or("sem título"),
                        link.duration_secs
                            .map_or_else(|| "desconhecida".into(), |d| format!("{d:.1}s")),
                        match link.seekable {
                            Some(true) => "deixa baixar só um trecho",
                            Some(false) => "não deixa pular até um trecho",
                            None => "não informou se deixa pular até um trecho",
                        }
                    );
                }
                ExitCode::SUCCESS
            }
            Err(f) => falhou(&f),
        };
    }
    let entrada = match args.obrigatorio("--input") {
        Ok(v) => PathBuf::from(v),
        Err(f) => return falhou(&f),
    };
    if args.dry_run {
        return plano_consulta(args, "probe", "sondar o arquivo");
    }
    match motor.inspect_file(&entrada) {
        Ok(m) => {
            if args.json {
                sucesso_json("probe", false, resposta::sonda(&m));
            } else {
                let s = m.streams.unwrap_or_default();
                let sim = |v: bool| if v { "sim" } else { "não" };
                println!(
                    "{}: {}x{}, duração {}, áudio {}, vídeo {}",
                    entrada.display(),
                    s.largura,
                    s.altura,
                    s.duracao
                        .map_or_else(|| "desconhecida".into(), |d| format!("{d:.1}s")),
                    sim(s.tem_audio),
                    sim(s.tem_video)
                );
            }
            ExitCode::SUCCESS
        }
        Err(f) => falhou(&f),
    }
}

fn receitas(args: &Args) -> ExitCode {
    let falhou = |f: &Failure| erro(Some("recipes"), args.dry_run, args.json, f);
    if let Err(f) = args.recusar(&["--kind", "--input"]) {
        return falhou(&f);
    }
    let tipo = match args.valor("--kind") {
        None => None,
        Some("image") => Some(MediaKind::Image),
        Some("video") => Some(MediaKind::Video),
        Some("audio") => Some(MediaKind::Audio),
        Some(_) => return falhou(&invalido("--kind aceita image, video ou audio.")),
    };
    let entrada = args.valor("--input").map(PathBuf::from);
    if tipo.is_some() && entrada.is_some() {
        return falhou(&Failure::novo(
            Code::Conflict,
            "Use --kind ou --input: o arquivo já diz o tipo.",
        ));
    }
    if args.dry_run {
        return plano_consulta(args, "recipes", "listar receitas");
    }
    let bytes = match &entrada {
        None => 0,
        Some(p) => match p.metadata() {
            Ok(m) if m.is_file() => m.len(),
            _ => {
                return falhou(&Failure::novo(
                    Code::InputNotFound,
                    "Arquivo de entrada não encontrado.",
                ))
            }
        },
    };
    if args.json {
        let lista = resposta::receitas(tipo, entrada.as_deref().map(|p| (p, bytes)));
        sucesso_json("recipes", false, lista);
        return ExitCode::SUCCESS;
    }
    let tipo = entrada.as_deref().map(vertcraft_core::detect_kind).or(tipo);
    for r in todas().filter(|r| tipo.is_none_or(|t| t == r.tipo())) {
        println!("{:<14} {} ({})", r.id(), r.nome(), r.dica());
    }
    ExitCode::SUCCESS
}

/// A mesma conversão ou receita sobre vários arquivos, um de cada vez.
fn lote(args: &Args) -> ExitCode {
    let montar = || {
        let mut permitidas = vec!["--output-dir"];
        permitidas.extend(OPCOES_DE_CONVERSAO);
        args.recusar(&permitidas)?;
        if args.entradas.is_empty() {
            return Err(invalido(
                "Informe os arquivos: batch ARQ1 ARQ2 --to FORMATO --output-dir PASTA.",
            ));
        }
        let tarefa = tarefa_de_conversao(args)?;
        let jobs: Vec<Job> = args.entradas.iter().map(|e| tarefa.with_input(e)).collect();
        Ok((jobs, args.pasta_saida()?))
    };
    let (jobs, pasta) = match montar() {
        Ok(v) => v,
        Err(f) => return erro(Some("batch"), args.dry_run, args.json, &f),
    };
    let motor = MotorLocal;
    let total = jobs.len();
    if args.dry_run {
        let planos = motor.plan_batch(&jobs, &pasta);
        for (e, p) in args.entradas.iter().zip(&planos).filter(|_| !args.json) {
            match p {
                Ok(p) => println!(
                    "{e}: {}",
                    p.candidate
                        .as_ref()
                        .map_or_else(String::new, |c| c.display().to_string())
                ),
                Err(f) => println!("{e}: {} ({})", f.message, f.code.id()),
            }
        }
        let json = resposta::plano_do_lote(&args.entradas, &planos);
        return fechar_lote(args, json, falha_do_lote(&planos));
    }
    let mut avisar = Avisos::novo(args, Some((0, total)));
    let resultados =
        motor.run_batch(
            jobs,
            &pasta,
            &cancelar_com_ctrl_c(),
            &mut |i, evento| match evento {
                BatchEvent::Started => avisar.tarefa(i, "running"),
                BatchEvent::Progress(p) => avisar.progresso(p),
                BatchEvent::Finished(s) => avisar.tarefa(i, s),
            },
        );
    for (e, r) in args.entradas.iter().zip(&resultados).filter(|_| !args.json) {
        match r {
            Ok(o) => println!("Pronto: {} ({} bytes)", o.path.display(), o.bytes),
            Err(f) => println!("{e}: {} ({})", f.message, f.code.id()),
        }
    }
    let json = if args.json {
        resposta::lote(&motor, &args.entradas, &resultados)
    } else {
        String::new()
    };
    fechar_lote(args, json, falha_do_lote(&resultados))
}

/// Um lote que falhou em parte traz o erro e também o que deu certo.
fn fechar_lote(args: &Args, json: String, falha: Option<Failure>) -> ExitCode {
    let Some(falha) = falha else {
        if args.json {
            sucesso_json("batch", args.dry_run, json);
        }
        return ExitCode::SUCCESS;
    };
    if !args.json {
        return erro(Some("batch"), args.dry_run, false, &falha);
    }
    println!(
        "{{\"v\":1,\"command\":\"batch\",\"ok\":false,\"dry_run\":{},\"error\":{},\"result\":{json}}}",
        args.dry_run,
        resposta::falha(&falha)
    );
    ExitCode::from(falha.code.saida() as u8)
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.iter().any(|a| a == "--version" || a == "-V") {
        println!(
            "vertcraft-cli {}",
            vertcraft_core::atualizacao::VERSAO_ATUAL
        );
        return ExitCode::SUCCESS;
    }
    if argv.is_empty() || argv.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "VertCraft no terminal — Drop. Convert. Done.

Uso:
  vertcraft-cli convert <entrada> --to <formato>|--recipe <id> --out <pasta>
  vertcraft-cli batch <arq1> <arq2> ... --to <formato>|--recipe <id> --out <pasta>
  vertcraft-cli download <link> --audio|--video --out <pasta> [--start-ms N --end-ms N [--allow-full-read]]
  vertcraft-cli effect <entrada> --to <formato> --out <pasta> [--preset nightcore|daycore|shitpost|psychedelic] [--speed N] [--pitch-st N] [--curve \"0:1,5:2\"]
  vertcraft-cli edit <video> --to mp4 --out <pasta> [--start-ms N] [--end-ms N] [--cut fast|precise] [--mute]
  vertcraft-cli recipes [--kind image|video|audio | --input <arquivo>]
  vertcraft-cli probe <entrada> | --url <link>
  vertcraft-cli formats --kind image|video|audio
  vertcraft-cli presets --group quality|social|effect
  vertcraft-cli check --for convert|download|effect|edit|all
  vertcraft-cli update --check

Globais: --json (um objeto final), --dry-run (sem escrita nem rede), --progress jsonl (eventos no stderr).
Em convert, download, effect e edit: --details acrescenta medidas do resultado ao JSON.
Contrato completo em docs/automacao/AGENTS.md."
        );
        return ExitCode::SUCCESS;
    }
    match analisar(&argv) {
        Ok(args) => executar(args),
        Err((comando, dry_run, json, falha)) => erro(comando.as_deref(), dry_run, json, &falha),
    }
}
