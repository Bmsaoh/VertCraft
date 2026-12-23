//! Baixar por link de ponta a ponta, contra um servidor local com vídeo
//! gerado na hora. Sem os motores no computador, os testes não rodam.

use super::apoio::{servir, Modo};
use super::*;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// 40 s de ruído, para o arquivo ter peso e um quadro-chave por segundo.
fn video_de_teste(pasta: &Path) -> Option<Vec<u8>> {
    let ff = find_tool("ffmpeg")?;
    find_ytdlp()?;
    let arq = pasta.join("paisagem.mp4");
    let ok = std::process::Command::new(ff)
        .args(["-loglevel", "error", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x180:r=12:d=40,noise=alls=40:allf=t")
        .args(["-f", "lavfi", "-i", "sine=440:d=40", "-c:v", "libx264"])
        .args(["-preset", "ultrafast", "-b:v", "1600k", "-g", "12"])
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-movflags"])
        .arg("+faststart")
        .arg(&arq)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    Some(std::fs::read(arq).unwrap())
}

pub fn quadro(app: &mut Studio, c: &Context) {
    let tela = Rect::from_min_size(Pos2::ZERO, vec2(900., 600.));
    let entrada = RawInput {
        screen_rect: Some(tela),
        ..Default::default()
    };
    let _ = c.run(entrada, |ctx| {
        app.eventos(ctx);
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| app.principal(ui));
        app.paineis(ctx);
    });
}

pub fn esperar(app: &mut Studio, c: &Context, o_que: &str, pronto: impl Fn(&Studio) -> bool) {
    // Só acusa trava: dez conversões com a CPU tomada passam de um minuto.
    let limite = Instant::now() + Duration::from_secs(180);
    while !pronto(app) {
        assert!(Instant::now() < limite, "demorou demais: {o_que}");
        quadro(app, c);
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn duracao_de(arq: &Path) -> f64 {
    probe_duration(arq).unwrap()
}

/// Cola, analisa, escolhe o trecho, baixa e segue para converter e editar.
#[test]
fn trecho_do_link_ate_o_editor() {
    let pasta = tempfile::tempdir().unwrap();
    let Some(dados) = video_de_teste(pasta.path()) else {
        return;
    };
    let total = dados.len() as u64;
    let s = servir(dados, Modo::Pula);
    let c = Context::default();
    let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
    app.pasta = pasta.path().join("saida");
    app.colar(&s.url);
    app.analisar(&c);
    esperar(&mut app, &c, "analisar", |a| a.previa.is_some());
    assert!(app.itens.is_empty(), "analisar não baixa nada");

    app.abrir_trecho(&c);
    esperar(&mut app, &c, "consultar a fonte", |a| {
        a.trecho.fonte.is_some()
    });
    let fonte = app.trecho.fonte.clone().unwrap().unwrap();
    assert_eq!(fonte.pula, Some(true));
    // A duração vem da própria prévia, porque o link não informou.
    esperar(&mut app, &c, "abrir a prévia", |a| {
        !a.trecho.fim.is_empty()
    });
    assert_eq!(app.trecho.fim, "20,0", "metade de um vídeo de 40 s");
    app.fechar_previas();
    app.modal = None;

    s.enviados.store(0, Ordering::Relaxed);
    app.baixar(Trecho::novo(30.0, 33.0, Some(40.0)));
    let id = app.itens[0].id;
    esperar(&mut app, &c, "baixar o trecho", |a| {
        !matches!(a.itens[0].estado, Estado::Espera | Estado::Rodando)
    });
    let Estado::Pronto(arq) = app.itens[0].estado.clone() else {
        panic!("{:?}", app.itens[0].estado);
    };
    let nome = arq.file_name().unwrap().to_string_lossy().into_owned();
    assert!(nome.contains("(0m30s a 0m33s)"), "{nome}");
    assert!((duracao_de(&arq) - 3.0).abs() < 0.3, "{}", duracao_de(&arq));
    let rede = s.enviados.load(Ordering::Relaxed);
    assert!(rede < total / 2, "leu {rede} de {total} bytes");

    app.usar_baixado(&c, id, false);
    let novo = app.itens[1].id;
    assert_eq!(app.itens[1].caminho, arq);
    assert_eq!(app.modal, Some(Painel::Formato(novo)));
    app.usar_baixado(&c, id, true);
    assert_eq!(app.modal, Some(Painel::Editor(novo)));
    assert_eq!(app.itens.len(), 2, "o mesmo arquivo não entra duas vezes");
}

/// Fonte que não deixa pular: avisa antes, não abre prévia e ainda baixa.
#[test]
fn fonte_sem_busca_avisa_e_ainda_corta() {
    let pasta = tempfile::tempdir().unwrap();
    let Some(dados) = video_de_teste(pasta.path()) else {
        return;
    };
    let s = servir(dados, Modo::NaoPula);
    let c = Context::default();
    let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
    app.pasta = pasta.path().join("saida");
    app.mp3 = true;
    app.colar(&s.url);
    app.analisar(&c);
    esperar(&mut app, &c, "analisar", |a| a.previa.is_some());
    app.abrir_trecho(&c);
    esperar(&mut app, &c, "consultar a fonte", |a| {
        a.trecho.fonte.is_some()
    });
    assert_eq!(app.trecho.fonte.clone().unwrap().unwrap().pula, Some(false));
    quadro(&mut app, &c);
    assert!(app.reprodutor.is_none());
    app.modal = None;
    app.baixar(Trecho::novo(4.0, 6.0, None));
    esperar(&mut app, &c, "baixar o trecho", |a| {
        !matches!(a.itens[0].estado, Estado::Espera | Estado::Rodando)
    });
    let Estado::Pronto(arq) = app.itens[0].estado.clone() else {
        panic!("{:?}", app.itens[0].estado);
    };
    assert_eq!(arq.extension().unwrap(), "mp3");
    assert!((duracao_de(&arq) - 2.0).abs() < 0.2, "{}", duracao_de(&arq));
}

/// Música por link: abrir a prévia não pode baixar o arquivo inteiro.
#[test]
fn previa_de_musica_por_link_nao_le_tudo() {
    let pasta = tempfile::tempdir().unwrap();
    let Some(ff) = find_tool("ffmpeg") else {
        return;
    };
    let arq = pasta.path().join("musica.mp3");
    let ok = std::process::Command::new(ff)
        .args(["-loglevel", "error", "-f", "lavfi", "-i", "anoisesrc=d=900"])
        .args(["-c:a", "libmp3lame", "-b:a", "192k"])
        .arg(&arq)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let dados = std::fs::read(&arq).unwrap();
    let total = dados.len() as u64;
    let s = servir(dados, Modo::Pula);
    let c = Context::default();
    let mut previa = previa::Previa::abrir(&c, s.url.clone().into(), true);
    let limite = Instant::now() + Duration::from_secs(20);
    while previa.duracao().is_none() {
        assert!(Instant::now() < limite, "a prévia não abriu");
        previa.atualizar(&c);
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_secs(2));
    let rede = s.enviados.load(Ordering::Relaxed);
    assert!(rede < total / 2, "leu {rede} de {total} bytes");
}

/// Cancelar encerra também o que o yt-dlp abriu: a conexão tem de cair.
#[test]
fn cancelar_download_nao_deixa_nada_baixando() {
    if find_ytdlp().is_none() || find_tool("ffmpeg").is_none() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    for trecho in [None, Trecho::novo(1.0, 5.0, None)] {
        let s = servir(vec![0; 64], Modo::Lento);
        let parar = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        Tarefa {
            id: 1,
            entrada: PathBuf::new(),
            link: Some(s.url.clone()),
            trecho,
            pasta: pasta.path().join("saida"),
            formato: "mp4".into(),
            opcoes: Default::default(),
            corte: None,
        }
        .iniciar(Context::default(), tx, parar.clone());
        // Espera a transferência se firmar, não só a primeira consulta.
        let limite = Instant::now() + Duration::from_secs(30);
        let mut firme = 0;
        while firme < 60 {
            assert!(Instant::now() < limite, "o download não começou");
            firme = if s.abertas.load(Ordering::Relaxed) > 0 {
                firme + 1
            } else {
                0
            };
            std::thread::sleep(Duration::from_millis(20));
        }
        parar.store(true, Ordering::Relaxed);
        // O cancelamento responde logo, sem esperar o download acabar.
        let limite = Instant::now() + Duration::from_secs(8);
        let estado = loop {
            let resta = limite.saturating_duration_since(Instant::now());
            match rx.recv_timeout(resta) {
                Ok(Evento::Final(_, estado)) => break estado,
                Ok(_) => {}
                Err(_) => panic!("o cancelamento não respondeu em 8 s"),
            }
        };
        assert_eq!(estado, Estado::Cancelado);
        std::thread::sleep(Duration::from_millis(1200));
        let abertas = s.abertas.load(Ordering::Relaxed);
        assert_eq!(abertas, 0, "seguiu baixando depois de cancelar");
        let sobras = std::fs::read_dir(pasta.path().join("saida"))
            .unwrap()
            .count();
        assert_eq!(sobras, 0, "sobrou pasta temporária");
    }
}

/// Os próximos passos aparecem na linha do download pronto e funcionam.
#[test]
fn baixado_oferece_converter_e_editar_na_linha() {
    let pasta = tempfile::tempdir().unwrap();
    let arq = pasta.path().join("filme.mp4");
    std::fs::write(&arq, b"x").unwrap();
    let clicar = |tipo: MediaKind, x: f32| {
        let c = Context::default();
        let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
        let mut item = Item::novo(1, PathBuf::new());
        item.link = Some("https://example.org/filme".into());
        item.tipo = tipo;
        item.estado = Estado::Pronto(arq.clone());
        app.seq = 1;
        app.itens.push(item);
        quadro(&mut app, &c);
        quadro(&mut app, &c);
        let pos = pos2(x, 316.);
        for pressed in [true, false] {
            let botao = Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let tela = Rect::from_min_size(Pos2::ZERO, vec2(900., 600.));
            let entrada = RawInput {
                screen_rect: Some(tela),
                events: vec![Event::PointerMoved(pos), botao],
                ..Default::default()
            };
            let _ = c.run(entrada, |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| app.principal(ui));
            });
        }
        (app.modal, app.itens.len())
    };
    assert_eq!(
        clicar(MediaKind::Video, 420.),
        (Some(Painel::Formato(2)), 2)
    );
    assert_eq!(clicar(MediaKind::Video, 515.), (Some(Painel::Editor(2)), 2));
    // Música não abre no editor de vídeo, então o botão nem aparece.
    assert_eq!(clicar(MediaKind::Audio, 515.), (None, 1));
}

#[test]
fn painel_do_trecho_cabe_na_menor_janela() {
    let c = Context::default();
    let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
    app.previa = parse_ytdlp_preview(r#"{"title":"Filme de teste","duration":120.0}"#);
    app.modal = Some(Painel::Trecho);
    app.trecho.inicio = "0,0".into();
    app.trecho.fim = "30,0".into();
    app.trecho.fonte = Some(Ok(trecho::Fonte {
        previa: None,
        pula: Some(false),
    }));
    for _ in 0..4 {
        quadro(&mut app, &c);
    }
    let area = c
        .memory(|m| m.area_rect(Id::new(("janela", Painel::Trecho))))
        .unwrap();
    let tela = Rect::from_min_size(Pos2::ZERO, vec2(900., 600.));
    assert!(tela.contains_rect(area), "{area:?}");
}
