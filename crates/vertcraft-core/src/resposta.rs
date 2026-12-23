//! Textos JSON do contrato v1. A CLI imprime e o MCP devolve exatamente
//! os mesmos, sem depender de uma biblioteca de JSON no núcleo.
//!
//! O formato de `file` e `plan` é fechado no esquema v1. Campo novo só
//! aparece quando quem chama usa algo novo ou pede detalhes.

use crate::contrato::*;
use crate::receitas::{receitas_para, todas, ReceitaPronta};
use crate::{detect_kind, MediaKind};
use std::fmt::Write;
use std::path::Path;

/// Texto entre aspas, com o que o JSON obriga a escapar.
pub fn texto(s: &str) -> String {
    let mut saida = String::with_capacity(s.len() + 2);
    saida.push('"');
    for c in s.chars() {
        match c {
            '"' => saida.push_str("\\\""),
            '\\' => saida.push_str("\\\\"),
            '\n' => saida.push_str("\\n"),
            '\r' => saida.push_str("\\r"),
            '\t' => saida.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(saida, "\\u{:04x}", c as u32);
            }
            c => saida.push(c),
        }
    }
    saida.push('"');
    saida
}

fn ou_nulo<T>(valor: Option<T>, mostra: impl Fn(T) -> String) -> String {
    valor.map_or_else(|| "null".into(), mostra)
}

fn lista(itens: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", itens.into_iter().collect::<Vec<_>>().join(","))
}

fn textos(itens: &[String]) -> String {
    lista(itens.iter().map(|n| texto(n)))
}

fn caminho(p: &Path) -> String {
    texto(&p.to_string_lossy())
}

/// Segundos com três casas. Medida que não é número vira `null`.
fn segundos(v: Option<f64>) -> String {
    ou_nulo(v.filter(|v| v.is_finite()), |v| format!("{v:.3}"))
}

pub fn tipo(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Image => "image",
        MediaKind::Video => "video",
        MediaKind::Audio => "audio",
        MediaKind::Unknown => "unknown",
    }
}

pub fn falha(f: &Failure) -> String {
    let detalhe = f
        .detail
        .as_ref()
        .filter(|d| !d.is_empty())
        .map(|d| format!(",\"detail\":{}", texto(d)))
        .unwrap_or_default();
    format!(
        "{{\"code\":\"{}\",\"message\":{}{detalhe}}}",
        f.code.id(),
        texto(&f.message)
    )
}

pub fn plano(p: &Plan) -> String {
    let notas = if p.notes.is_empty() {
        String::new()
    } else {
        format!(",\"notes\":{}", textos(&p.notes))
    };
    format!(
        "{{\"type\":\"plan\",\"format\":\"{}\",\"candidate\":{},\"engines\":{},\"network\":{}{notas}}}",
        p.format.id(),
        ou_nulo(p.candidate.as_deref(), caminho),
        lista(p.engines.iter().map(|t| format!("\"{}\"", t.id()))),
        p.network
    )
}

fn campos_da_midia(m: &MediaInfo) -> String {
    let s = m.streams.clone().unwrap_or_default();
    let medida = |v: u32| ou_nulo(Some(v).filter(|v| *v > 0), |v| v.to_string());
    let codec = |c: &Option<String>| ou_nulo(c.as_deref(), texto);
    // Uma imagem parada chega do ffprobe com a duração de um quadro só.
    let anda = m.kind != MediaKind::Image || s.duracao.is_some_and(|d| d > 0.1);
    let quadros = s.fps.filter(|(_, d)| anda && *d > 0);
    format!(
        "\"kind\":\"{}\",\"duration_secs\":{},\"width\":{},\"height\":{},\"has_audio\":{},\"has_video\":{},\"codec_video\":{},\"codec_audio\":{},\"fps\":{},\"bytes\":{},\"readable\":{}",
        tipo(m.kind),
        segundos(s.duracao.filter(|_| anda)),
        medida(s.largura),
        medida(s.altura),
        s.tem_audio,
        s.tem_video,
        codec(&s.codec_video),
        codec(&s.codec_audio),
        segundos(quadros.map(|(n, d)| f64::from(n) / f64::from(d))),
        m.bytes,
        m.streams.is_some()
    )
}

pub fn sonda(m: &MediaInfo) -> String {
    format!(
        "{{\"type\":\"probe\",{},\"outputs\":{}}}",
        campos_da_midia(m),
        lista(m.outputs.iter().map(|f| format!("\"{}\"", f.id())))
    )
}

pub fn link(l: &LinkInfo) -> String {
    format!(
        "{{\"type\":\"link\",\"title\":{},\"duration_secs\":{},\"seekable\":{},\"outputs\":[\"mp4\",\"mp3\"]}}",
        ou_nulo(l.title.as_deref(), texto),
        segundos(l.duration_secs),
        ou_nulo(l.seekable, |v| v.to_string())
    )
}

/// Resultado de uma tarefa. `midia` acrescenta os detalhes.
pub fn arquivo(o: &Output, midia: Option<&MediaInfo>) -> String {
    let mut s = format!(
        "{{\"type\":\"file\",\"path\":{},\"format\":\"{}\",\"bytes\":{}",
        caminho(&o.path),
        o.format.id(),
        o.bytes
    );
    if let Some(m) = midia {
        let _ = write!(
            s,
            ",\"input_bytes\":{},\"elapsed_ms\":{},\"unchanged\":{},\"section\":{},\"notes\":{},\"media\":{{{}}}",
            ou_nulo(o.input_bytes, |b| b.to_string()),
            o.elapsed_ms,
            o.unchanged,
            ou_nulo(o.section, |(i, f)| format!(
                "{{\"start_ms\":{i},\"end_ms\":{f}}}"
            )),
            textos(&o.notes),
            campos_da_midia(m)
        );
    }
    s.push('}');
    s
}

/// Tarefa concluída com os detalhes lidos do arquivo que ficou no disco.
pub fn arquivo_com_detalhes(motor: &MotorLocal, o: &Output) -> String {
    arquivo(o, motor.inspect_file(&o.path).ok().as_ref())
}

/// Receitas de um tipo, ou de um arquivo. Com arquivo, diz o formato que
/// sai e se vale a pena: quem já cabe no limite não precisa.
pub fn receitas(filtro: Option<MediaKind>, entrada: Option<(&Path, u64)>) -> String {
    let tipos: Vec<ReceitaPronta> = match (entrada, filtro) {
        (Some((p, _)), _) => receitas_para(detect_kind(p)).to_vec(),
        (None, Some(t)) => receitas_para(t).to_vec(),
        (None, None) => todas().collect(),
    };
    let itens = tipos.iter().map(|r| {
        let formato = match entrada {
            Some((p, _)) => texto(r.formato(p)),
            // Sem arquivo, só responde quando não depende dele.
            None => match r {
                ReceitaPronta::SemSom | ReceitaPronta::VolumeNivelado => "null".into(),
                _ => texto(r.formato(Path::new(""))),
            },
        };
        let serve = entrada
            .map(|(p, bytes)| format!(",\"needed\":{}", r.serve(p, bytes)))
            .unwrap_or_default();
        format!(
            "{{\"id\":\"{}\",\"kind\":\"{}\",\"name\":{},\"hint\":{},\"format\":{formato}{serve}}}",
            r.id(),
            tipo(r.tipo()),
            texto(&r.nome()),
            texto(r.dica())
        )
    });
    format!("{{\"type\":\"recipes\",\"recipes\":{}}}", lista(itens))
}

fn lote_com<T>(
    entradas: &[String],
    resultados: &[Outcome<T>],
    feito: &str,
    chave: &str,
    mostra: impl Fn(&T) -> String,
) -> String {
    let nome = |r: &Outcome<T>| if r.is_ok() { feito } else { situacao(r) };
    let conta = |s: &str| resultados.iter().filter(|r| nome(r) == s).count();
    let itens = resultados
        .iter()
        .zip(entradas)
        .enumerate()
        .map(|(i, (r, e))| {
            let corpo = match r {
                Ok(v) => format!("\"{chave}\":{}", mostra(v)),
                Err(f) => format!("\"error\":{}", falha(f)),
            };
            format!(
                "{{\"index\":{i},\"input\":{},\"status\":\"{}\",{corpo}}}",
                texto(e),
                nome(r)
            )
        });
    let itens = lista(itens);
    format!(
        "{{\"type\":\"batch\",\"total\":{},\"{feito}\":{},\"failed\":{},\"cancelled\":{},\"jobs\":{itens}}}",
        resultados.len(),
        conta(feito),
        conta("failed"),
        conta("cancelled")
    )
}

pub fn lote(motor: &MotorLocal, entradas: &[String], resultados: &[Outcome<Output>]) -> String {
    lote_com(entradas, resultados, "done", "file", |o| {
        arquivo_com_detalhes(motor, o)
    })
}

pub fn plano_do_lote(entradas: &[String], resultados: &[Outcome<Plan>]) -> String {
    lote_com(entradas, resultados, "planned", "plan", plano)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_escapa_o_que_quebraria_o_json() {
        assert_eq!(texto("a\"b\\c\n\u{1}ç"), "\"a\\\"b\\\\c\\n\\u0001ç\"");
    }

    #[test]
    fn resultado_simples_fica_como_no_v1() {
        let mut o = Output {
            path: "saida/serra.webp".into(),
            bytes: 84322,
            format: Format::Webp,
            elapsed_ms: 7,
            input_bytes: Some(9),
            unchanged: false,
            section: Some((1000, 2500)),
            notes: vec!["nota".into()],
        };
        assert_eq!(
            arquivo(&o, None),
            r#"{"type":"file","path":"saida/serra.webp","format":"webp","bytes":84322}"#
        );
        o.section = Some((1000, 2500));
        let m = MediaInfo {
            kind: MediaKind::Audio,
            bytes: 84322,
            streams: None,
            outputs: vec![],
        };
        let com = arquivo(&o, Some(&m));
        assert!(com.contains(r#""section":{"start_ms":1000,"end_ms":2500},"notes":["nota"]"#));
        assert!(com.contains(r#""width":null"#) && com.contains(r#""readable":false"#));
    }

    #[test]
    fn receitas_dizem_o_formato_so_quando_da_para_saber() {
        let geral = receitas(None, None);
        assert_eq!(geral.matches("\"id\":").count(), 10);
        assert!(geral.contains(r#""id":"no-sound","kind":"video","name":"Sem som","hint":"Rápido, não refaz a imagem","format":null}"#));
        let do_arquivo = receitas(None, Some((Path::new("a.webm"), 3_000_000)));
        assert!(do_arquivo.contains(r#""format":"webm","needed":true"#));
        assert!(do_arquivo.contains(r#""id":"up-to-10mb","kind":"video","name":"Até 10 MB","hint":"Cabe no Discord grátis","format":"mp4","needed":false"#));
        assert_eq!(
            receitas(Some(MediaKind::Unknown), None),
            r#"{"type":"recipes","recipes":[]}"#
        );
    }
}
