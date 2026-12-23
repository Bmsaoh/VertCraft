//! Passos que a fila da interface, a CLI e o MCP dividem. Mora aqui tudo
//! que faria a mesma receita dar resultados diferentes em cada porta.

use crate::trecho::{ytdlp_args_trecho, Trecho};
use crate::*;
use std::sync::Mutex;

/// MP4 que já cabe no limite, sem mais nada a mudar: refazer só gastaria
/// tempo e qualidade.
pub fn basta_copiar(entrada: &Path, formato: &str, opcoes: &ConvertOptions) -> bool {
    let limpa = ConvertOptions {
        quality: opcoes.quality,
        target_size_mb: opcoes.target_size_mb,
        ..Default::default()
    };
    let ext = entrada.extension().unwrap_or_default();
    formato == "mp4"
        && ext.eq_ignore_ascii_case("mp4")
        && *opcoes == limpa
        && opcoes
            .target_size_mb
            .is_some_and(|mb| std::fs::metadata(entrada).is_ok_and(|m| m.len() as f64 <= mb * 1e6))
}

/// Avisa antes, em vez de trabalhar meia hora e passar do limite. Vale a
/// duração do vídeo já editado: cortar ou acelerar ajuda a caber.
pub fn conferir_alvo(
    entrada: &Path,
    formato: &str,
    edicao: Option<&EditOptions>,
    opcoes: &ConvertOptions,
) -> Result<(), String> {
    let Some(mb) = opcoes.target_size_mb else {
        return Ok(());
    };
    if detect_kind(entrada) != MediaKind::Video
        || !matches!(formato, "mp4" | "mkv" | "mov" | "webm")
    {
        return Ok(());
    }
    let dur = match edicao {
        Some(edicao) => Preparada::nova(entrada, edicao)?.duracao,
        None => probe_duration(entrada),
    };
    let dur = dur.unwrap_or(0.) / opcoes.speed.clamp(0.25, 4.);
    if alvo_viavel(mb, dur) {
        return Ok(());
    }
    Err(format!(
        "Este vídeo dura {:.0} min e não cabe em {mb:.0} MB com imagem que dê para assistir.\n\nCorte um trecho antes ou use um limite maior.",
        dur / 60.
    ))
}

/// Converte, ou só copia quando a origem já atende ao pedido.
pub fn converter<F: FnMut(f32)>(
    ffmpeg: &Path,
    entrada: &Path,
    saida: &Path,
    opcoes: ConvertOptions,
    cancel: &Arc<AtomicBool>,
    on_progress: F,
) -> JobOutcome {
    let formato = saida.extension().unwrap_or_default().to_string_lossy();
    if basta_copiar(entrada, &formato, &opcoes) {
        return match std::fs::copy(entrada, saida) {
            Ok(_) => JobOutcome::Done,
            Err(e) => JobOutcome::Failed(e.to_string()),
        };
    }
    convert_file_with_options(ffmpeg, entrada, saida, opcoes, cancel, on_progress)
}

/// Opções que mudam mesmo um arquivo deste tipo neste formato. O que
/// ficou marcado nas telas mas não se aplica volta ao padrão.
pub fn que_valem(tipo: MediaKind, formato: &str, opcoes: &ConvertOptions) -> ConvertOptions {
    let padrao = ConvertOptions::default();
    let o = *opcoes;
    let mut vale = ConvertOptions {
        quality: o.quality,
        strip_metadata: o.strip_metadata,
        shitpost: o.shitpost,
        ..padrao
    };
    let so_som = matches!(formato, "mp3" | "m4a" | "wav" | "flac" | "ogg");
    let gif = formato == "gif";
    let video = tipo == MediaKind::Video;
    if tipo != MediaKind::Image {
        vale.speed = o.speed;
        vale.reverse = o.reverse;
        vale.psychedelic = o.psychedelic;
        if o.psychedelic {
            vale.psychedelic_intensity = o.psychedelic_intensity;
        }
        if !gif {
            vale.pitch_semitones = o.pitch_semitones;
            vale.audio_filter = o.audio_filter;
            vale.loudnorm = o.loudnorm;
            vale.audio_bitrate_kbps = o.audio_bitrate_kbps;
        }
    }
    if !so_som {
        vale.rotate_degrees = o.rotate_degrees;
        vale.flip_horizontal = o.flip_horizontal;
        vale.flip_vertical = o.flip_vertical;
        vale.denoise = o.denoise;
        vale.sharpen = o.sharpen;
        vale.worsen = o.worsen;
        if video {
            vale.cores_girando = o.cores_girando;
            vale.fps = o.fps;
        } else {
            vale.image_width = o.image_width;
        }
        if video && gif {
            vale.gif_width = o.gif_width;
        } else if video {
            vale.social = o.social;
            vale.target_size_mb = o.target_size_mb;
        }
        // GIF e formato social têm tamanho próprio.
        if !(video && (gif || o.social != SocialPreset::None)) {
            vale.upscale_height = o.upscale_height;
            if video {
                vale.video_height = o.video_height;
            }
        }
    }
    vale
}

/// A edição sozinha já dá o arquivo pedido: segue pelo caminho curto, que
/// no corte rápido nem refaz a imagem.
fn basta_editar(
    entrada: &Path,
    formato: &str,
    edicao: &EditOptions,
    opcoes: &ConvertOptions,
) -> bool {
    let refaz = edicao.curva.is_some() || edicao.precise || edicao.replace_audio.is_some();
    let limpa = ConvertOptions {
        quality: opcoes.quality,
        strip_metadata: opcoes.strip_metadata,
        ..Default::default()
    };
    let ext = entrada.extension().unwrap_or_default();
    que_valem(MediaKind::Video, formato, opcoes) == limpa
        && (formato == "mp4" || (!refaz && ext.eq_ignore_ascii_case(formato)))
        && (!refaz || opcoes.quality == Quality::default())
}

/// Edita e converte de uma vez: corte, curva e som trocado, depois os
/// efeitos, o limite de tamanho e o formato.
pub fn exportar<F: FnMut(f32)>(
    ffmpeg: &Path,
    entrada: &Path,
    saida: &Path,
    edicao: Option<&EditOptions>,
    opcoes: ConvertOptions,
    cancel: &Arc<AtomicBool>,
    on_progress: F,
) -> JobOutcome {
    let Some(edicao) = edicao.filter(|e| e.is_active()) else {
        return converter(ffmpeg, entrada, saida, opcoes, cancel, on_progress);
    };
    let formato = saida.extension().unwrap_or_default().to_string_lossy();
    if basta_editar(entrada, &formato, edicao, &opcoes) {
        let edicao = EditOptions {
            strip_metadata: opcoes.strip_metadata,
            ..edicao.clone()
        };
        return edit_video(ffmpeg, entrada, saida, &edicao, cancel, on_progress);
    }
    editar_e_converter(ffmpeg, entrada, saida, edicao, opcoes, cancel, on_progress)
}

/// Dois ffmpeg em fila: o primeiro edita e entrega imagem e som crus, o
/// segundo converte. Sem arquivo no meio e sem comprimir duas vezes.
fn editar_e_converter<F: FnMut(f32)>(
    ffmpeg: &Path,
    entrada: &Path,
    saida: &Path,
    edicao: &EditOptions,
    mut opcoes: ConvertOptions,
    cancel: &Arc<AtomicBool>,
    on_progress: F,
) -> JobOutcome {
    if let Some(Err(e)) = saida.parent().map(std::fs::create_dir_all) {
        return JobOutcome::Failed(format!("Não foi possível criar a pasta de saída: {e}"));
    }
    let edicao = match Preparada::nova(entrada, edicao) {
        Ok(edicao) => edicao,
        Err(e) => return JobOutcome::Failed(e),
    };
    let so_som = detect_kind(saida) == MediaKind::Audio;
    if so_som && !edicao.tem_som() {
        return JobOutcome::Failed(
            "O vídeo editado não tem som. Escolha um formato de vídeo ou deixe o áudio na edição."
                .into(),
        );
    }
    opcoes.duration_secs = edicao.duracao;
    let final_secs = edicao.duracao.map(|d| d / opcoes.speed.clamp(0.25, 4.0));
    if let Some(secs) = final_secs {
        // O tamanho da origem não diz nada sobre o vídeo editado. O alvo
        // vira teto: um corte curto não incha para enchê-lo.
        encaixar_no_alvo(&mut opcoes, MediaKind::Video, true, saida, secs);
    }
    let mut fonte: Vec<OsString> = vec!["-f".into(), "nut".into()];
    if !so_som {
        // O vídeo cru não carrega as etiquetas de cor.
        for (opcao, valor) in &edicao.origem.cor {
            fonte.extend([(*opcao).into(), valor.into()]);
        }
    }
    fonte.extend(["-i".into(), "pipe:0".into()]);
    let args = args_de_conversao(&fonte, MediaKind::Video, saida, opcoes);
    let (args_edicao, som) = edicao.comando(ffmpeg, entrada, Destino::Cano { so_som });

    let etapa = {
        let (cancel, ffmpeg) = (cancel.clone(), ffmpeg.to_path_buf());
        move |cano| etapa_da_edicao(&ffmpeg, &args_edicao, som, cano, &cancel)
    };
    converter_do_cano(ffmpeg, &args, saida, final_secs, etapa, cancel, on_progress)
}

/// Converte o que `etapa` escreve no cano. Se ela para no meio, a
/// conversão só vê o vídeo acabar antes e termina sem reclamar: por isso
/// o resultado das duas pontas é conferido.
fn converter_do_cano<F: FnMut(f32)>(
    ffmpeg: &Path,
    args: &[OsString],
    saida: &Path,
    final_secs: Option<f64>,
    etapa: impl FnOnce(ChildStdin) -> Result<(), String> + Send + 'static,
    cancel: &Arc<AtomicBool>,
    mut on_progress: F,
) -> JobOutcome {
    let falha = Arc::new(Mutex::new(None));
    let guardar = {
        let falha = falha.clone();
        move |cano: ChildStdin| {
            let erro = etapa(cano).err();
            *falha.lock().unwrap_or_else(|e| e.into_inner()) = erro;
        }
    };
    on_progress(0.0);
    let resultado = rodar_alimentando(ffmpeg, args, cancel, Some(guardar), |linha| {
        if let (Some(secs), Some(total)) = (parse_ffmpeg_progress_line(linha), final_secs) {
            on_progress((secs / total).clamp(0.0, 0.99) as f32);
        }
    });
    let falha = falha.lock().unwrap_or_else(|e| e.into_inner()).take();
    let resultado = match (resultado, falha) {
        (JobOutcome::Done, Some(erro)) => JobOutcome::Failed(erro),
        // Quando é a conversão que cai, a edição só reclama do cano fechado.
        (JobOutcome::Failed(fim), Some(erro)) if erro.contains("Error muxing a packet") => {
            JobOutcome::Failed(fim)
        }
        (JobOutcome::Failed(fim), Some(erro)) => JobOutcome::Failed(format!("{erro}\n{fim}")),
        (outro, _) => outro,
    };
    if resultado == JobOutcome::Done {
        on_progress(1.0);
    } else {
        remover_parcial(saida);
    }
    resultado
}

/// Roda o ffmpeg da edição com a saída ligada direto na entrada do outro.
fn etapa_da_edicao(
    ffmpeg: &Path,
    args: &[OsString],
    som: Option<Alimentador>,
    cano: ChildStdin,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut filho = {
        // O `Command` segura a ponta do cano: enquanto existir, o outro
        // ffmpeg nunca vê o fim do vídeo.
        let mut comando = Command::new(ffmpeg);
        sem_console(&mut comando);
        comando
            .args(args)
            .stdin(if som.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::from(cano))
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Não foi possível iniciar a edição: {e}"))?
    };
    let som = som
        .zip(filho.stdin.take())
        .map(|(som, entrada)| std::thread::spawn(move || som(entrada)));
    let avisos = filho.stderr.take().map(|erros| {
        std::thread::spawn(move || {
            let mut fim: Vec<String> = Vec::new();
            for linha in BufReader::new(erros).lines().map_while(Result::ok) {
                fim.push(linha);
                if fim.len() > 6 {
                    fim.remove(0);
                }
            }
            fim.join("\n")
        })
    });
    let status = loop {
        match filho.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if cancel.load(Ordering::Relaxed) => {
                let _ = filho.kill();
                break filho.wait();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => {
                let _ = filho.kill();
                let _ = filho.wait();
                break Err(e);
            }
        }
    };
    let avisos = avisos.and_then(|a| a.join().ok()).unwrap_or_default();
    if let Some(som) = som {
        let _ = som.join();
    }
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) if avisos.trim().is_empty() => {
            Err(format!("A edição do vídeo parou no meio ({status})."))
        }
        Ok(_) => Err(avisos),
        Err(e) => Err(format!("Erro ao aguardar a edição: {e}")),
    }
}

/// Baixa um link, inteiro ou só um trecho, para `pasta`.
#[allow(clippy::too_many_arguments)]
pub fn baixar<F: FnMut(f32)>(
    ytdlp: &Path,
    ffmpeg: Option<&Path>,
    url: &str,
    pasta: &Path,
    so_audio: bool,
    trecho: Option<Trecho>,
    cancel: &Arc<AtomicBool>,
    mut on_progress: F,
) -> JobOutcome {
    if let Err(e) = std::fs::create_dir_all(pasta) {
        return JobOutcome::Failed(format!("Não foi possível criar a pasta de saída: {e}"));
    }
    let args = match trecho {
        Some(t) => ytdlp_args_trecho(url, pasta, so_audio, ffmpeg, t),
        None => ytdlp_args(url, pasta, so_audio, ffmpeg),
    };
    on_progress(0.0);
    let resultado = run_with_progress(ytdlp, &args, cancel, |linha| {
        let avanco = match trecho {
            Some(t) => t.progresso(linha),
            None => parse_ytdlp_percent(linha).map(|p| (p / 100.0).clamp(0.0, 0.99)),
        };
        if let Some(p) = avanco {
            on_progress(p);
        }
    });
    if resultado == JobOutcome::Done {
        on_progress(1.0);
    }
    resultado
}

#[cfg(test)]
mod testes_junto {
    use super::*;
    use crate::curva::PontoCurva;
    use crate::exportar_curva::tests::{bipes, claroes, clipe};
    use crate::{find_tool, Curva};

    fn curva(pontos: &[(f64, f64)]) -> Curva {
        Curva {
            pontos: pontos
                .iter()
                .map(|&(tempo, velocidade)| PontoCurva { tempo, velocidade })
                .collect(),
            pitch_acompanha: true,
        }
    }

    fn rodar(
        entrada: &Path,
        saida: &Path,
        edicao: &EditOptions,
        opcoes: ConvertOptions,
    ) -> JobOutcome {
        let ffmpeg = find_tool("ffmpeg").unwrap();
        let mut progresso = 0.0;
        let fim = exportar(
            &ffmpeg,
            entrada,
            saida,
            Some(edicao),
            opcoes,
            &Arc::default(),
            |p| progresso = p,
        );
        assert!(fim != JobOutcome::Done || progresso == 1.0);
        fim
    }

    fn gerar(args: &[&str], destino: &Path) {
        let ok = Command::new(find_tool("ffmpeg").unwrap())
            .args(["-v", "error", "-y"])
            .args(args)
            .arg(destino)
            .status()
            .unwrap()
            .success();
        assert!(ok);
    }

    /// Imagem e som continuam no mesmo instante depois da curva, do corte
    /// e da velocidade da fila, tudo numa exportação só.
    #[test]
    fn curva_corte_e_efeitos_saem_sincronizados() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "320x240") else {
            return;
        };
        let curva = curva(&[(0.0, 1.0), (3.0, 2.0), (5.0, 0.5), (8.0, 1.5)]);
        let mapa = curva.mapa();
        let edicao = EditOptions {
            trim_start: Some(0.5),
            trim_end: Some(7.6),
            curva: Some(curva.clone()),
            ..Default::default()
        };
        // Com velocidade na fila, o clarão passa por duas grades de
        // quadros (a da curva e a da velocidade): até dois quadros de
        // folga a 30 fps. Sem a grade explícita depois do setpts, o
        // vsync do ffmpeg somava outro atraso, maior no motor do Ubuntu.
        for (formato, speed, folga) in [("mp4", 1.0, 0.034), ("mkv", 1.25, 0.067)] {
            let saida = pasta.path().join("junto").with_extension(formato);
            let opcoes = ConvertOptions {
                speed,
                rotate_degrees: 90,
                ..Default::default()
            };
            assert_eq!(rodar(&video, &saida, &edicao, opcoes), JobOutcome::Done);
            let s = probe_streams(&saida).unwrap();
            assert_eq!((s.largura, s.altura), (240, 320), "o giro entrou");
            let (b, c) = (bipes(&saida), claroes(&saida, 30.0));
            assert_eq!((b.len(), c.len()), (7, 7), "bipes {b:?} clarões {c:?}");
            for (n, (b, c)) in b.iter().zip(&c).enumerate() {
                let p = (mapa.saida_em(n as f64 + 1.0) - mapa.saida_em(0.5)) / speed;
                assert!((b - p).abs() < folga, "bipe {b:.3}, previsto {p:.3}");
                assert!((c - p).abs() < folga, "clarão {c:.3}, previsto {p:.3}");
            }
            let total = (mapa.saida_em(7.6) - mapa.saida_em(0.5)) / speed;
            assert!((s.duracao.unwrap() - total).abs() < 0.08);
        }
    }

    /// O pedido que deu origem a isto: gráfico, SHITPOST, psicodélico e
    /// limite de tamanho juntos, em qualquer formato.
    #[test]
    fn todo_formato_aceita_curva_com_efeitos_e_limite() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "320x240") else {
            return;
        };
        let edicao = EditOptions {
            curva: Some(curva(&[(0.0, 2.0), (8.0, 2.0)])),
            ..Default::default()
        };
        let opcoes = ConvertOptions {
            shitpost: 100,
            psychedelic: true,
            target_size_mb: Some(1.0),
            ..Default::default()
        };
        for formato in ["mp4", "mov", "webm", "gif", "mp3", "flac"] {
            let saida = pasta.path().join("tudo").with_extension(formato);
            assert_eq!(
                rodar(&video, &saida, &edicao, opcoes),
                JobOutcome::Done,
                "{formato}"
            );
            let s = probe_streams(&saida).unwrap();
            let duracao = s.duracao.unwrap();
            assert!((duracao - 4.0).abs() < 0.2, "{formato}: {duracao}");
            assert_eq!(s.tem_audio, formato != "gif", "{formato}");
            assert_eq!(s.tem_video, detect_kind(&saida) != MediaKind::Audio);
            if matches!(formato, "mp4" | "mov" | "webm") {
                assert_eq!(s.largura, 140, "SHITPOST reduz a imagem");
            }
        }
    }

    #[test]
    fn limite_de_tamanho_vale_para_o_video_editado() {
        let pasta = tempfile::tempdir().unwrap();
        if find_tool("ffmpeg").is_none() {
            return;
        }
        let video = pasta.path().join("cheio.mp4");
        let ruido = "testsrc2=s=640x360:r=30:d=5,noise=alls=40:allf=t";
        gerar(
            &["-f", "lavfi", "-i", ruido, "-preset", "ultrafast"],
            &video,
        );
        // Câmera lenta: 5 s viram 10 s, sem som na origem.
        let edicao = EditOptions {
            curva: Some(curva(&[(0.0, 0.5), (5.0, 0.5)])),
            ..Default::default()
        };
        let opcoes = ConvertOptions {
            target_size_mb: Some(1.0),
            ..Default::default()
        };
        conferir_alvo(&video, "mp4", Some(&edicao), &opcoes).unwrap();
        let saida = pasta.path().join("cabe.mp4");
        assert_eq!(rodar(&video, &saida, &edicao, opcoes), JobOutcome::Done);
        let bytes = saida.metadata().unwrap().len();
        assert!(bytes <= 1_000_000, "{bytes}");
        let s = probe_streams(&saida).unwrap();
        assert!((s.duracao.unwrap() - 10.0).abs() < 0.1 && !s.tem_audio);
    }

    /// Só a edição, em MP4: o corte rápido continua sem refazer a imagem.
    #[test]
    fn edicao_sozinha_segue_pelo_caminho_curto() {
        let mp4 = Path::new("a.mp4");
        let corte = EditOptions {
            trim_end: Some(3.0),
            ..Default::default()
        };
        let com_curva = EditOptions {
            curva: Some(curva(&[(0.0, 2.0), (8.0, 2.0)])),
            ..Default::default()
        };
        let nada = ConvertOptions::default();
        assert!(basta_editar(mp4, "mp4", &corte, &nada));
        assert!(basta_editar(mp4, "mp4", &com_curva, &nada));
        assert!(!basta_editar(mp4, "webm", &corte, &nada));
        assert!(!basta_editar(mp4, "mkv", &com_curva, &nada));
        // Marcado, mas sem efeito neste formato.
        let largura = ConvertOptions {
            gif_width: Some(480),
            ..nada
        };
        assert!(basta_editar(mp4, "mp4", &corte, &largura));
        for opcoes in [
            ConvertOptions {
                shitpost: 1,
                ..nada
            },
            ConvertOptions {
                target_size_mb: Some(10.0),
                ..nada
            },
        ] {
            assert!(!basta_editar(mp4, "mp4", &corte, &opcoes));
        }
        // Qualidade só importa quando a imagem é refeita.
        let alta = ConvertOptions {
            quality: Quality::High,
            ..nada
        };
        assert!(basta_editar(mp4, "mp4", &corte, &alta));
        assert!(!basta_editar(mp4, "mp4", &com_curva, &alta));
    }

    #[test]
    fn corte_rapido_tira_metadados_sem_refazer_a_imagem() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "160x120") else {
            return;
        };
        let origem = pasta.path().join("com título.mp4");
        let v = video.to_str().unwrap();
        gerar(
            &[
                "-i",
                v,
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-metadata",
                "title=ficticio",
            ],
            &origem,
        );
        let edicao = EditOptions {
            trim_end: Some(3.0),
            ..Default::default()
        };
        let titulo = |arquivo: &Path| {
            let saida = Command::new(find_tool("ffprobe").unwrap())
                .args(["-v", "error", "-show_entries"])
                .args(["format_tags=title:stream=pix_fmt", "-of", "csv=p=0"])
                .arg(arquivo)
                .output()
                .unwrap();
            String::from_utf8_lossy(&saida.stdout).into_owned()
        };
        for limpar in [false, true] {
            let saida = pasta.path().join(format!("corte {limpar}.mp4"));
            let opcoes = ConvertOptions {
                strip_metadata: limpar,
                ..Default::default()
            };
            assert_eq!(rodar(&origem, &saida, &edicao, opcoes), JobOutcome::Done);
            let lido = titulo(&saida);
            assert_eq!(lido.contains("ficticio"), !limpar, "{lido}");
            // Refeita, a imagem viraria yuv420p.
            assert!(lido.contains("yuv444p"), "{lido}");
        }
    }

    /// A conversão termina feliz com meio vídeo; o resultado não pode.
    #[test]
    fn edicao_que_para_no_meio_vira_falha() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "160x120") else {
            return;
        };
        let ffmpeg = find_tool("ffmpeg").unwrap();
        let parte = pasta.path().join("parte.nut");
        let v = video.to_str().unwrap();
        gerar(
            &["-i", v, "-t", "2", "-c:v", "rawvideo", "-c:a", "pcm_s16le"],
            &parte,
        );
        let fonte = ["-f", "nut", "-i", "pipe:0"].map(OsString::from);
        for para in [false, true] {
            let saida = pasta.path().join(format!("meio {para}.mp4"));
            let args = args_de_conversao(&fonte, MediaKind::Video, &saida, Default::default());
            let dados = std::fs::read(&parte).unwrap();
            let etapa = move |mut cano: ChildStdin| {
                let _ = std::io::Write::write_all(&mut cano, &dados);
                match para {
                    true => Err("parou no meio".to_string()),
                    false => Ok(()),
                }
            };
            let cancel = Arc::default();
            let fim = converter_do_cano(&ffmpeg, &args, &saida, None, etapa, &cancel, |_| {});
            if para {
                assert_eq!(fim, JobOutcome::Failed("parou no meio".into()));
            } else {
                assert_eq!(fim, JobOutcome::Done);
            }
            assert_eq!(saida.exists(), !para);
        }
        // O erro do ffmpeg da edição chega à pessoa.
        let saida = pasta.path().join("trilha.webm");
        let edicao = EditOptions {
            replace_audio: Some(pasta.path().join("sumiu.mp3")),
            ..Default::default()
        };
        let fim = rodar(&video, &saida, &edicao, Default::default());
        assert!(
            matches!(&fim, JobOutcome::Failed(e) if e.contains("sumiu.mp3")),
            "{fim:?}"
        );
        assert!(!saida.exists());
    }

    #[test]
    fn video_mudo_nao_vira_musica() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "160x120") else {
            return;
        };
        let edicao = EditOptions {
            mute: true,
            ..Default::default()
        };
        let saida = pasta.path().join("nada.mp3");
        let fim = rodar(&video, &saida, &edicao, Default::default());
        assert!(
            matches!(&fim, JobOutcome::Failed(e) if e.contains("não tem som")),
            "{fim:?}"
        );
    }

    #[test]
    fn cancelar_para_as_duas_etapas() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "1280x720") else {
            return;
        };
        let cancelar: Arc<AtomicBool> = Arc::default();
        let gatilho = cancelar.clone();
        let saida = pasta.path().join("cancelado.webm");
        let edicao = EditOptions {
            curva: Some(curva(&[(0.0, 0.25), (8.0, 0.25)])),
            ..Default::default()
        };
        let mut progresso = 0.0f32;
        let fim = exportar(
            &find_tool("ffmpeg").unwrap(),
            &video,
            &saida,
            Some(&edicao),
            Default::default(),
            &cancelar,
            |p| {
                progresso = progresso.max(p);
                if p > 0.0 {
                    gatilho.store(true, Ordering::Relaxed);
                }
            },
        );
        assert_eq!(fim, JobOutcome::Cancelled);
        assert!(progresso > 0.0 && progresso < 0.9, "parou em {progresso}");
        assert!(!saida.exists());
        // No Windows, só dá para apagar se nenhum ffmpeg ficou com ele.
        std::fs::remove_file(&video).unwrap();
    }

    /// A trilha nova entra na hora marcada e o arquivo dura o vídeo todo,
    /// com ou sem o som original embaixo, em todos os caminhos.
    #[test]
    fn trilha_atrasada_entra_na_hora_em_todo_formato() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "160x120") else {
            return;
        };
        let trilha = pasta.path().join("trilha.wav");
        let tom = "aevalsrc='0.7*sin(2*PI*300*t)':s=48000:d=3";
        gerar(&["-f", "lavfi", "-i", tom], &trilha);
        let gira = ConvertOptions {
            rotate_degrees: 180,
            ..Default::default()
        };
        let lento = curva(&[(0.0, 2.0), (8.0, 2.0)]);
        for (original, com_curva) in [(false, false), (true, false), (true, true)] {
            let edicao = EditOptions {
                replace_audio: Some(trilha.clone()),
                audio_offset_secs: 1.5,
                audio_volume: 1.0,
                keep_original_quiet: original,
                curva: com_curva.then(|| lento.clone()),
                ..Default::default()
            };
            let total = if com_curva { 4.0 } else { 8.0 };
            for (nome, opcoes) in [
                ("direto.mp4", ConvertOptions::default()),
                ("cano.mkv", gira),
                ("som.mp3", gira),
            ] {
                let saida = pasta.path().join(nome);
                assert_eq!(rodar(&video, &saida, &edicao, opcoes), JobOutcome::Done);
                // O original fica em 15% e não conta como bipe.
                let b = bipes(&saida);
                let caso = format!("{nome} {original} {com_curva}: {b:?}");
                assert!((b[0] - 1.5).abs() < 0.06, "{caso}");
                let dura = probe_streams(&saida).unwrap().duracao.unwrap();
                assert!((dura - total).abs() < 0.12, "{caso} dura {dura}");
            }
        }
    }

    /// O codificador AAC padrão do ffmpeg 9.1 nunca termina com este som.
    #[test]
    fn voz_mono_depois_do_silencio_termina() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(ffmpeg) = find_tool("ffmpeg") else {
            return;
        };
        let recado = pasta.path().join("recado.wav");
        let tom = "sine=f=440:r=48000:d=2,adelay=1000:all=1";
        gerar(&["-f", "lavfi", "-i", tom], &recado);
        let cancel = Arc::new(AtomicBool::new(false));
        let limite = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            limite.store(true, Ordering::Relaxed);
        });
        let saida = pasta.path().join("recado.m4a");
        let opcoes = ConvertOptions::default();
        let fim = converter(&ffmpeg, &recado, &saida, opcoes, &cancel, |_| {});
        assert_eq!(fim, JobOutcome::Done);
        let dura = probe_streams(&saida).unwrap().duracao.unwrap();
        assert!((dura - 3.0).abs() < 0.1, "{dura}");
    }

    /// Captura de tela em RGB: a edição já entrega YUV.
    #[test]
    fn origem_em_rgb_tambem_exporta() {
        let pasta = tempfile::tempdir().unwrap();
        if find_tool("ffmpeg").is_none() {
            return;
        }
        let video = pasta.path().join("rgb.mkv");
        let tela = "testsrc2=s=160x120:r=30:d=2";
        gerar(&["-f", "lavfi", "-i", tela, "-c:v", "libx264rgb"], &video);
        assert_eq!(probe_streams(&video).unwrap().cor, vec![]);
        let edicao = EditOptions {
            trim_end: Some(1.0),
            ..Default::default()
        };
        let saida = pasta.path().join("saida.webm");
        let fim = rodar(&video, &saida, &edicao, Default::default());
        assert_eq!(fim, JobOutcome::Done);
    }

    /// O cano não carrega a etiqueta de cor; ela vai como opção.
    #[test]
    fn cor_e_giro_da_origem_sobrevivem() {
        let pasta = tempfile::tempdir().unwrap();
        let Some(video) = clipe(pasta.path(), "320x240") else {
            return;
        };
        let v = video.to_str().unwrap();
        let hd = pasta.path().join("hd.mp4");
        gerar(
            &[
                "-i",
                v,
                "-t",
                "2",
                "-vf",
                "format=yuv420p,setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709",
            ],
            &hd,
        );
        let em_pe = pasta.path().join("em pé.mp4");
        let h = hd.to_str().unwrap();
        gerar(&["-display_rotation", "90", "-i", h, "-c", "copy"], &em_pe);
        let edicao = EditOptions {
            trim_end: Some(1.0),
            ..Default::default()
        };
        let saida = pasta.path().join("cor.mkv");
        assert_eq!(
            rodar(&em_pe, &saida, &edicao, Default::default()),
            JobOutcome::Done
        );
        let (antes, depois) = (probe_streams(&hd).unwrap(), probe_streams(&saida).unwrap());
        assert_eq!(antes.cor.len(), 4, "{:?}", antes.cor);
        assert_eq!(depois.cor, antes.cor);
        assert_eq!((depois.largura, depois.altura), (240, 320));
    }
}
