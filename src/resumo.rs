//! O que um arquivo da fila vai virar, e como contar isso para a pessoa.
//! A tela e a tarefa leem o mesmo `Pedido`: o aviso não promete nada que
//! a exportação não faça.
use crate::previa::relogio_fino;
use vertcraft::{executor, *};

/// Edição, efeitos e formato já resolvidos para um item.
#[derive(Clone, Debug, PartialEq)]
pub struct Pedido {
    pub tipo: MediaKind,
    pub formato: String,
    pub edicao: Option<EditOptions>,
    pub opcoes: ConvertOptions,
}

/// As modificações que entram no arquivo, separadas pela tela de origem.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resumo {
    pub edicao: Vec<String>,
    pub efeitos: Vec<String>,
    /// Limite de tamanho, se houver: "até 10 MB".
    pub limite: Option<String>,
    /// Velocidade da fila, por cima do gráfico: muda a duração final.
    pub velocidade: Option<f64>,
    pub formato: String,
}

fn numero(n: f64) -> String {
    let s = format!("{n:.2}");
    s.trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

impl Pedido {
    pub fn resumo(&self) -> Resumo {
        let so_som = output_formats(MediaKind::Audio).contains(&self.formato.as_str());
        let com_som = !self.edicao.as_ref().is_some_and(|e| e.mute) && self.formato != "gif";
        let vale = executor::que_valem(self.tipo, &self.formato, &self.opcoes);
        Resumo {
            velocidade: (vale.speed != 1.0).then_some(vale.speed.clamp(0.25, 4.0)),
            edicao: self
                .edicao
                .as_ref()
                .map(|e| edicoes(e, so_som, com_som))
                .unwrap_or_default(),
            efeitos: efeitos(&vale, com_som),
            limite: vale
                .target_size_mb
                .map(|mb| format!("até {} MB", numero(mb))),
            formato: self.formato.to_uppercase(),
        }
    }
}

fn efeitos(o: &ConvertOptions, com_som: bool) -> Vec<String> {
    let mut l: Vec<String> = Vec::new();
    let mut por = |vale: bool, texto: String| {
        if vale {
            l.push(texto);
        }
    };
    por(o.speed != 1.0, format!("Velocidade {}×", numero(o.speed)));
    let tom = o.pitch_semitones;
    let sinal = if tom > 0.0 { "+" } else { "" };
    por(com_som && tom != 0.0, format!("Tom {sinal}{}", numero(tom)));
    por(o.reverse, "Ao contrário".into());
    por(
        com_som && o.audio_filter != AudioFilter::None,
        o.audio_filter.label().into(),
    );
    por(com_som && o.loudnorm, "Volume normalizado".into());
    por(o.shitpost > 0, format!("SHITPOST {}%", o.shitpost));
    por(o.worsen > 0, format!("Qualidade piorada {}%", o.worsen));
    por(o.cores_girando, "Cores girando".into());
    por(
        o.psychedelic,
        format!("Psicodélico {}%", o.psychedelic_intensity),
    );
    por(o.denoise, "Menos ruído".into());
    por(o.sharpen, "Nitidez".into());
    por(
        o.flip_horizontal || o.flip_vertical,
        match (o.flip_horizontal, o.flip_vertical) {
            (true, true) => "Espelhado nos dois sentidos".into(),
            (true, _) => "Espelhado na horizontal".into(),
            _ => "Espelhado na vertical".into(),
        },
    );
    por(
        o.rotate_degrees != 0,
        format!("Girado {}°", o.rotate_degrees),
    );
    por(o.social != SocialPreset::None, o.social.label().into());
    for (valor, antes, depois) in [
        (o.upscale_height, "Ampliado até ", "p"),
        (o.video_height, "Altura ", " px"),
        (o.gif_width.or(o.image_width), "Largura ", " px"),
        (o.fps, "", " fps"),
        (o.audio_bitrate_kbps.filter(|_| com_som), "Som em ", " kbps"),
    ] {
        if let Some(v) = valor {
            l.push(format!("{antes}{v}{depois}"));
        }
    }
    l
}

fn edicoes(e: &EditOptions, so_som: bool, com_som: bool) -> Vec<String> {
    let mut l = Vec::new();
    if let Some(curva) = &e.curva {
        l.push(if curva.pitch_acompanha && com_som {
            "Gráfico de velocidade com tom".into()
        } else {
            "Gráfico de velocidade".to_string()
        });
    }
    match (e.trim_start, e.trim_end) {
        (Some(i), Some(f)) => l.push(format!(
            "Corte de {} a {}",
            relogio_fino(i),
            relogio_fino(f)
        )),
        (Some(i), None) => l.push(format!("Corte a partir de {}", relogio_fino(i))),
        (None, Some(f)) => l.push(format!("Corte até {}", relogio_fino(f))),
        (None, None) => {}
    }
    if e.mute {
        if !so_som {
            l.push("Sem som".into());
        }
    } else if e.replace_audio.is_some() && com_som {
        l.push(if e.keep_original_quiet {
            "Áudio novo sobre o original".into()
        } else {
            "Áudio trocado".into()
        });
    }
    l
}

impl Resumo {
    /// Nada além de trocar o formato.
    pub fn vazio(&self) -> bool {
        self.edicao.is_empty() && self.efeitos.is_empty() && self.limite.is_none()
    }

    /// Curto, para a linha da fila: "Edição + efeitos + até 10 MB".
    pub fn titulo(&self) -> String {
        let partes: Vec<&str> = [
            (!self.edicao.is_empty()).then_some("edição"),
            (!self.efeitos.is_empty()).then_some("efeitos"),
            self.limite.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let titulo = partes.join(" + ");
        let mut letras = titulo.chars();
        letras.next().map_or_else(String::new, |primeira| {
            primeira.to_uppercase().chain(letras).collect()
        })
    }

    /// Cada modificação, na ordem em que acontece.
    pub fn lista(&self) -> String {
        let tudo = self.edicao.iter().chain(&self.efeitos);
        tudo.map(String::as_str).collect::<Vec<_>>().join(", ")
    }

    /// O que entra além da edição, que a prévia do editor não mostra.
    pub fn alem_da_edicao(&self) -> String {
        let resto = self.efeitos.iter().chain(&self.limite);
        resto.map(String::as_str).collect::<Vec<_>>().join(", ")
    }

    /// Para ler com calma, ao passar o mouse.
    pub fn completo(&self) -> String {
        let mut s = String::from("O que vai entrar neste arquivo");
        for (nome, itens) in [("Edição", &self.edicao), ("Efeitos", &self.efeitos)] {
            if !itens.is_empty() {
                s.push_str(&format!("\n{nome}: {}", itens.join(", ")));
            }
        }
        if let Some(limite) = &self.limite {
            s.push_str(&format!("\nTamanho: {limite}"));
        }
        s.push_str(&format!("\nSai em {}", self.formato));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pedido(formato: &str) -> Pedido {
        Pedido {
            tipo: MediaKind::Video,
            formato: formato.into(),
            edicao: Some(EditOptions {
                curva: Some(Curva {
                    pitch_acompanha: true,
                    ..Default::default()
                }),
                trim_start: Some(2.0),
                trim_end: Some(10.5),
                ..Default::default()
            }),
            opcoes: ConvertOptions {
                shitpost: 100,
                psychedelic: true,
                pitch_semitones: 12.0,
                speed: 1.5,
                target_size_mb: Some(10.0),
                gif_width: Some(480),
                denoise: true,
                ..Default::default()
            },
        }
    }

    #[test]
    fn conta_a_edicao_e_os_efeitos_juntos() {
        let r = pedido("mp4").resumo();
        assert_eq!(r.titulo(), "Edição + efeitos + até 10 MB");
        assert_eq!(r.velocidade, Some(1.5));
        assert_eq!(
            r.lista(),
            "Gráfico de velocidade com tom, Corte de 0:02,0 a 0:10,5, Velocidade 1,5×, \
             Tom +12, SHITPOST 100%, Psicodélico 50%, Menos ruído"
        );
        assert_eq!(
            r.completo().lines().last(),
            Some("Sai em MP4"),
            "{}",
            r.completo()
        );
    }

    /// O aviso só fala do que o formato aceita.
    #[test]
    fn nao_promete_o_que_o_formato_nao_leva() {
        let gif = pedido("gif").resumo();
        assert_eq!(gif.limite, None);
        assert!(!gif.lista().contains("Tom"), "{}", gif.lista());
        assert!(!gif.lista().contains("com tom"), "{}", gif.lista());
        assert!(gif.lista().contains("Largura 480 px"), "{}", gif.lista());
        let mp3 = pedido("mp3").resumo();
        assert!(mp3.lista().contains("Tom +12") && mp3.lista().contains("SHITPOST"));
        assert!(!mp3.lista().contains("ruído"), "{}", mp3.lista());
        assert_eq!(mp3.limite, None);
        let foto = Pedido {
            tipo: MediaKind::Image,
            edicao: None,
            ..pedido("png")
        };
        assert_eq!(foto.resumo().lista(), "SHITPOST 100%, Menos ruído");
        let nada = Pedido {
            tipo: MediaKind::Video,
            formato: "webm".into(),
            edicao: None,
            opcoes: Default::default(),
        };
        assert!(nada.resumo().vazio());
        let so_limite = Pedido {
            opcoes: ConvertOptions {
                target_size_mb: Some(9.5),
                ..Default::default()
            },
            ..nada
        };
        assert_eq!(so_limite.resumo().titulo(), "Até 9,5 MB");
    }
}
