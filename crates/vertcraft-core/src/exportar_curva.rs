//! Exportação da curva de velocidade em MP4.
//!
//! O vídeo recebe o mapa de tempo como expressão do `setpts`; o som passa
//! pelo mesmo `Esticador` da prévia e entra no ffmpeg por pipe. Os dois
//! saem do mesmo `MapaTempo`, então não há deriva entre imagem e som.

use crate::curva::Curva;
use crate::esticador::{Esticador, TAXA};
use crate::{sem_console, Destino, EditOptions, Streams};
use std::ffi::OsString;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};

/// Taxa de quadros de saída quando a origem não informa a sua.
const FPS_PADRAO: (u32, u32) = (30, 1);

/// Janela da origem que vai para o arquivo, em segundos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Janela {
    pub inicio: f64,
    pub fim: f64,
}

/// O som original acelerado entra no arquivo final?
pub(crate) fn usa_som_original(edit: &EditOptions, origem: &Streams) -> bool {
    origem.tem_audio && !edit.mute && (edit.replace_audio.is_none() || edit.keep_original_quiet)
}

/// Argumentos do ffmpeg que decodifica o áudio da origem em PCM. Buracos
/// e atrasos da faixa viram silêncio, para o relógio ser o do vídeo.
pub fn args_pcm(input: &Path, inicio: f64, segundos: Option<f64>) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-hide_banner", "-nostdin", "-v", "error", "-ss"]
        .map(OsString::from)
        .to_vec();
    args.push(format!("{inicio:.6}").into());
    if let Some(s) = segundos {
        args.push("-t".into());
        args.push(format!("{s:.6}").into());
    }
    args.push("-i".into());
    args.push(input.as_os_str().into());
    let taxa = TAXA.to_string();
    let filtro = format!("aresample={TAXA}:async=1:first_pts=0");
    for i in ["-map", "0:a:0", "-af", &filtro, "-ac", "2", "-ar", &taxa] {
        args.push(i.into());
    }
    for i in ["-f", "s16le", "pipe:1"] {
        args.push(i.into());
    }
    args
}

/// Argumentos do ffmpeg que aplica a curva. O som original, quando usado,
/// chega pronto pela entrada padrão.
pub(crate) fn args_da_curva(
    input: &Path,
    destino: Destino,
    curva: &Curva,
    edit: &EditOptions,
    origem: &Streams,
    janela: Janela,
) -> Vec<OsString> {
    let Janela { inicio, fim } = janela;
    let mapa = curva.mapa();
    let total = mapa.saida_em(fim) - mapa.saida_em(inicio);
    let (num, den) = origem.fps.unwrap_or(FPS_PADRAO);
    let imagem = destino != (Destino::Cano { so_som: true });
    let mut grafo = Vec::new();
    if imagem {
        grafo.push(format!(
            "[0:v:0]settb=AVTB,setpts='({})/TB',fps={num}/{den}:start_time=0,\
             tpad=stop_mode=clone:stop_duration=1,\
             scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p[vout]",
            mapa.expressao_ffmpeg(inicio, fim)
        ));
    }
    let original = usa_som_original(edit, origem);
    let trilha = edit.replace_audio.as_ref().filter(|_| !edit.mute);

    let mut args: Vec<OsString> = Vec::new();
    let mut por = |itens: &[&str]| args.extend(itens.iter().map(OsString::from));
    por(&["-hide_banner", "-nostdin", "-y", "-ss"]);
    por(&[
        &format!("{inicio:.6}"),
        "-t",
        &format!("{:.6}", fim - inicio),
    ]);
    por(&["-i"]);
    args.push(input.as_os_str().into());
    let mut entradas = 1;
    let mut som = None;
    if original {
        for i in ["-f", "s16le", "-ar", "48000", "-ac", "2", "-i", "pipe:0"] {
            args.push(i.into());
        }
        som = Some(format!("{entradas}:a"));
        entradas += 1;
    }
    if let Some(trilha) = trilha {
        args.extend(crate::args_trilha(trilha, edit.audio_offset_secs));
        let filtro = crate::filtro_trilha(edit);
        if original {
            grafo.push(format!(
                "[1:a]volume=0.15[orig];[{entradas}:a]{filtro}[nova];\
                 [orig][nova]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[aout]"
            ));
        } else {
            grafo.push(format!("[{entradas}:a]{filtro},apad[aout]"));
        }
        som = Some("[aout]".into());
    }
    let mut por = |itens: &[&str]| args.extend(itens.iter().map(OsString::from));
    if !grafo.is_empty() {
        por(&["-filter_complex", &grafo.join(";")]);
    }
    if imagem {
        por(&["-map", "[vout]"]);
    }
    match &som {
        Some(som) => {
            por(&["-map", som]);
            if matches!(destino, Destino::Arquivo(_)) {
                por(&crate::AAC);
                por(&["-b:a", "192k"]);
            }
        }
        None => por(&["-an"]),
    }
    por(&["-t", &format!("{total:.6}")]);
    let codecs = [
        "-c:v",
        "libx264",
        "-preset",
        "medium",
        "-crf",
        "20",
        "-movflags",
        "+faststart",
    ];
    destino.fechar(&mut args, &codecs, edit.strip_metadata);
    args
}

/// Quem escreve o som acelerado na entrada do ffmpeg de saída.
pub(crate) fn alimentador(
    ffmpeg: &Path,
    input: &Path,
    curva: &Curva,
    janela: Janela,
) -> impl FnOnce(ChildStdin) + Send + 'static {
    let (ffmpeg, input): (PathBuf, PathBuf) = (ffmpeg.into(), input.into());
    let curva = curva.clone();
    move |destino| {
        // Erro de escrita quer dizer que o ffmpeg de saída terminou ou
        // foi cancelado; o resultado da tarefa vem do processo dele.
        let _ = escrever_som(&ffmpeg, &input, &curva, janela, destino);
    }
}

fn escrever_som(
    ffmpeg: &Path,
    input: &Path,
    curva: &Curva,
    janela: Janela,
    destino: ChildStdin,
) -> std::io::Result<()> {
    let mapa = curva.mapa();
    let total = mapa.saida_em(janela.fim) - mapa.saida_em(janela.inicio);
    let mut faltam = (total * TAXA as f64).ceil() as usize;
    let mut destino = BufWriter::with_capacity(1 << 16, destino);
    let mut comando = Command::new(ffmpeg);
    sem_console(&mut comando);
    let mut filho = comando
        .args(args_pcm(
            input,
            janela.inicio,
            Some(janela.fim - janela.inicio),
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut fonte = filho.stdout.take().expect("stdout em pipe");
    let mut esticador = Esticador::novo(janela.inicio, Some(curva));
    let mut buf = vec![0u8; 1 << 16];
    let mut resto = 0;
    let resultado = loop {
        while faltam > 0 {
            let Some(bloco) = esticador.gerar() else {
                break;
            };
            let n = (bloco.pcm.len() / 2).min(faltam);
            faltam -= n;
            let bytes: Vec<u8> = bloco.pcm[..n * 2]
                .iter()
                .flat_map(|a| a.to_le_bytes())
                .collect();
            if destino.write_all(&bytes).is_err() {
                faltam = 0;
            }
        }
        if faltam == 0 {
            break destino.flush();
        }
        match fonte.read(&mut buf[resto..]) {
            Ok(0) | Err(_) => esticador.encerrar(),
            Ok(n) => resto = alimentar_bytes(&mut esticador, &mut buf, resto + n),
        }
    };
    let _ = filho.kill();
    let _ = filho.wait();
    resultado
}

/// Entrega ao esticador os quadros completos de `buf[..cheio]` e devolve
/// quantos bytes sobraram (movidos para o começo).
pub(crate) fn alimentar_bytes(esticador: &mut Esticador, buf: &mut [u8], cheio: usize) -> usize {
    let inteiros = cheio / 4 * 4;
    let amostras: Vec<i16> = buf[..inteiros]
        .chunks_exact(2)
        .map(|p| i16::from_le_bytes([p[0], p[1]]))
        .collect();
    esticador.alimentar(&amostras);
    buf.copy_within(inteiros..cheio, 0);
    cheio - inteiros
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::curva::PontoCurva;
    use crate::{edit_video, find_tool, probe_streams, JobOutcome};
    use std::sync::Arc;

    fn curva(pontos: &[(f64, f64)], pitch_acompanha: bool) -> Curva {
        Curva {
            pontos: pontos
                .iter()
                .map(|&(tempo, velocidade)| PontoCurva { tempo, velocidade })
                .collect(),
            pitch_acompanha,
        }
    }

    /// Clarão e bipe juntos no começo de cada segundo; `extra` permite
    /// variar tamanho e formato.
    pub(crate) fn clipe(pasta: &Path, tamanho: &str) -> Option<PathBuf> {
        let ffmpeg = find_tool("ffmpeg")?;
        let video = pasta.join("clarão & bipe 'teste'.mkv");
        let imagem = format!(
            "color=c=0x101010:s={tamanho}:r=30:d=8,\
             drawbox=c=white:t=fill:enable='lt(mod(t,1),0.1)'"
        );
        let som = "aevalsrc='0.7*sin(2*PI*1000*t)*lt(mod(t,1),0.1)':s=44100:d=8";
        let ok = Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &imagem])
            .args(["-f", "lavfi", "-i", som, "-c:v", "libx264", "-preset"])
            .args(["ultrafast", "-pix_fmt", "yuv444p", "-c:a", "pcm_s16le"])
            .arg(&video)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        Some(video)
    }

    fn ler(args: &[&str], video: &Path) -> Vec<u8> {
        let mut comando = Command::new(find_tool("ffmpeg").unwrap());
        comando.args(["-v", "error", "-i"]).arg(video).args(args);
        comando.output().unwrap().stdout
    }

    /// Instantes em que começa cada bipe do arquivo.
    pub(crate) fn bipes(video: &Path) -> Vec<f64> {
        let pcm = ler(
            &["-f", "s16le", "-ac", "1", "-ar", "48000", "pipe:1"],
            video,
        );
        let mut achados = Vec::new();
        let mut quieto = 48_000;
        for (i, p) in pcm.chunks_exact(2).enumerate() {
            if i16::from_le_bytes([p[0], p[1]]).unsigned_abs() > 5000 {
                if quieto > 1500 {
                    achados.push(i as f64 / 48_000.0);
                }
                quieto = 0;
            } else {
                quieto += 1;
            }
        }
        achados
    }

    /// Instantes em que começa cada clarão do arquivo.
    pub(crate) fn claroes(video: &Path, fps: f64) -> Vec<f64> {
        let filtro = "scale=1:1,format=gray";
        let brilho = ler(&["-vf", filtro, "-f", "rawvideo", "pipe:1"], video);
        let mut antes = 0;
        let mut achados = Vec::new();
        for (i, b) in brilho.iter().enumerate() {
            if *b > 128 && antes <= 128 {
                achados.push(i as f64 / fps);
            }
            antes = *b;
        }
        achados
    }

    fn exportar(video: &Path, saida: &Path, edit: &EditOptions) {
        let ffmpeg = find_tool("ffmpeg").unwrap();
        let mut progresso = 0.0;
        let fim = edit_video(&ffmpeg, video, saida, edit, &Arc::default(), |p| {
            progresso = p;
        });
        assert_eq!(fim, JobOutcome::Done);
        assert_eq!(progresso, 1.0);
    }

    /// O teste que decide: no arquivo exportado, imagem, som e mapa (o
    /// mesmo da prévia) apontam o mesmo instante para cada evento.
    #[test]
    fn arquivo_exportado_bate_com_o_mapa_da_previa() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "320x240") else {
            return;
        };
        for pitch in [false, true] {
            let curva = curva(&[(0.0, 1.0), (3.0, 3.0), (5.0, 0.4), (8.0, 1.5)], pitch);
            let edit = EditOptions {
                trim_start: Some(0.5),
                trim_end: Some(7.6),
                curva: Some(curva.clone()),
                ..Default::default()
            };
            let saida = pasta.path().join(format!("saída {pitch}.mp4"));
            exportar(&video, &saida, &edit);
            let mapa = curva.mapa();
            let previsto: Vec<f64> = (1..8)
                .map(|s| mapa.saida_em(s as f64) - mapa.saida_em(0.5))
                .collect();
            let (b, c) = (bipes(&saida), claroes(&saida, 30.0));
            assert_eq!((b.len(), c.len()), (7, 7), "bipes {b:?} clarões {c:?}");
            for ((p, b), c) in previsto.iter().zip(&b).zip(&c) {
                assert!((b - p).abs() < 0.034, "bipe {b:.3}, previsto {p:.3}");
                assert!((c - p).abs() < 0.034, "clarão {c:.3}, previsto {p:.3}");
            }
            let total = mapa.saida_em(7.6) - mapa.saida_em(0.5);
            let dura = probe_streams(&saida).unwrap().duracao.unwrap();
            assert!((dura - total).abs() < 0.05, "{dura:.3} x {total:.3}");
        }
    }

    #[test]
    fn dimensao_impar_mudo_e_trilha_nova() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "321x241") else {
            return;
        };
        let base = EditOptions {
            curva: Some(curva(&[(0.0, 2.0), (8.0, 2.0)], false)),
            ..Default::default()
        };
        let mudo = pasta.path().join("mudo.mp4");
        exportar(
            &video,
            &mudo,
            &EditOptions {
                mute: true,
                ..base.clone()
            },
        );
        let s = probe_streams(&mudo).unwrap();
        assert_eq!((s.largura, s.altura, s.tem_audio), (320, 240, false));
        // A trilha nova toca no tempo de saída, sem ser acelerada.
        for original in [false, true] {
            let saida = pasta.path().join(format!("trilha {original}.mp4"));
            let edit = EditOptions {
                replace_audio: Some(video.clone()),
                audio_volume: 1.0,
                keep_original_quiet: original,
                ..base.clone()
            };
            exportar(&video, &saida, &edit);
            let b = bipes(&saida);
            assert_eq!(b.len(), 4, "{b:?}");
            for (s, b) in b.iter().enumerate() {
                assert!((b - s as f64).abs() < 0.034, "{b:.3}");
            }
        }
    }

    #[test]
    fn curva_com_pontos_demais_ainda_exporta() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "160x120") else {
            return;
        };
        let pontos: Vec<(f64, f64)> = (0..=400)
            .map(|i| (i as f64 / 50.0, if i % 40 < 20 { 0.8 } else { 1.6 }))
            .collect();
        let saida = pasta.path().join("muitos.mp4");
        let edit = EditOptions {
            curva: Some(curva(&pontos, true)),
            ..Default::default()
        };
        exportar(&video, &saida, &edit);
        assert_eq!(bipes(&saida).len(), 8);
    }

    #[test]
    fn cancelar_para_os_processos_e_apaga_o_parcial() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "1280x720") else {
            return;
        };
        let cancelar = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let saida = pasta.path().join("cancelado.mp4");
        let edit = EditOptions {
            curva: Some(curva(&[(0.0, 0.25), (8.0, 0.25)], false)),
            ..Default::default()
        };
        let gatilho = Arc::clone(&cancelar);
        // Cancela com o ffmpeg já trabalhando. Se ele não parasse, o
        // progresso seguiria até o fim.
        let mut progresso = 0.0f32;
        let ffmpeg = find_tool("ffmpeg").unwrap();
        let fim = edit_video(&ffmpeg, &video, &saida, &edit, &cancelar, |p| {
            progresso = progresso.max(p);
            if p > 0.0 {
                gatilho.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        });
        assert_eq!(fim, JobOutcome::Cancelled);
        assert!(progresso > 0.0 && progresso < 0.9, "parou em {progresso}");
        assert!(!saida.exists());
    }
}
