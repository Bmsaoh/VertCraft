//! Apoio aos testes da interface, da CLI e do MCP: mídia sintética e um
//! servidor local que conta os bytes que mandou.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Sem os motores no computador, os testes com mídia não rodam.
pub fn tem_motores() -> bool {
    ["ffmpeg", "ffprobe"]
        .iter()
        .all(|m| Command::new(m).arg("-version").output().is_ok())
}

pub fn tem_ytdlp() -> bool {
    Command::new("yt-dlp").arg("--version").output().is_ok()
}

pub fn gerar(args: &[&str], destino: &Path) {
    let ok = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
        .args(args)
        .arg(destino)
        .status()
        .unwrap()
        .success();
    assert!(ok, "{args:?}");
}

/// Ruído com um quadro-chave por segundo: tem peso e corta em qualquer lugar.
pub fn gerar_video(destino: &Path, segundos: u32, kbps: u32) {
    let imagem = format!("testsrc2=s=640x360:r=24:d={segundos},noise=alls=30:allf=t");
    let som = format!("sine=440:d={segundos}");
    let taxa = format!("{kbps}k");
    gerar(
        &[
            "-f",
            "lavfi",
            "-i",
            &imagem,
            "-f",
            "lavfi",
            "-i",
            &som,
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-b:v",
            &taxa,
            "-minrate",
            &taxa,
            "-maxrate",
            &taxa,
            "-bufsize",
            &taxa,
            "-g",
            "24",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ],
        destino,
    );
}

pub fn sobras(pasta: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(pasta)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Modo {
    Pula,
    NaoPula,
    /// Manda aos poucos e não acaba.
    Lento,
}

pub struct Servidor {
    pub url: String,
    pub enviados: Arc<AtomicU64>,
    /// Conexões ainda recebendo dados.
    pub abertas: Arc<AtomicU64>,
    fim: Arc<AtomicBool>,
}

impl Drop for Servidor {
    fn drop(&mut self) {
        self.fim.store(true, Ordering::Relaxed);
    }
}

pub fn servir(dados: Vec<u8>, modo: Modo) -> Servidor {
    let porta = TcpListener::bind("127.0.0.1:0").unwrap();
    porta.set_nonblocking(true).unwrap();
    let s = Servidor {
        url: format!("http://{}/paisagem.mp4", porta.local_addr().unwrap()),
        enviados: Arc::default(),
        abertas: Arc::default(),
        fim: Arc::default(),
    };
    let (enviados, abertas, fim) = (s.enviados.clone(), s.abertas.clone(), s.fim.clone());
    let dados = Arc::new(dados);
    std::thread::spawn(move || {
        while !fim.load(Ordering::Relaxed) {
            let Ok((mut con, _)) = porta.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            let (dados, enviados) = (dados.clone(), enviados.clone());
            let (abertas, fim) = (abertas.clone(), fim.clone());
            std::thread::spawn(move || {
                let _ = con.set_nonblocking(false);
                let _ = con.set_read_timeout(Some(Duration::from_secs(5)));
                let mut pedido = [0u8; 8192];
                let n = con.read(&mut pedido).unwrap_or(0);
                let texto = String::from_utf8_lossy(&pedido[..n]).to_lowercase();
                let total = dados.len();
                let (mut ini, mut ate, mut parcial) = (0, total, false);
                let faixa = texto.lines().find_map(|l| l.strip_prefix("range: bytes="));
                if let (Some(f), Modo::Pula) = (faixa, modo) {
                    let (a, b) = f.trim().split_once('-').unwrap();
                    ini = a.parse().unwrap_or(0).min(total);
                    ate = b.parse::<usize>().map_or(total, |b| (b + 1).min(total));
                    parcial = true;
                }
                let tamanho = if modo == Modo::Lento {
                    90_000_000
                } else {
                    ate - ini
                };
                let estado = if parcial {
                    "206 Partial Content"
                } else {
                    "200 OK"
                };
                let mut cab = format!("HTTP/1.1 {estado}\r\nContent-Type: video/mp4\r\nContent-Length: {tamanho}\r\nConnection: close\r\n");
                if parcial {
                    cab += &format!("Content-Range: bytes {ini}-{}/{total}\r\n", ate.max(1) - 1);
                }
                let _ = con.write_all(format!("{cab}\r\n").as_bytes());
                if texto.starts_with("head") {
                    return;
                }
                abertas.fetch_add(1, Ordering::Relaxed);
                if modo == Modo::Lento {
                    while !fim.load(Ordering::Relaxed) && con.write_all(&[0; 2000]).is_ok() {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                } else {
                    for parte in dados[ini..ate].chunks(16_384) {
                        if con.write_all(parte).is_err() {
                            break;
                        }
                        enviados.fetch_add(parte.len() as u64, Ordering::Relaxed);
                    }
                }
                abertas.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    s
}
