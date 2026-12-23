//! A fila da interface e o motor que a CLI e o MCP usam entregam o mesmo
//! arquivo, byte por byte, para o mesmo pedido.

use super::apoio::{gerar, gerar_video, servir, tem_motores, tem_ytdlp, Modo};
use super::testes_link::{esperar, quadro};
use super::*;
use std::path::Path;
use vertcraft::contrato::{
    Cancel, Conversion, Engine, Format, Job, MotorLocal, Output, Quality as Qual, Request, Section,
};
use vertcraft::receitas::receitas_para;

fn pelo_motor(job: Job, pasta: &Path) -> Output {
    let pedido = Request {
        job,
        output_dir: pasta.into(),
    };
    MotorLocal
        .run(pedido, &Cancel::default(), &mut |_| {})
        .unwrap()
}

/// Roda a fila de verdade até o fim e devolve os arquivos, na ordem.
fn pela_fila(app: &mut Studio, c: &Context) -> Vec<PathBuf> {
    app.rodando = true;
    esperar(app, c, "a fila terminar", |a| {
        let acabou = |i: &Item| !matches!(i.estado, Estado::Espera | Estado::Rodando);
        a.itens.iter().all(acabou)
    });
    quadro(app, c);
    let arquivo = |i: &Item| match &i.estado {
        Estado::Pronto(p) => p.clone(),
        outro => panic!("{}: {outro:?}", i.nome),
    };
    app.itens.iter().map(arquivo).collect()
}

/// Os pacotes de som e imagem, sem o contêiner.
fn conteudo(arq: &Path) -> Vec<u8> {
    let saida = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(arq)
        .args(["-map", "0", "-c", "copy", "-f", "md5", "-"])
        .output()
        .unwrap();
    assert!(saida.status.success() && saida.stdout.starts_with(b"MD5="));
    saida.stdout
}

fn iguais(da_fila: &Path, do_motor: &Output, o_que: &str) {
    assert_eq!(da_fila.extension(), do_motor.path.extension(), "{o_que}");
    let (a, b) = (
        std::fs::read(da_fila).unwrap(),
        std::fs::read(&do_motor.path).unwrap(),
    );
    assert_eq!(a.len(), b.len(), "{o_que}: tamanhos diferentes");
    if matches!(do_motor.format, Format::Webm | Format::Mkv) {
        // O Matroska grava um identificador sorteado em cada arquivo.
        assert_eq!(conteudo(da_fila), conteudo(&do_motor.path), "{o_que}");
        return;
    }
    assert!(a == b, "{o_que}: mesmo tamanho, conteúdo diferente");
}

#[test]
fn receitas_da_interface_e_do_motor_dao_o_mesmo_arquivo() {
    if !tem_motores() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let em = |n: &str| pasta.path().join(n);
    let (video, foto, voz) = (em("aula.mov"), em("foto.png"), em("voz.wav"));
    gerar_video(&video, 3, 3000);
    let imagem = "testsrc2=s=2400x1600:d=0.04";
    gerar(&["-f", "lavfi", "-i", imagem, "-frames:v", "1"], &foto);
    gerar(&["-f", "lavfi", "-i", "sine=300:d=5"], &voz);

    let c = Context::default();
    let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
    app.pasta = em("interface");
    let mut jobs = Vec::new();
    for arquivo in [&video, &foto, &voz] {
        for receita in receitas_para(detect_kind(arquivo)) {
            app.seq += 1;
            let mut item = Item::novo(app.seq, arquivo.clone());
            item.usar_receita(*receita);
            app.itens.push(item);
            jobs.push(Job::Recipe {
                input: arquivo.clone(),
                recipe: *receita,
            });
        }
    }
    let da_fila = pela_fila(&mut app, &c);
    assert_eq!(da_fila.len(), 10);
    for (arq, job) in da_fila.iter().zip(jobs) {
        let o_que = format!("{job:?}");
        let limite = match &job {
            Job::Recipe {
                recipe: ReceitaPronta::Ate(mb),
                ..
            } => Some(u64::from(*mb) * 1_000_000),
            _ => None,
        };
        let do_motor = pelo_motor(job, &em("motor"));
        let Some(limite) = limite else {
            iguais(arq, &do_motor, &o_que);
            continue;
        };
        // Com teto de taxa o x264 não repete os mesmos bytes nem quando
        // o ffmpeg roda duas vezes o mesmo comando.
        let medidas = |p: &Path| {
            let s = vertcraft::probe_streams(p).unwrap();
            assert!(p.metadata().unwrap().len() <= limite, "{o_que}");
            (s.codec_video, s.codec_audio, s.largura, s.altura, s.duracao)
        };
        assert_eq!(medidas(arq), medidas(&do_motor.path), "{o_que}");
    }
}

#[test]
fn conversao_com_opcoes_da_o_mesmo_arquivo() {
    if !tem_motores() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let em = |n: &str| pasta.path().join(n);
    let video = em("aula.mp4");
    gerar_video(&video, 3, 3000);
    let c = Context::default();
    let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
    app.pasta = em("interface");
    app.opcoes.quality = vertcraft::Quality::Low;
    app.opcoes.strip_metadata = true;
    let formatos = [Format::Webm, Format::Gif, Format::M4a, Format::Mkv];
    for f in formatos {
        app.seq += 1;
        let mut item = Item::novo(app.seq, video.clone());
        item.formato = f.id().into();
        app.itens.push(item);
    }
    for (arq, format) in pela_fila(&mut app, &c).iter().zip(formatos) {
        let options = Conversion {
            format,
            quality: Qual::Light,
            strip_metadata: true,
            target_mib: None,
            social: None,
            upscale_height: None,
        };
        let input = video.clone();
        let saida = pelo_motor(Job::Convert { input, options }, &em("motor"));
        iguais(arq, &saida, format.id());
    }
}

#[test]
fn trecho_de_link_da_o_mesmo_arquivo() {
    if !tem_motores() || !tem_ytdlp() {
        return;
    }
    let pasta = tempfile::tempdir().unwrap();
    let em = |n: &str| pasta.path().join(n);
    let video = em("paisagem.mp4");
    gerar_video(&video, 20, 1600);
    let s = servir(std::fs::read(&video).unwrap(), Modo::Pula);
    let c = Context::default();
    for (mp3, format) in [(false, Format::Mp4), (true, Format::Mp3)] {
        let mut app = Studio::novo(&c, "vazia", Some("captura.png".into()));
        app.pasta = em("interface");
        app.mp3 = mp3;
        app.colar(&s.url);
        app.analisar(&c);
        esperar(&mut app, &c, "analisar", |a| a.previa.is_some());
        app.baixar(Trecho::novo(8.0, 11.5, Some(20.0)));
        let da_fila = pela_fila(&mut app, &c);
        let job = Job::Download {
            url: s.url.clone(),
            format,
            section: Some(Section {
                start_ms: 8000,
                end_ms: 11_500,
                allow_full_read: false,
            }),
        };
        iguais(&da_fila[0], &pelo_motor(job, &em("motor")), format.id());
    }
}
