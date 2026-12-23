//! Teste de integração: gera amostras fictícias com o ffmpeg (lavfi) e
//! converte de verdade usando o motor do VertCraft, conferindo as saídas.
//! Se o ffmpeg não estiver no PATH, o teste é pulado.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use vertcraft::receitas::ReceitaPronta;
use vertcraft::{
    convert_file, convert_file_with_options, edit_video, find_tool, probe_streams, ConvertOptions,
    JobOutcome, Quality, SocialPreset,
};

fn gerar_amostra(ffmpeg: &Path, args: &[&str], destino: &Path) {
    let status = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .arg(destino)
        .status()
        .expect("rodar ffmpeg para gerar amostra");
    assert!(status.success(), "gerar amostra {}", destino.display());
    assert!(destino.is_file() && destino.metadata().unwrap().len() > 0);
}

fn converter(ffmpeg: &Path, entrada: &Path, saida: &Path) {
    let cancel = Arc::new(AtomicBool::new(false));
    let mut ultimo_progresso = 0.0f32;
    let resultado = convert_file(ffmpeg, entrada, saida, Quality::Medium, &cancel, |p| {
        ultimo_progresso = p;
    });
    assert_eq!(
        resultado,
        JobOutcome::Done,
        "converter {} -> {}",
        entrada.display(),
        saida.display()
    );
    assert_eq!(ultimo_progresso, 1.0);
    assert!(
        saida.is_file() && saida.metadata().unwrap().len() > 0,
        "saída vazia: {}",
        saida.display()
    );
}

#[test]
fn converte_imagem_audio_e_video_de_verdade() {
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        eprintln!("ffmpeg não encontrado; pulando teste de integração");
        return;
    };
    let dir: PathBuf =
        std::env::temp_dir().join(format!("vertcraft-integracao-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Imagem fictícia: gradiente de teste -> PNG, depois PNG -> JPG e WebP.
    let png = dir.join("amostra.png");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "gradients=s=320x240:d=1",
            "-frames:v",
            "1",
        ],
        &png,
    );
    converter(&ffmpeg, &png, &dir.join("amostra.jpg"));
    converter(&ffmpeg, &png, &dir.join("amostra.webp"));

    // Áudio fictício: tom senoidal -> WAV, depois WAV -> MP3 e FLAC.
    let wav = dir.join("tom.wav");
    gerar_amostra(
        &ffmpeg,
        &["-f", "lavfi", "-i", "sine=frequency=440:duration=2"],
        &wav,
    );
    converter(&ffmpeg, &wav, &dir.join("tom.mp3"));
    converter(&ffmpeg, &wav, &dir.join("tom.flac"));

    // Vídeo fictício: padrão de teste + tom -> MP4, depois MP4 -> GIF e MP3.
    let mp4 = dir.join("clipe.mp4");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x240:r=15:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &mp4,
    );
    converter(&ffmpeg, &mp4, &dir.join("clipe.gif"));
    converter(&ffmpeg, &mp4, &dir.join("clipe-audio.mp3"));
    converter(&ffmpeg, &mp4, &dir.join("clipe.webm"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancelamento_mata_o_processo_e_remove_parcial() {
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        eprintln!("ffmpeg não encontrado; pulando teste de cancelamento");
        return;
    };
    let dir: PathBuf =
        std::env::temp_dir().join(format!("vertcraft-cancel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Vídeo mais longo para dar tempo de cancelar no meio.
    let mp4 = dir.join("longo.mp4");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x480:r=30:d=20",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ],
        &mp4,
    );

    let saida = dir.join("longo.webm");
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_clone = Arc::clone(&cancel);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        cancel_clone.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let inicio = std::time::Instant::now();
    let resultado = convert_file(&ffmpeg, &mp4, &saida, Quality::High, &cancel, |_| {});
    assert_eq!(resultado, JobOutcome::Cancelled);
    assert!(
        inicio.elapsed() < std::time::Duration::from_secs(10),
        "cancelamento demorou demais: {:?}",
        inicio.elapsed()
    );
    assert!(!saida.exists(), "arquivo parcial deveria ter sido removido");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playtest_corpus_sintetico() {
    use vertcraft::{convert_file_with_options, output_path, ConvertOptions, SocialPreset};
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        eprintln!("ffmpeg não encontrado; pulando playtest");
        return;
    };
    let dir: PathBuf =
        std::env::temp_dir().join(format!("vertcraft-playtest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));

    // Nome com espaço e acento.
    let entrada = dir.join("vídeo de férias ção.mp4");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x240:r=15:d=3",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &entrada,
    );

    // Saída já existente: nunca sobrescreve, ganha sufixo.
    let existente = dir.join("vídeo de férias ção.webm");
    std::fs::write(&existente, b"nao-apagar").unwrap();
    let saida = output_path(&entrada, &dir, "webm");
    assert_ne!(saida, existente);
    let resultado = convert_file_with_options(
        &ffmpeg,
        &entrada,
        &saida,
        ConvertOptions::default(),
        &cancel,
        |_| {},
    );
    assert_eq!(resultado, JobOutcome::Done);
    assert_eq!(std::fs::read(&existente).unwrap(), b"nao-apagar");

    // Tamanho alvo pequeno + metadados removidos + loudnorm.
    let alvo = dir.join("alvo.mp4");
    let resultado = convert_file_with_options(
        &ffmpeg,
        &entrada,
        &alvo,
        ConvertOptions {
            target_size_mb: Some(0.2),
            strip_metadata: true,
            loudnorm: true,
            ..Default::default()
        },
        &cancel,
        |_| {},
    );
    assert_eq!(resultado, JobOutcome::Done);
    let tamanho = alvo.metadata().unwrap().len();
    assert!(
        tamanho <= 300_000,
        "alvo de 0.2 MB estourou: {tamanho} bytes"
    );

    // Preset social 9:16 com fundo borrado + girar/espelhar.
    let social = dir.join("social.mp4");
    let resultado = convert_file_with_options(
        &ffmpeg,
        &entrada,
        &social,
        ConvertOptions {
            social: SocialPreset::Vertical9x16,
            ..Default::default()
        },
        &cancel,
        |_| {},
    );
    assert_eq!(resultado, JobOutcome::Done);
    assert!(social.metadata().unwrap().len() > 0);

    // Arquivo corrompido: erro legível, sem arquivo parcial.
    let corrompido = dir.join("corrompido.mp4");
    std::fs::write(&corrompido, b"isto nao e um video de verdade").unwrap();
    let saida_corrompida = dir.join("corrompido.webm");
    let resultado = convert_file_with_options(
        &ffmpeg,
        &corrompido,
        &saida_corrompida,
        ConvertOptions::default(),
        &cancel,
        |_| {},
    );
    assert!(matches!(resultado, JobOutcome::Failed(_)));
    assert!(!saida_corrompida.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playtest_efeitos_e_gif_para_video() {
    use vertcraft::{convert_file_with_options, AudioFilter, ConvertOptions};
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        eprintln!("ffmpeg não encontrado; pulando playtest de efeitos");
        return;
    };
    let dir: PathBuf =
        std::env::temp_dir().join(format!("vertcraft-efeitos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));

    let mp4 = dir.join("base.mp4");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x240:r=15:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &mp4,
    );

    // Velocidade + pitch + reverso + bass boost + psicodélico.
    let efeito = dir.join("efeito.mp4");
    let resultado = convert_file_with_options(
        &ffmpeg,
        &mp4,
        &efeito,
        ConvertOptions {
            speed: 2.0,
            pitch_semitones: 5.0,
            reverse: true,
            audio_filter: AudioFilter::BassBoost,
            psychedelic: true,
            ..Default::default()
        },
        &cancel,
        |_| {},
    );
    assert_eq!(resultado, JobOutcome::Done);
    assert!(efeito.metadata().unwrap().len() > 0);

    // SHITPOST forte.
    let shitpost = dir.join("shitpost.mp4");
    let resultado = convert_file_with_options(
        &ffmpeg,
        &mp4,
        &shitpost,
        ConvertOptions {
            shitpost: 90,
            ..Default::default()
        },
        &cancel,
        |_| {},
    );
    assert_eq!(resultado, JobOutcome::Done);

    // GIF animado -> MP4.
    let gif = dir.join("animacao.gif");
    gerar_amostra(
        &ffmpeg,
        &["-f", "lavfi", "-i", "testsrc2=s=160x120:r=10:d=1"],
        &gif,
    );
    converter(&ffmpeg, &gif, &dir.join("animacao.mp4"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playtest_edicao_rapida() {
    use vertcraft::{edit_video, EditOptions};
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        eprintln!("ffmpeg não encontrado; pulando playtest de edição");
        return;
    };
    let dir: PathBuf =
        std::env::temp_dir().join(format!("vertcraft-edicao-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));

    let mp4 = dir.join("video.mp4");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x240:r=15:d=6",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=6",
            "-c:v",
            "libx264",
            "-g",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &mp4,
    );
    let musica = dir.join("musica.mp3");
    gerar_amostra(
        &ffmpeg,
        &["-f", "lavfi", "-i", "sine=frequency=880:duration=6"],
        &musica,
    );

    // Corte rápido sem reencode.
    let corte = dir.join("corte.mp4");
    let resultado = edit_video(
        &ffmpeg,
        &mp4,
        &corte,
        &EditOptions {
            trim_start: Some(2.0),
            trim_end: Some(4.0),
            ..Default::default()
        },
        &cancel,
        |_| {},
    );
    assert_eq!(resultado, JobOutcome::Done);
    assert!(corte.metadata().unwrap().len() > 0);

    // Corte preciso + mutar.
    let preciso = dir.join("preciso.mp4");
    let resultado = edit_video(
        &ffmpeg,
        &mp4,
        &preciso,
        &EditOptions {
            trim_start: Some(1.0),
            trim_end: Some(3.0),
            precise: true,
            mute: true,
            ..Default::default()
        },
        &cancel,
        |_| {},
    );
    assert_eq!(resultado, JobOutcome::Done);

    // Trocar áudio com sincronia, volume e original baixo por baixo.
    let trocado = dir.join("trocado.mp4");
    let resultado = edit_video(
        &ffmpeg,
        &mp4,
        &trocado,
        &EditOptions {
            replace_audio: Some(musica),
            audio_offset_secs: 0.5,
            audio_volume: 0.8,
            keep_original_quiet: true,
            ..Default::default()
        },
        &cancel,
        |_| {},
    );
    assert_eq!(resultado, JobOutcome::Done);
    assert!(trocado.metadata().unwrap().len() > 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playtest_matriz_corpus() {
    // Corpus sintético da matriz de testes: nomes exatos, acento e espaço,
    // corrompido e vazio geram erro legível sem travar.
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        eprintln!("ffmpeg não encontrado; pulando matriz");
        return;
    };
    let dir: PathBuf =
        std::env::temp_dir().join(format!("vertcraft-matriz-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));

    let video = dir.join("vídeo teste.mp4");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=30:d=3",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &video,
    );
    let gif = dir.join("animado.gif");
    gerar_amostra(
        &ffmpeg,
        &["-f", "lavfi", "-i", "testsrc2=s=320x240:r=10:d=2"],
        &gif,
    );
    let tom = dir.join("tom.mp3");
    gerar_amostra(
        &ffmpeg,
        &["-f", "lavfi", "-i", "sine=frequency=440:duration=2"],
        &tom,
    );
    let imagem = dir.join("imagem.png");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "gradients=s=800x600:d=1",
            "-frames:v",
            "1",
        ],
        &imagem,
    );
    let corrompido = dir.join("corrompido.mp4");
    std::fs::write(&corrompido, b"nao e video").unwrap();
    let vazio = dir.join("vazio.mp3");
    std::fs::write(&vazio, b"").unwrap();

    // Fatia 2: imagem para todos os formatos + redimensionar só pra menor.
    for fmt in ["jpg", "webp", "bmp", "gif"] {
        converter(&ffmpeg, &imagem, &dir.join(format!("imagem.{fmt}")));
    }
    // Fatia 2: áudio para todos os formatos.
    for fmt in ["wav", "flac", "ogg", "m4a"] {
        converter(&ffmpeg, &tom, &dir.join(format!("tom.{fmt}")));
    }
    // Fatia 3: vídeo para WebM/MKV/MOV, GIF, extrair áudio; GIF para MP4/WebM.
    for fmt in ["webm", "mkv", "mov", "gif", "mp3", "m4a", "wav"] {
        converter(&ffmpeg, &video, &dir.join(format!("vídeo teste.{fmt}")));
    }
    converter(&ffmpeg, &gif, &dir.join("animado.mp4"));
    converter(&ffmpeg, &gif, &dir.join("animado.webm"));

    // Corrompido e vazio: erro, sem parcial, sem travar.
    for entrada in [&corrompido, &vazio] {
        let saida = dir.join("saida-erro.mp4");
        let resultado =
            vertcraft::convert_file(&ffmpeg, entrada, &saida, Quality::Medium, &cancel, |_| {});
        assert!(
            matches!(resultado, JobOutcome::Failed(_)),
            "{}",
            entrada.display()
        );
        assert!(!saida.exists());
    }

    // Vídeo sem áudio extraindo áudio: erro legível.
    let mudo = dir.join("mudo.mp4");
    gerar_amostra(
        &ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x240:r=15:d=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ],
        &mudo,
    );
    let resultado = vertcraft::convert_file(
        &ffmpeg,
        &mudo,
        &dir.join("mudo.mp3"),
        Quality::Medium,
        &cancel,
        |_| {},
    );
    assert!(matches!(resultado, JobOutcome::Failed(_)));

    let _ = std::fs::remove_dir_all(&dir);
}

/// Vídeo de teste com som, do tamanho e bitrate pedidos.
fn video_de_teste(ffmpeg: &Path, destino: &Path, segundos: u32, bitrate: &str) {
    gerar_amostra(
        ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=24",
            "-f",
            "lavfi",
            "-i",
            "sine=440:r=44100",
            "-t",
            &segundos.to_string(),
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-b:v",
            bitrate,
            "-c:a",
            "aac",
        ],
        destino,
    );
}

fn com_opcoes(ffmpeg: &Path, entrada: &Path, saida: &Path, opcoes: ConvertOptions) -> u64 {
    let cancel = Arc::new(AtomicBool::new(false));
    let fim = convert_file_with_options(ffmpeg, entrada, saida, opcoes, &cancel, |_| {});
    assert_eq!(fim, JobOutcome::Done);
    saida.metadata().unwrap().len()
}

fn com_alvo(mb: f64) -> ConvertOptions {
    ConvertOptions {
        target_size_mb: Some(mb),
        ..Default::default()
    }
}

#[test]
fn tamanho_alvo_e_um_limite_e_nao_uma_meta() {
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    // Já cabe: não pode crescer até encostar no limite.
    let pequeno = dir.path().join("pequeno.mp4");
    video_de_teste(&ffmpeg, &pequeno, 4, "1500k");
    let antes = pequeno.metadata().unwrap().len();
    let depois = com_opcoes(&ffmpeg, &pequeno, &dir.path().join("p.mp4"), com_alvo(10.0));
    assert!(depois < antes * 2, "{antes} virou {depois}");

    // Não cabe: fica abaixo, inclusive quando a velocidade estica a
    // saída e com o som contando no total.
    let grande = dir.path().join("grande.mp4");
    video_de_teste(&ffmpeg, &grande, 20, "4000k");
    assert!(grande.metadata().unwrap().len() > 5_000_000);
    for (nome, velocidade) in [("n.mp4", 1.0), ("lento.mp4", 0.5), ("n.webm", 1.0)] {
        let opcoes = ConvertOptions {
            speed: velocidade,
            ..com_alvo(1.0)
        };
        let bytes = com_opcoes(&ffmpeg, &grande, &dir.path().join(nome), opcoes);
        assert!(bytes <= 1_000_000, "{nome} saiu com {bytes}");
    }
    // Só o som: usa o espaço que tem, sem passar da qualidade pedida.
    let mp3 = com_opcoes(
        &ffmpeg,
        &grande,
        &dir.path().join("som.mp3"),
        com_alvo(10.0),
    );
    assert!((400_000..600_000).contains(&mp3), "192 kbps: {mp3}");
}

#[test]
fn nivelar_o_volume_nao_infla_o_wav() {
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("voz.wav");
    gerar_amostra(
        &ffmpeg,
        &["-f", "lavfi", "-i", "sine=330:r=48000", "-t", "4"],
        &wav,
    );
    let antes = wav.metadata().unwrap().len();
    let opcoes = ReceitaPronta::VolumeNivelado.opcoes(Default::default());
    let depois = com_opcoes(&ffmpeg, &wav, &dir.path().join("nivelada.wav"), opcoes);
    assert!(depois < antes * 11 / 10, "{antes} virou {depois}");
}

#[test]
fn video_vertical_com_velocidade_fica_em_sincronia() {
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let origem = dir.path().join("origem.mp4");
    video_de_teste(&ffmpeg, &origem, 4, "1500k");
    let saida = dir.path().join("vertical.mp4");
    let opcoes = ConvertOptions {
        social: SocialPreset::Vertical9x16,
        speed: 2.0,
        ..Default::default()
    };
    com_opcoes(&ffmpeg, &origem, &saida, opcoes);
    // Com a imagem em velocidade normal o arquivo teria 4 s.
    let s = probe_streams(&saida).unwrap();
    let duracao = s.duracao.unwrap();
    assert!((duracao - 2.0).abs() < 0.2, "{duracao}");
    assert_eq!((s.largura, s.altura), (1080, 1920));
}

#[test]
fn sem_som_so_copia_a_imagem() {
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let origem = dir.path().join("com som.mp4");
    video_de_teste(&ffmpeg, &origem, 3, "1500k");
    let receita = ReceitaPronta::SemSom;
    let saida = dir
        .path()
        .join("mudo")
        .with_extension(receita.formato(&origem));
    let cancel = Arc::new(AtomicBool::new(false));
    let edicao = receita.edicao().unwrap();
    let fim = edit_video(&ffmpeg, &origem, &saida, &edicao, &cancel, |_| {});
    assert_eq!(fim, JobOutcome::Done);
    let s = probe_streams(&saida).unwrap();
    assert!(s.tem_video && !s.tem_audio);
    assert!((s.duracao.unwrap() - 3.0).abs() < 0.1);
}

/// Gravação de tela e GIF costumam ter tamanho ímpar, que o H.264 recusa.
/// O SHITPOST em número ímpar caía no mesmo erro.
#[test]
fn tamanho_impar_vira_mp4() {
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let base = [
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=640x480:r=10:d=1",
        "-vf",
        "format=yuv420p,scale=321:241",
    ];
    for nome in ["tela.webm", "figura.gif"] {
        let origem = dir.path().join(nome);
        gerar_amostra(&ffmpeg, &base, &origem);
        let s = probe_streams(&origem).unwrap();
        assert_eq!((s.largura, s.altura), (321, 241));
        let saida = origem.with_extension("mp4");
        com_opcoes(&ffmpeg, &origem, &saida, ConvertOptions::default());
        let s = probe_streams(&saida).unwrap();
        assert_eq!((s.largura, s.altura), (320, 240));
    }
    let origem = dir.path().join("tela.webm");
    for shitpost in [1, 77, 99] {
        let saida = dir.path().join(format!("zoeira {shitpost}.mkv"));
        let opcoes = ConvertOptions {
            shitpost,
            ..Default::default()
        };
        com_opcoes(&ffmpeg, &origem, &saida, opcoes);
        assert_eq!(probe_streams(&saida).unwrap().largura % 2, 0);
    }
}
