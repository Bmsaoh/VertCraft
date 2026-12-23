//! Receitas prontas: o que a pessoa quer fazer, em vez de quais opções
//! mexer. Cada tipo de mídia mostra só as que servem para ele. Aqui mora
//! só a escolha; quem executa é a conversão ou a edição de sempre.
use crate::{detect_kind, ConvertOptions, EditOptions, MediaKind, Quality, SocialPreset};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReceitaPronta {
    /// Vídeo com no máximo tantos MB.
    Ate(u32),
    Vertical,
    GifLeve,
    SoAudio,
    SemSom,
    ImagemLeve,
    FotoComum,
    AudioLeve,
    VolumeNivelado,
}

use ReceitaPronta::*;

/// Receitas que fazem sentido para o tipo, na ordem em que aparecem.
pub fn receitas_para(tipo: MediaKind) -> &'static [ReceitaPronta] {
    match tipo {
        MediaKind::Video => &[Ate(10), Ate(16), Vertical, GifLeve, SoAudio, SemSom],
        MediaKind::Image => &[ImagemLeve, FotoComum],
        MediaKind::Audio => &[AudioLeve, VolumeNivelado],
        MediaKind::Unknown => &[],
    }
}

/// Todas, sem repetir, na ordem das telas.
pub fn todas() -> impl Iterator<Item = ReceitaPronta> {
    [MediaKind::Video, MediaKind::Image, MediaKind::Audio]
        .into_iter()
        .flat_map(|t| receitas_para(t).iter().copied())
}

impl ReceitaPronta {
    /// Nome estável para CLI, MCP e receitas salvas. Não muda com a tela.
    pub fn id(&self) -> &'static str {
        match self {
            Ate(10) => "up-to-10mb",
            Ate(_) => "up-to-16mb",
            Vertical => "vertical",
            GifLeve => "light-gif",
            SoAudio => "audio-only",
            SemSom => "no-sound",
            ImagemLeve => "light-image",
            FotoComum => "common-photo",
            AudioLeve => "light-audio",
            VolumeNivelado => "even-volume",
        }
    }

    pub fn de_id(id: &str) -> Option<Self> {
        todas().find(|r| r.id() == id)
    }

    /// Tipo de mídia que a receita aceita.
    pub fn tipo(&self) -> MediaKind {
        [MediaKind::Video, MediaKind::Image, MediaKind::Audio]
            .into_iter()
            .find(|t| receitas_para(*t).contains(self))
            .unwrap_or(MediaKind::Unknown)
    }

    pub fn nome(&self) -> String {
        match self {
            Ate(mb) => format!("Até {mb} MB"),
            Vertical => "Vertical 9:16".into(),
            GifLeve => "GIF leve".into(),
            SoAudio => "Só o áudio".into(),
            SemSom => "Sem som".into(),
            ImagemLeve => "Imagem leve".into(),
            FotoComum => "Foto comum".into(),
            AudioLeve => "Áudio leve".into(),
            VolumeNivelado => "Volume nivelado".into(),
        }
    }

    pub fn dica(&self) -> &'static str {
        match self {
            Ate(10) => "Cabe no Discord grátis",
            Ate(_) => "Bom para o WhatsApp",
            Vertical => "Reels, Shorts e TikTok",
            GifLeve => "480 px, 12 quadros/s",
            SoAudio => "Tira o som em MP3",
            SemSom => "Rápido, não refaz a imagem",
            ImagemLeve => "WebP com até 1920 px",
            FotoComum => "JPG sem localização",
            AudioLeve => "MP3 de 128 kbps",
            VolumeNivelado => "Nem baixo, nem estourado",
        }
    }

    /// Extensão da saída para esta origem.
    pub fn formato(&self, entrada: &Path) -> &'static str {
        let ext = entrada
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match self {
            Ate(_) | Vertical => "mp4",
            GifLeve => "gif",
            SoAudio | AudioLeve => "mp3",
            ImagemLeve => "webp",
            FotoComum => "jpg",
            // Só copia a imagem: fica no mesmo tipo de arquivo, que com
            // certeza aceita o codec dela.
            SemSom => match ext.as_str() {
                "webm" => "webm",
                "mov" => "mov",
                "mp4" | "m4v" => "mp4",
                _ => "mkv",
            },
            VolumeNivelado => match ext.as_str() {
                "wav" => "wav",
                "flac" => "flac",
                "ogg" | "oga" => "ogg",
                "m4a" | "aac" => "m4a",
                _ => "mp3",
            },
        }
    }

    /// As opções da fila com a receita por cima.
    pub fn opcoes(&self, fila: ConvertOptions) -> ConvertOptions {
        let mut o = fila;
        match self {
            Ate(mb) => o.target_size_mb = Some(f64::from(*mb)),
            Vertical => o.social = SocialPreset::Vertical9x16,
            GifLeve => {
                o.gif_width = Some(480);
                o.fps = Some(12);
            }
            ImagemLeve | FotoComum => {
                o.image_width = Some(1920);
                o.strip_metadata = true;
                if *self == ImagemLeve {
                    o.quality = Quality::Medium;
                }
            }
            AudioLeve => o.audio_bitrate_kbps = Some(128),
            VolumeNivelado => o.loudnorm = true,
            SoAudio | SemSom => {}
        }
        o
    }

    /// Receitas que são edição, sem refazer a imagem.
    pub fn edicao(&self) -> Option<EditOptions> {
        (*self == SemSom).then(|| EditOptions {
            mute: true,
            ..Default::default()
        })
    }

    /// Serve para este arquivo? Quem já cabe no limite não precisa ser
    /// refeito, e refazer só tiraria qualidade.
    pub fn serve(&self, entrada: &Path, bytes: u64) -> bool {
        receitas_para(detect_kind(entrada)).contains(self)
            && match self {
                Ate(mb) => bytes > u64::from(*mb) * 1_000_000,
                _ => true,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_tipo_so_mostra_o_que_serve() {
        for (arquivo, tipo) in [
            ("a.mp4", MediaKind::Video),
            ("a.png", MediaKind::Image),
            ("a.wav", MediaKind::Audio),
        ] {
            let lista = receitas_para(tipo);
            assert!(!lista.is_empty() && lista.len() <= 6);
            for r in lista {
                assert!(r.serve(Path::new(arquivo), 50_000_000), "{r:?}");
            }
        }
        assert!(!SoAudio.serve(Path::new("a.png"), 1));
        assert!(receitas_para(MediaKind::Unknown).is_empty());
    }

    #[test]
    fn ids_vao_e_voltam_sem_repetir() {
        let ids: Vec<_> = todas().map(|r| r.id()).collect();
        for r in todas() {
            assert_eq!(ReceitaPronta::de_id(r.id()), Some(r));
            assert_eq!(ids.iter().filter(|i| **i == r.id()).count(), 1);
            assert!(r
                .id()
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        }
        assert_eq!(ids.len(), 10);
        assert_eq!(ReceitaPronta::de_id("up-to-99mb"), None);
        assert_eq!(GifLeve.tipo(), MediaKind::Video);
        assert_eq!(FotoComum.tipo(), MediaKind::Image);
    }

    #[test]
    fn quem_ja_cabe_no_limite_fica_como_esta() {
        let video = Path::new("a.mp4");
        assert!(!Ate(10).serve(video, 3_900_000));
        assert!(!Ate(10).serve(video, 10_000_000));
        assert!(Ate(10).serve(video, 10_000_001));
    }

    #[test]
    fn receita_soma_aos_efeitos_da_fila() {
        let fila = ConvertOptions {
            speed: 1.25,
            quality: Quality::High,
            ..Default::default()
        };
        let o = Ate(10).opcoes(fila);
        assert_eq!(o.target_size_mb, Some(10.0));
        assert_eq!((o.speed, o.quality), (1.25, Quality::High));
        assert_eq!(SoAudio.opcoes(fila), fila);
    }

    #[test]
    fn formatos_seguem_a_origem_quando_precisa() {
        assert_eq!(SemSom.formato(Path::new("a.WEBM")), "webm");
        assert_eq!(SemSom.formato(Path::new("a.avi")), "mkv");
        assert_eq!(VolumeNivelado.formato(Path::new("a.flac")), "flac");
        assert_eq!(VolumeNivelado.formato(Path::new("a.wma")), "mp3");
        assert!(SemSom.edicao().is_some_and(|e| e.mute && !e.precise));
        assert!(Ate(10).edicao().is_none());
    }
}
