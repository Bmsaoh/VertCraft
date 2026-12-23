//! Receitas, lote, trecho e segundo plano pelo protocolo real, com
//! mídia sintética. As respostas passam pelo mesmo esquema da CLI.

#[path = "../../../tests/apoio/mod.rs"]
mod apoio;
#[path = "../../../tests/apoio/esquema.rs"]
mod contrato_json;

use apoio::*;
use contrato_json::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const PRAZO: Duration = Duration::from_secs(60);

struct Mcp {
    filho: Child,
    entrada: Option<ChildStdin>,
    linhas: Receiver<Value>,
    proximo: u64,
}

impl Mcp {
    fn subir() -> Self {
        let mut filho = Command::new(env!("CARGO_BIN_EXE_vertcraft-mcp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let saida = BufReader::new(filho.stdout.take().unwrap());
        let (tx, linhas) = channel();
        std::thread::spawn(move || {
            for l in saida.lines().map_while(Result::ok) {
                let _ = tx.send(serde_json::from_str(&l).expect("uma mensagem JSON por linha"));
            }
        });
        Self {
            entrada: filho.stdin.take(),
            filho,
            linhas,
            proximo: 0,
        }
    }
    fn enviar(&mut self, m: Value) {
        writeln!(self.entrada.as_mut().unwrap(), "{m}").unwrap();
    }
    /// Manda a chamada e devolve o id dela.
    fn pedir(&mut self, nome: &str, args: Value) -> u64 {
        self.proximo += 1;
        let id = self.proximo;
        self.enviar(
            json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
            "name": nome, "arguments": args, "_meta": {"progressToken": id}}}),
        );
        id
    }
    /// Espera a resposta de `id`, juntando os avisos que vierem antes.
    fn esperar(&mut self, id: u64) -> (Value, Vec<Value>) {
        let mut avisos = Vec::new();
        loop {
            let m = self.linhas.recv_timeout(PRAZO).expect("resposta no prazo");
            if m["id"] == id {
                return (m, avisos);
            }
            assert_eq!(m["method"], "notifications/progress", "{m}");
            avisos.push(m["params"].clone());
        }
    }
    /// Chama e confere o conteúdo contra o esquema publicado.
    fn chamar(&mut self, nome: &str, args: Value) -> Value {
        let id = self.pedir(nome, args);
        let r = self.esperar(id).0["result"].clone();
        conferir_resposta(&r);
        r["structuredContent"].clone()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

fn conferir_resposta(r: &Value) {
    let e = esquema("resultado.schema.json");
    let c = &r["structuredContent"];
    let parte = |nome: &str, v: &Value| {
        conferir(&e, &e["$defs"][nome], v).unwrap_or_else(|m| panic!("{nome}: {m}"))
    };
    if r["isError"] == json!(true) {
        parte("error", &c["error"]);
        if !c["result"].is_null() {
            parte("batch", &c["result"]);
        }
        return;
    }
    let tipo = c["type"].as_str().unwrap();
    let nome = match tipo {
        "file" if c.get("media").is_some() => "file_details",
        outro => outro,
    };
    parte(nome, c);
}

fn codigo(r: &Value) -> &str {
    r["error"]["code"].as_str().unwrap_or("OK")
}

/// Processos ffmpeg que ainda trabalham em algum arquivo de `pasta`.
fn motores_em(pasta: &Path) -> usize {
    let nome = pasta.file_name().unwrap().to_str().unwrap();
    let saida = if cfg!(windows) {
        let consulta = "Get-CimInstance Win32_Process -Filter \"Name='ffmpeg.exe' or Name='yt-dlp.exe'\" | ForEach-Object CommandLine";
        Command::new("powershell")
            .args(["-NoProfile", "-Command", consulta])
            .output()
    } else {
        Command::new("ps").args(["-eo", "args"]).output()
    };
    let texto = String::from_utf8_lossy(&saida.unwrap().stdout).into_owned();
    texto.lines().filter(|l| l.contains(nome)).count()
}

#[test]
fn consultas_e_recusas() {
    let pasta = tempfile::tempdir().unwrap();
    let foto = pasta.path().join("foto.png");
    std::fs::write(&foto, b"ficticio").unwrap();
    let saida = pasta.path().join("saida");
    let mut m = Mcp::subir();
    let r = m.chamar("vertcraft_recipes", json!({}));
    assert_eq!(r["recipes"].as_array().unwrap().len(), 10);
    let r = m.chamar("vertcraft_recipes", json!({"input": foto}));
    assert_eq!(r["recipes"][0]["id"], "light-image");
    assert_eq!(
        m.chamar("vertcraft_presets", json!({"group": "social"}))["group"],
        "social"
    );
    m.chamar("vertcraft_formats", json!({"kind": "audio"}));
    let r = m.chamar(
        "vertcraft_batch",
        json!({"inputs": [foto, foto], "recipe": "common-photo", "output_dir": saida, "dry_run": true}),
    );
    assert_eq!(r["planned"], 2);
    let url = "https://example.invalid/filme";
    let r = m.chamar(
        "vertcraft_download",
        json!({"url": url, "to": "mp3", "output_dir": saida, "start_ms": 0, "end_ms": 9000, "dry_run": true}),
    );
    assert_eq!(r["network"], true);
    for (nome, args, esperado) in [
        (
            "vertcraft_convert",
            json!({"input": foto, "output_dir": saida}),
            "INVALID_ARGUMENT",
        ),
        (
            "vertcraft_convert",
            json!({"input": foto, "output_dir": saida, "recipe": "vertical", "background": true}),
            "UNSUPPORTED",
        ),
        (
            "vertcraft_convert",
            json!({"input": foto, "output_dir": saida, "to": "webp", "dry_run": true, "background": true}),
            "CONFLICT",
        ),
        (
            "vertcraft_download",
            json!({"url": url, "to": "mp4", "output_dir": saida, "start_ms": 500}),
            "INVALID_ARGUMENT",
        ),
        (
            "vertcraft_batch",
            json!({"inputs": [], "to": "png", "output_dir": saida}),
            "INVALID_ARGUMENT",
        ),
        (
            "vertcraft_probe",
            json!({"input": foto, "url": url}),
            "CONFLICT",
        ),
        ("vertcraft_probe", json!({}), "INVALID_ARGUMENT"),
        (
            "vertcraft_job_status",
            json!({"job_id": "job-99"}),
            "INVALID_ARGUMENT",
        ),
        (
            "vertcraft_job_status",
            json!({"wait_ms": 10}),
            "INVALID_ARGUMENT",
        ),
        ("vertcraft_job_cancel", json!({}), "INVALID_ARGUMENT"),
    ] {
        let r = m.chamar(nome, args.clone());
        assert_eq!(codigo(&r), esperado, "{nome} {args}");
    }
    assert_eq!(
        m.chamar("vertcraft_job_status", json!({}))["jobs"],
        json!([])
    );
    assert!(!saida.exists());
}

#[test]
fn receita_lote_e_trecho_pelo_protocolo() {
    if !tem_motores() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let em = |n: &str| pasta.path().join(n);
    let (video, ruim, saida) = (em("aula.mp4"), em("quebrado.mp4"), em("saida"));
    gerar_video(&video, 12, 1600);
    std::fs::write(&ruim, b"isto nao e um video").unwrap();
    let mut m = Mcp::subir();

    let r = m.chamar(
        "vertcraft_convert",
        json!({"input": video, "recipe": "audio-only", "output_dir": saida}),
    );
    assert_eq!(
        (&r["format"], &r["media"]["has_video"]),
        (&json!("mp3"), &json!(false))
    );
    // Pedido antigo recebe a resposta antiga.
    let r = m.chamar(
        "vertcraft_convert",
        json!({"input": video, "to": "mp3", "output_dir": saida}),
    );
    assert_eq!(r.as_object().unwrap().len(), 4, "{r}");

    let id = m.pedir(
        "vertcraft_batch",
        json!({"inputs": [video, ruim, video], "to": "gif", "output_dir": saida}),
    );
    let (r, avisos) = m.esperar(id);
    conferir_resposta(&r["result"]);
    let c = &r["result"]["structuredContent"];
    assert_eq!(codigo(c), "BATCH_INCOMPLETE");
    assert_eq!(
        (&c["result"]["done"], &c["result"]["failed"]),
        (&json!(2), &json!(1))
    );
    let texto = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        texto.contains("BATCH_INCOMPLETE") && texto.contains("aula (1).gif"),
        "{texto}"
    );
    let passos: Vec<f64> = avisos
        .iter()
        .map(|a| a["progress"].as_f64().unwrap())
        .collect();
    assert!(passos.windows(2).all(|p| p[0] < p[1]), "{passos:?}");
    assert!(avisos.iter().all(|a| a["total"] == 3));

    if tem_ytdlp() {
        let s = servir(std::fs::read(&video).unwrap(), Modo::Pula);
        assert_eq!(
            m.chamar("vertcraft_probe", json!({"url": s.url}))["seekable"],
            true
        );
        let r = m.chamar(
            "vertcraft_download",
            json!({"url": s.url, "to": "mp4", "output_dir": saida, "start_ms": 4000, "end_ms": 7000}),
        );
        assert_eq!(r["section"], json!({"start_ms": 4000, "end_ms": 7000}));
        let s = servir(std::fs::read(&video).unwrap(), Modo::NaoPula);
        let r = m.chamar(
            "vertcraft_download",
            json!({"url": s.url, "to": "mp4", "output_dir": saida, "start_ms": 4000, "end_ms": 7000}),
        );
        assert_eq!(codigo(&r), "CHOICE_REQUIRED");
        assert!(r["error"]["detail"]
            .as_str()
            .unwrap()
            .contains("allow_full_read"));
    }
}

#[test]
fn segundo_plano_tem_status_e_cancelamento() {
    if !tem_motores() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let em = |n: &str| pasta.path().join(n);
    let (longo, curto, saida) = (em("longo.mp4"), em("curto.mp4"), em("saida"));
    gerar_video(&longo, 120, 900);
    gerar_video(&curto, 1, 900);
    let mut m = Mcp::subir();
    let pedido =
        |v: &Path, to: &str| json!({"input": v, "to": to, "output_dir": saida, "background": true});
    let a = m.chamar("vertcraft_convert", pedido(&longo, "webm"));
    assert_eq!(
        (&a["status"], &a["job_id"]),
        (&json!("queued"), &json!("job-1"))
    );
    m.chamar("vertcraft_convert", pedido(&longo, "mkv"));
    m.chamar("vertcraft_convert", pedido(&curto, "gif"));

    // Uma chamada comum longa não impede ver o status nem cancelar.
    let comum = m.pedir(
        "vertcraft_convert",
        json!({"input": longo, "to": "mov", "output_dir": saida}),
    );
    let prazo = Instant::now() + PRAZO;
    let andando = loop {
        let id = m.pedir(
            "vertcraft_job_status",
            json!({"job_id": "job-1", "wait_ms": 200}),
        );
        let (r, _) = m.esperar(id);
        conferir_resposta(&r["result"]);
        let c = r["result"]["structuredContent"].clone();
        if c["fraction"].as_f64().is_some_and(|f| f > 0.0) {
            break c;
        }
        assert!(Instant::now() < prazo, "{c}");
    };
    assert_eq!(
        (&andando["status"], &andando["phase"]),
        (&json!("running"), &json!("encode"))
    );

    let id = m.pedir("vertcraft_job_cancel", json!({"job_id": "job-2"}));
    let c = m.esperar(id).0["result"]["structuredContent"].clone();
    assert_eq!(
        (&c["status"], &c["elapsed_ms"]),
        (&json!("cancelled"), &Value::Null)
    );
    let id = m.pedir("vertcraft_job_cancel", json!({"job_id": "job-1"}));
    let c = m.esperar(id).0["result"]["structuredContent"].clone();
    assert_eq!(
        (&c["status"], codigo(&c)),
        (&json!("cancelled"), "CANCELLED")
    );

    m.enviar(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": comum}}));
    let r = m.esperar(comum).0["result"]["structuredContent"].clone();
    assert_eq!(codigo(&r), "CANCELLED");

    // A terceira roda depois das canceladas e termina sozinha.
    let c = m.chamar(
        "vertcraft_job_status",
        json!({"job_id": "job-3", "wait_ms": 60000}),
    );
    assert_eq!(
        (&c["status"], &c["result"]["format"]),
        (&json!("done"), &json!("gif"))
    );
    let lista = m.chamar("vertcraft_job_status", json!({}));
    assert_eq!(lista["jobs"].as_array().unwrap().len(), 3);
    let ficou = sobras(&saida);
    assert_eq!(ficou.len(), 1, "só o gif: {ficou:?}");
    assert_eq!(motores_em(pasta.path()), 0, "nenhum motor órfão");
}

/// O cliente some no meio do trabalho: nada fica rodando nem pela metade.
#[test]
fn cliente_que_fecha_nao_deixa_motor_orfao() {
    if !tem_motores() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let (longo, saida) = (pasta.path().join("longo.mp4"), pasta.path().join("saida"));
    gerar_video(&longo, 120, 900);
    let mut m = Mcp::subir();
    let base = json!({"input": longo, "to": "webm", "output_dir": saida});
    let mut fundo = base.clone();
    fundo["background"] = json!(true);
    m.chamar("vertcraft_convert", fundo);
    m.pedir("vertcraft_convert", base);
    let prazo = Instant::now() + PRAZO;
    while motores_em(pasta.path()) < 2 {
        assert!(Instant::now() < prazo, "os dois motores não subiram");
    }
    m.entrada = None;
    let fim = Instant::now();
    while m.filho.try_wait().unwrap().is_none() {
        assert!(fim.elapsed() < Duration::from_secs(12), "não encerrou");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(motores_em(pasta.path()), 0, "ffmpeg órfão");
    assert_eq!(sobras(&saida), Vec::<std::path::PathBuf>::new());
}

#[test]
fn cancelar_download_solta_a_rede() {
    if !tem_motores() || !tem_ytdlp() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let saida = pasta.path().join("saida");
    let s = servir(Vec::new(), Modo::Lento);
    let mut m = Mcp::subir();
    m.chamar(
        "vertcraft_download",
        json!({"url": s.url, "to": "mp4", "output_dir": saida, "background": true}),
    );
    let prazo = Instant::now() + PRAZO;
    while s.abertas.load(Ordering::Relaxed) == 0 {
        assert!(Instant::now() < prazo, "não conectou");
        std::thread::sleep(Duration::from_millis(20));
    }
    let r = m.chamar("vertcraft_job_cancel", json!({"job_id": "job-1"}));
    assert_eq!(r["status"], "cancelled");
    while s.abertas.load(Ordering::Relaxed) > 0 {
        assert!(Instant::now() < prazo, "a conexão continuou aberta");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(sobras(&saida), Vec::<std::path::PathBuf>::new());
}
