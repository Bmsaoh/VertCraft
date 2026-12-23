//! Testes de contrato do CLI: envelopes JSON, códigos de saída,
//! --dry-run sem escrita e conversões reais com corpus sintético.
use std::path::{Path, PathBuf};
use std::process::Command;

fn cli(args: &[&str]) -> (i32, String, String) {
    let saida = Command::new(env!("CARGO_BIN_EXE_vertcraft-cli"))
        .args(args)
        .output()
        .expect("rodar vertcraft-cli");
    (
        saida.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&saida.stdout).into_owned(),
        String::from_utf8_lossy(&saida.stderr).into_owned(),
    )
}

fn amostra_video(pasta: &Path) -> PathBuf {
    let video = pasta.join("clipe exemplo.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=30:duration=4",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=4",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&video)
        .status()
        .expect("ffmpeg da amostra");
    assert!(status.success());
    video
}

fn duracao(arquivo: &Path) -> f64 {
    let saida = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(arquivo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&saida.stdout)
        .trim()
        .parse()
        .unwrap_or(0.0)
}

#[test]
fn consultas_e_erros_de_contrato() {
    let (codigo, stdout, _) = cli(&["formats", "--kind", "image", "--json"]);
    assert_eq!(codigo, 0);
    assert!(
        stdout.contains("\"tiff\"") && stdout.contains("\"avif\"") && stdout.contains("\"ico\"")
    );

    let (codigo, stdout, _) = cli(&["presets", "--group", "effect", "--json"]);
    assert_eq!(codigo, 0);
    assert!(stdout.contains("psychedelic"));

    let (codigo, stdout, _) = cli(&["check", "--for", "all", "--dry-run", "--json"]);
    assert_eq!(codigo, 0);
    assert!(stdout.contains("\"type\":\"plan\""));

    let (codigo, stdout, _) = cli(&["update", "--check", "--dry-run", "--json"]);
    assert_eq!(codigo, 0);
    assert!(stdout.contains("\"network\":true"));

    // Comando desconhecido: command null, saída 2.
    let (codigo, stdout, _) = cli(&["voar", "--json"]);
    assert_eq!(codigo, 2);
    assert!(stdout.contains("\"command\":null"));
    assert!(stdout.contains("INVALID_ARGUMENT"));

    // Conflito clássico do contrato.
    let (codigo, stdout, _) = cli(&[
        "edit",
        "--input",
        "vale.mov",
        "--to",
        "mp4",
        "--mute",
        "--replace-audio",
        "trilha.wav",
        "--output-dir",
        "saida",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(codigo, 2);
    assert!(stdout.contains("\"code\":\"CONFLICT\""));

    // Flag desconhecida e repetida falham.
    assert_eq!(cli(&["formats", "--kind", "image", "--voo", "--json"]).0, 2);
    assert_eq!(
        cli(&["formats", "--kind", "image", "--kind", "video", "--json"]).0,
        2
    );
}

#[test]
fn dry_run_nao_escreve_e_conversao_real_funciona() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let video = amostra_video(pasta.path());
    let saida_dir = pasta.path().join("saida");
    let (codigo, stdout, _) = cli(&[
        "convert",
        "--input",
        video.to_str().unwrap(),
        "--to",
        "webm",
        "--output-dir",
        saida_dir.to_str().unwrap(),
        "--dry-run",
        "--json",
    ]);
    assert_eq!(codigo, 0, "{stdout}");
    assert!(stdout.contains("\"type\":\"plan\""));
    assert!(!saida_dir.exists(), "dry-run não pode criar a pasta");

    let (codigo, stdout, stderr) = cli(&[
        "convert",
        "--input",
        video.to_str().unwrap(),
        "--to",
        "mp4",
        "--output-dir",
        saida_dir.to_str().unwrap(),
        "--json",
        "--progress",
        "jsonl",
    ]);
    assert_eq!(codigo, 0, "{stdout} {stderr}");
    assert!(stdout.contains("\"type\":\"file\""));
    assert!(stderr.contains("\"event\":\"progress\""));
    assert!(saida_dir.join("clipe exemplo.mp4").is_file());
}

#[test]
fn curva_e_psicodelico_reais() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let video = amostra_video(pasta.path());
    let saida_dir = pasta.path().join("saida");
    // Curva: metade a 2x, metade a 0,5x => ~1s + 4s = 5s previstos.
    let (codigo, stdout, stderr) = cli(&[
        "effect",
        "--input",
        video.to_str().unwrap(),
        "--to",
        "mp4",
        "--curve",
        "0:2,2:2,2.01:0.5,4:0.5",
        "--output-dir",
        saida_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(codigo, 0, "{stdout} {stderr}");
    let dur = duracao(&saida_dir.join("clipe exemplo.mp4"));
    assert!((4.3..5.7).contains(&dur), "duração da curva: {dur}");

    let (codigo, stdout, stderr) = cli(&[
        "effect",
        "--input",
        video.to_str().unwrap(),
        "--to",
        "mp4",
        "--preset",
        "psychedelic",
        "--intensity",
        "70",
        "--output-dir",
        saida_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(codigo, 0, "{stdout} {stderr}");
    assert!(saida_dir.join("clipe exemplo (1).mp4").is_file());
}

#[test]
fn imagem_para_tiff_avif_ico() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let imagem = pasta.path().join("foto exemplo.png");
    assert!(Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=800x600:duration=0.04",
            "-frames:v",
            "1",
        ])
        .arg(&imagem)
        .status()
        .unwrap()
        .success());
    let saida_dir = pasta.path().join("saida");
    for fmt in ["tiff", "avif", "ico"] {
        let (codigo, stdout, stderr) = cli(&[
            "convert",
            "--input",
            imagem.to_str().unwrap(),
            "--to",
            fmt,
            "--output-dir",
            saida_dir.to_str().unwrap(),
            "--json",
        ]);
        assert_eq!(codigo, 0, "{fmt}: {stdout} {stderr}");
        let arquivo = saida_dir.join(format!("foto exemplo.{fmt}"));
        assert!(arquivo.metadata().unwrap().len() > 0, "{fmt} vazio");
    }
    // ICO respeita o teto de 256.
    let saida = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(saida_dir.join("foto exemplo.ico"))
        .output()
        .unwrap();
    let texto = String::from_utf8_lossy(&saida.stdout);
    let largura: u32 = texto.trim().split(',').next().unwrap().parse().unwrap();
    assert!(largura <= 256, "ICO com {largura}px");
}
