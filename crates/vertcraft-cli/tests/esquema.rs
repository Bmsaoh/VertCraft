//! O que a CLI imprime cumpre o esquema publicado, com mídia de verdade.

#[path = "../../../tests/apoio/mod.rs"]
mod apoio;
#[path = "../../../tests/apoio/esquema.rs"]
mod contrato_json;

use apoio::*;
use contrato_json::*;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::Ordering;

/// Roda com `--json` e confere stdout e eventos contra os esquemas.
fn cli(args: &[&str]) -> (i32, Value, Vec<Value>) {
    let saida = Command::new(env!("CARGO_BIN_EXE_vertcraft-cli"))
        .args(args)
        .args(["--json", "--progress", "jsonl"])
        .output()
        .unwrap();
    let texto = String::from_utf8(saida.stdout).unwrap();
    assert_eq!(texto.lines().count(), 1, "{args:?}: {texto}");
    let v: Value = serde_json::from_str(&texto).unwrap();
    let e = esquema("resultado.schema.json");
    conferir(&e, &e, &v).unwrap_or_else(|m| panic!("{args:?}: {m}"));
    let e = esquema("progresso.schema.json");
    let eventos: Vec<Value> = String::from_utf8(saida.stderr)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|_| panic!("{args:?}: {l}")))
        .inspect(|ev| conferir(&e, &e, ev).unwrap())
        .collect();
    let codigo = saida.status.code().unwrap();
    let saidas = esquema("saidas.json");
    let id = v["error"]["code"].as_str().unwrap_or("OK");
    assert_eq!(saidas[id], json!(codigo), "{args:?}: {id}");
    assert_eq!(v["ok"], json!(codigo == 0));
    (codigo, v, eventos)
}

fn sondar(arq: &str) -> Value {
    cli(&["probe", arq]).1["result"].clone()
}

#[test]
fn consultas_planos_e_erros() {
    let pasta = tempfile::tempdir().unwrap();
    let foto = pasta.path().join("foto exemplo.png");
    std::fs::write(&foto, b"ficticio").unwrap();
    let foto = foto.to_str().unwrap();
    let saida = pasta.path().join("saida");
    let out = saida.to_str().unwrap();
    for kind in ["image", "video", "audio"] {
        cli(&["formats", "--kind", kind]);
        cli(&["recipes", "--kind", kind]);
    }
    for g in ["quality", "social", "effect"] {
        cli(&["presets", "--group", g]);
    }
    assert_eq!(
        cli(&["recipes"]).1["result"]["recipes"]
            .as_array()
            .unwrap()
            .len(),
        10
    );
    let r = cli(&["recipes", foto]);
    assert_eq!(r.0, 2, "recipes não aceita arquivo solto");
    let r = cli(&["recipes", "--input", foto]).1;
    assert_eq!(r["result"]["recipes"][0]["id"], "light-image");
    assert_eq!(r["result"]["recipes"][0]["needed"], true);

    // Nada disto pode gravar nem abrir rede.
    let link = "https://example.invalid/filme";
    let plano = cli(&["convert", foto, "--to", "webp", "--out", out, "--dry-run"]).1;
    let mut chaves: Vec<_> = plano["result"].as_object().unwrap().keys().collect();
    chaves.sort();
    assert_eq!(
        chaves,
        ["candidate", "engines", "format", "network", "type"],
        "o plano v1 não ganhou campo"
    );
    cli(&["probe", "--url", link, "--dry-run"]);
    let trecho = [
        "download",
        link,
        "--video",
        "--out",
        out,
        "--start-ms",
        "1000",
        "--end-ms",
        "4000",
    ];
    let plano = cli(&[&trecho[..], &["--dry-run"]].concat()).1;
    assert_eq!(plano["result"]["network"], true);
    assert_eq!(plano["result"]["notes"].as_array().unwrap().len(), 1);
    let lote = cli(&[
        "batch",
        foto,
        "nao-existe-exemplo.png",
        foto,
        "--recipe",
        "common-photo",
        "--out",
        out,
        "--dry-run",
    ]);
    assert_eq!(lote.0, 6);
    let jobs = &lote.1["result"]["jobs"];
    assert!(jobs[0]["plan"]["candidate"]
        .as_str()
        .unwrap()
        .ends_with("foto exemplo.jpg"));
    assert!(jobs[2]["plan"]["candidate"]
        .as_str()
        .unwrap()
        .ends_with("foto exemplo (1).jpg"));
    assert_eq!(jobs[1]["error"]["code"], "INPUT_NOT_FOUND");
    assert!(!saida.exists());

    for (args, codigo) in [
        (vec!["convert", foto, "--out", out], "INVALID_ARGUMENT"),
        (
            vec!["convert", foto, "--recipe", "turbo", "--out", out],
            "INVALID_ARGUMENT",
        ),
        (
            vec![
                "convert",
                foto,
                "--recipe",
                "light-image",
                "--to",
                "png",
                "--out",
                out,
            ],
            "CONFLICT",
        ),
        (
            vec!["convert", foto, "--recipe", "light-gif", "--out", out],
            "UNSUPPORTED",
        ),
        (
            vec!["batch", "--to", "png", "--out", out],
            "INVALID_ARGUMENT",
        ),
        (
            vec!["batch", foto, "--to", "png", "--details", "--out", out],
            "INVALID_ARGUMENT",
        ),
        (
            vec![
                "download",
                link,
                "--video",
                "--out",
                out,
                "--start-ms",
                "1000",
            ],
            "INVALID_ARGUMENT",
        ),
        (
            vec![
                "download",
                link,
                "--video",
                "--out",
                out,
                "--allow-full-read",
            ],
            "INVALID_ARGUMENT",
        ),
        (vec!["probe", foto, "--url", link], "CONFLICT"),
        (
            vec!["probe", "--url", "file:///c:/exemplo"],
            "INVALID_ARGUMENT",
        ),
        (vec!["probe", "nao-existe-exemplo.mp4"], "INPUT_NOT_FOUND"),
        (vec!["voar"], "INVALID_ARGUMENT"),
    ] {
        let r = cli(&args);
        assert_eq!(r.1["error"]["code"], codigo, "{args:?}");
    }
    assert!(!saida.exists());
}

/// Cada receita, de verdade, com o que ela promete medido no arquivo.
#[test]
fn todas_as_receitas_entregam_o_que_prometem() {
    if !tem_motores() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let em = |n: &str| pasta.path().join(n).to_str().unwrap().to_string();
    let (video, leve, foto, voz) = (
        em("aula.mp4"),
        em("curto.mp4"),
        em("foto.png"),
        em("voz.wav"),
    );
    gerar_video(Path::new(&video), 8, 18_000);
    gerar_video(Path::new(&leve), 2, 800);
    gerar(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=2400x1600:d=0.04",
            "-frames:v",
            "1",
        ],
        Path::new(&foto),
    );
    gerar(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=300:d=6",
            "-af",
            "volume=0.05",
            "-ar",
            "48000",
        ],
        Path::new(&voz),
    );
    let bytes = |p: &str| std::fs::metadata(p).unwrap().len();
    let entrada_video = bytes(&video);
    assert!(
        entrada_video > 16_500_000,
        "a origem precisa passar dos limites: {entrada_video}"
    );
    let out = em("saida");
    let receita = |id: &str, entrada: &str| {
        let antes = std::fs::read(entrada).unwrap();
        let r = cli(&["convert", entrada, "--recipe", id, "--out", &out]).1["result"].clone();
        assert_eq!(
            std::fs::read(entrada).unwrap(),
            antes,
            "{id} mexeu na origem"
        );
        assert_eq!(r["bytes"], bytes(r["path"].as_str().unwrap()), "{id}");
        assert_eq!(r["input_bytes"], bytes(entrada), "{id}");
        r
    };
    for (id, mb) in [("up-to-10mb", 10), ("up-to-16mb", 16)] {
        let r = receita(id, &video);
        assert!(r["bytes"].as_u64().unwrap() <= mb * 1_000_000, "{r}");
        assert_eq!(r["unchanged"], false);
    }
    let r = receita("up-to-10mb", &leve);
    assert_eq!(
        (&r["unchanged"], &r["bytes"]),
        (&json!(true), &json!(bytes(&leve)))
    );
    assert_eq!(r["notes"].as_array().unwrap().len(), 1);

    let r = receita("vertical", &leve);
    assert_eq!(
        (&r["media"]["width"], &r["media"]["height"]),
        (&json!(1080), &json!(1920))
    );
    let r = receita("light-gif", &leve);
    assert_eq!(
        (&r["format"], &r["media"]["width"]),
        (&json!("gif"), &json!(480))
    );
    let r = receita("audio-only", &leve);
    assert_eq!(
        (&r["format"], &r["media"]["has_video"]),
        (&json!("mp3"), &json!(false))
    );
    let r = receita("no-sound", &leve);
    assert_eq!(r["media"]["has_audio"], false);
    assert_eq!(r["media"]["codec_video"], "h264");
    let r = receita("light-image", &foto);
    assert_eq!(
        (&r["format"], &r["media"]["width"]),
        (&json!("webp"), &json!(1920))
    );
    let r = receita("common-photo", &foto);
    assert_eq!(
        (&r["format"], &r["media"]["width"]),
        (&json!("jpg"), &json!(1920))
    );
    let r = receita("light-audio", &voz);
    assert!(r["bytes"].as_u64().unwrap() < bytes(&voz) / 4, "{r}");
    let r = receita("even-volume", &voz);
    assert_eq!(r["format"], "wav");
    assert_eq!(
        sondar(r["path"].as_str().unwrap())["codec_audio"],
        "pcm_s16le"
    );
}

#[test]
fn lote_segue_depois_de_uma_falha_e_conta_tudo() {
    if !tem_motores() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let em = |n: &str| pasta.path().join(n).to_str().unwrap().to_string();
    let (a, b, ruim) = (em("a.mp4"), em("a.mov"), em("quebrado.mp4"));
    gerar_video(Path::new(&a), 2, 800);
    std::fs::copy(&a, &b).unwrap();
    std::fs::write(&ruim, b"isto nao e um video").unwrap();
    let out = em("saida");
    let (codigo, v, eventos) = cli(&[
        "batch",
        &a,
        &ruim,
        &b,
        "--to",
        "gif",
        "--quality",
        "light",
        "--out",
        &out,
    ]);
    assert_eq!(codigo, 6, "{v}");
    let r = &v["result"];
    assert_eq!((&r["done"], &r["failed"]), (&json!(2), &json!(1)));
    assert_eq!(r["jobs"][1]["error"]["code"], "PROCESS_FAILED");
    assert!(r["jobs"][0]["file"]["path"]
        .as_str()
        .unwrap()
        .ends_with("a.gif"));
    assert!(r["jobs"][2]["file"]["path"]
        .as_str()
        .unwrap()
        .ends_with("a (1).gif"));
    assert_eq!(
        sobras(Path::new(&out)).len(),
        2,
        "sem parcial nem temporário"
    );
    let estados: Vec<_> = eventos
        .iter()
        .filter(|e| e["event"] == "job")
        .map(|e| (e["job"].as_u64().unwrap(), e["status"].as_str().unwrap()))
        .collect();
    assert_eq!(
        estados,
        [
            (0, "running"),
            (0, "done"),
            (1, "running"),
            (1, "failed"),
            (2, "running"),
            (2, "done")
        ]
    );

    let (codigo, v, _) = cli(&["batch", &a, &b, "--recipe", "no-sound", "--out", &out]);
    assert_eq!((codigo, &v["result"]["done"]), (0, &json!(2)));

    // Quem não pede detalhes recebe o resultado v1 de sempre.
    let simples = cli(&["convert", &a, "--to", "mp3", "--out", &out]).1;
    let mut chaves: Vec<_> = simples["result"].as_object().unwrap().keys().collect();
    chaves.sort();
    assert_eq!(chaves, ["bytes", "format", "path", "type"]);
    let com = cli(&["convert", &a, "--to", "mp3", "--out", &out, "--details"]).1;
    assert_eq!(com["result"]["media"]["codec_audio"], "mp3");
}

#[test]
fn trecho_so_le_a_mais_com_permissao() {
    if !tem_motores() || !tem_ytdlp() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let video = pasta.path().join("paisagem.mp4");
    gerar_video(&video, 40, 1600);
    let dados = std::fs::read(&video).unwrap();
    let total = dados.len() as u64;
    let saida = pasta.path().join("saida");
    let out = saida.to_str().unwrap();

    let s = servir(dados.clone(), Modo::Pula);
    let info = cli(&["probe", "--url", &s.url]).1;
    assert_eq!(info["result"]["seekable"], true);
    assert_eq!(info["result"]["title"], "paisagem");
    assert!(
        !info.to_string().contains("127.0.0.1"),
        "não devolve o endereço"
    );
    s.enviados.store(0, Ordering::Relaxed);
    let baixar = |url: &str, formato: &str, ini: &str, fim: &str, extra: &[&str]| {
        let base = [
            "download",
            url,
            formato,
            "--out",
            out,
            "--start-ms",
            ini,
            "--end-ms",
            fim,
        ];
        cli(&[&base[..], extra].concat())
    };
    let (codigo, v, eventos) = baixar(&s.url, "--video", "30000", "33000", &[]);
    assert_eq!(codigo, 0, "{v}");
    let r = &v["result"];
    assert_eq!(r["section"], json!({"start_ms": 30000, "end_ms": 33000}));
    let dur = r["media"]["duration_secs"].as_f64().unwrap();
    assert!((dur - 3.0).abs() < 0.3, "{dur}");
    let rede = s.enviados.load(Ordering::Relaxed);
    assert!(rede < total / 2, "leu {rede} de {total} bytes");
    assert!(eventos
        .iter()
        .any(|e| e["phase"] == "download" && e["fraction"].is_number()));

    let (_, v, _) = baixar(&s.url, "--audio", "4000", "6000", &[]);
    assert_eq!(v["result"]["media"]["codec_audio"], "mp3");
    let dur = v["result"]["media"]["duration_secs"].as_f64().unwrap();
    assert!((dur - 2.0).abs() < 0.2, "{dur}");

    let antes = sobras(&saida).len();
    let s = servir(dados, Modo::NaoPula);
    let (codigo, v, _) = baixar(&s.url, "--video", "4000", "6000", &[]);
    assert_eq!(
        (codigo, &v["error"]["code"]),
        (2, &json!("CHOICE_REQUIRED"))
    );
    assert_eq!(sobras(&saida).len(), antes, "parou antes de gravar");
    let (codigo, v, _) = baixar(&s.url, "--video", "4000", "6000", &["--allow-full-read"]);
    assert_eq!(codigo, 0, "{v}");
    assert_eq!(sobras(&saida).len(), antes + 1);
}

/// Exemplo desatualizado ensina errado: cada JSON do manual cumpre o
/// esquema publicado.
#[test]
fn exemplos_do_manual_cumprem_o_esquema() {
    let pasta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/automacao");
    let (resultado, progresso) = (
        esquema("resultado.schema.json"),
        esquema("progresso.schema.json"),
    );
    let mut vistos = 0;
    for nome in ["AGENTS.md", "README.md"] {
        let texto = std::fs::read_to_string(pasta.join(nome)).unwrap();
        for linha in texto.lines().filter(|l| l.starts_with("{\"v\":1")) {
            let v: Value = serde_json::from_str(linha).unwrap_or_else(|e| panic!("{e}: {linha}"));
            let e = if v.get("event").is_some() {
                &progresso
            } else {
                &resultado
            };
            conferir(e, e, &v).unwrap_or_else(|m| panic!("{nome}: {linha}\n{m}"));
            vistos += 1;
        }
    }
    assert!(vistos >= 25, "{vistos}");
}
