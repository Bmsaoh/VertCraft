//! Testes do protocolo MCP por stdio, com corpus sintético gerado
//! na hora (lavfi). Nada de dados reais.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};

struct Servidor {
    filho: Child,
    saida: BufReader<std::process::ChildStdout>,
}

impl Servidor {
    fn subir() -> Self {
        let mut filho = Command::new(env!("CARGO_BIN_EXE_vertcraft-mcp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("subir vertcraft-mcp");
        let saida = BufReader::new(filho.stdout.take().unwrap());
        Self { filho, saida }
    }
    fn enviar(&mut self, mensagem: &str) {
        let stdin = self.filho.stdin.as_mut().unwrap();
        writeln!(stdin, "{mensagem}").unwrap();
        stdin.flush().unwrap();
    }
    fn ler_resposta(&mut self) -> serde_json::Value {
        // Pula notificações de progresso até a resposta com id.
        loop {
            let mut linha = String::new();
            let n = self.saida.read_line(&mut linha).expect("ler resposta");
            assert!(n > 0, "servidor fechou sem responder");
            let valor: serde_json::Value = serde_json::from_str(&linha).expect("JSON válido");
            if valor.get("id").is_some() {
                return valor;
            }
        }
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

#[test]
fn initialize_e_tools_list() {
    let mut servidor = Servidor::subir();
    servidor.enviar(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"teste","version":"0"}}}"#,
    );
    let resposta = servidor.ler_resposta();
    assert_eq!(resposta["result"]["serverInfo"]["name"], "vertcraft");
    assert_eq!(resposta["result"]["protocolVersion"], "2025-06-18");
    servidor.enviar(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    servidor.enviar(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    let resposta = servidor.ler_resposta();
    let nomes: Vec<&str> = resposta["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for esperado in [
        "vertcraft_formats",
        "vertcraft_presets",
        "vertcraft_check",
        "vertcraft_probe",
        "vertcraft_convert",
        "vertcraft_download",
        "vertcraft_effect",
        "vertcraft_edit",
        "vertcraft_update_check",
    ] {
        assert!(nomes.contains(&esperado), "faltou {esperado} em {nomes:?}");
    }
}

#[test]
fn tools_call_converte_e_erra_legivel() {
    let pasta = tempfile::tempdir().unwrap();
    let entrada = pasta.path().join("tom exemplo.wav");
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-ar",
            "44100",
        ])
        .arg(&entrada)
        .status()
        .expect("ffmpeg do sistema para gerar corpus sintético");
    assert!(status.success());
    let saida = pasta.path().join("saida");

    let mut servidor = Servidor::subir();
    servidor.enviar(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"teste","version":"0"}}}"#,
    );
    let _ = servidor.ler_resposta();

    // probe
    servidor.enviar(&format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"vertcraft_probe","arguments":{{"input":{}}}}}}}"#,
        serde_json::to_string(&entrada.to_string_lossy()).unwrap()
    ));
    let resposta = servidor.ler_resposta();
    assert_eq!(resposta["result"]["isError"], false);
    assert_eq!(resposta["result"]["structuredContent"]["kind"], "audio");
    assert_eq!(resposta["result"]["structuredContent"]["has_audio"], true);

    // convert com progresso
    servidor.enviar(&format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"vertcraft_convert","arguments":{{"input":{},"to":"mp3","output_dir":{}}},"_meta":{{"progressToken":"t1"}}}}}}"#,
        serde_json::to_string(&entrada.to_string_lossy()).unwrap(),
        serde_json::to_string(&saida.to_string_lossy()).unwrap()
    ));
    let resposta = servidor.ler_resposta();
    assert_eq!(resposta["result"]["isError"], false, "{resposta}");
    let caminho = resposta["result"]["structuredContent"]["path"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(std::path::Path::new(&caminho).is_file());
    assert!(
        resposta["result"]["structuredContent"]["bytes"]
            .as_u64()
            .unwrap()
            > 0
    );

    // erro legível: entrada que não existe
    servidor.enviar(
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"vertcraft_probe","arguments":{"input":"nao-existe-exemplo.mp4"}}}"#,
    );
    let resposta = servidor.ler_resposta();
    assert_eq!(resposta["result"]["isError"], true);
    assert_eq!(
        resposta["result"]["structuredContent"]["error"]["code"],
        "INPUT_NOT_FOUND"
    );

    // erro legível: argumento desconhecido
    servidor.enviar(
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"vertcraft_probe","arguments":{"input":"x.mp4","surpresa":1}}}"#,
    );
    let resposta = servidor.ler_resposta();
    assert_eq!(resposta["result"]["isError"], true);
    assert_eq!(
        resposta["result"]["structuredContent"]["error"]["code"],
        "INVALID_ARGUMENT"
    );

    // método desconhecido é erro JSON-RPC
    servidor.enviar(r#"{"jsonrpc":"2.0","id":6,"method":"nao/existe"}"#);
    let resposta = servidor.ler_resposta();
    assert_eq!(resposta["error"]["code"], -32601);
}
