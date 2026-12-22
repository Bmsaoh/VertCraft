use super::*;

fn segundos(s: &str) -> Result<Option<f64>, ()> {
    if s.trim().is_empty() {
        return Ok(None);
    }
    s.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.)
        .map(Some)
        .ok_or(())
}
fn campo(ui: &mut Ui, v: &mut String, hint: &str) {
    ui.add(
        TextEdit::singleline(v)
            .desired_width(118.)
            .hint_text(hint)
            .margin(Margin::symmetric(10, 8)),
    );
}
impl Studio {
    pub(super) fn banner_link(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 18, PAINEL);
        borda(&p, r, 18, BORDA);
        let x = r.left() + 24.;
        let y = r.center().y;
        texto(&p, x, y - 46., "Baixar por link", titulo(22.), TEXTO);
        let mut campo =
            ui.new_child(UiBuilder::new().max_rect(caixa(x, y - 18., r.width() - 382., 40.)));
        let resp = campo.add(
            TextEdit::singleline(&mut self.url)
                .desired_width(f32::INFINITY)
                .hint_text("Cole o link do vídeo aqui")
                .margin(Margin::symmetric(14, 10)),
        );
        if resp.changed() {
            self.previa = None;
        }
        let b = caixa(r.right() - 342., y - 19., 128., 40.);
        if botao(
            ui,
            "modo",
            b,
            "",
            if self.mp3 {
                "Áudio · MP3"
            } else {
                "Vídeo · MP4"
            },
            Tipo::Normal,
            true,
        )
        .on_hover_text("Alternar entre vídeo e áudio")
        .clicked()
        {
            self.mp3 = !self.mp3;
        }
        let pendentes =
            self.itens.iter().any(|i| i.estado == Estado::Espera) && !self.demo && !self.rodando;
        let rotulo = if self.consultando {
            "Analisando…"
        } else if self.previa.is_some() {
            if pendentes {
                "Adicionar à fila"
            } else {
                "Baixar"
            }
        } else {
            "Analisar link"
        };
        let acao = botao(
            ui,
            "baixar",
            caixa(r.right() - 202., y - 19., 178., 40.),
            "download",
            rotulo,
            Tipo::Acao,
            !self.consultando && !self.url.trim().is_empty(),
        );
        if acao.clicked()
            || (!self.consultando && resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        {
            if self.previa.is_some() {
                self.baixar();
            } else {
                self.analisar(ui.ctx());
            }
        }
        let sub = if let Some(info) = &self.previa {
            let q = info
                .heights
                .iter()
                .take(5)
                .map(|n| format!("{n}p"))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{}  •  {}   {}   •  Melhor qualidade disponível",
                info.title,
                info.duration_label(),
                q
            )
        } else {
            "Um link por vez. O download entra na mesma fila dos arquivos locais.".to_string()
        };
        curto(&p, x, y + 44., r.width() - 48., &sub, fonte(14.), APOIO);
    }
    pub(super) fn paineis(&mut self, ctx: &Context) {
        let Some(tela) = self.modal else { return };
        let titulo_painel = match tela {
            Painel::Efeitos => "Efeitos",
            Painel::Edicao => "Edição rápida",
            Painel::Ajustes => "Configurações",
            Painel::Erro => "Atenção",
            Painel::Formato(_) => "Converter para",
            Painel::Qualidade => "Qualidade",
            Painel::Lote => "Formato em lote",
        };
        let frame = Frame::new()
            .fill(PAINEL)
            .stroke(Stroke::new(1.0_f32, BORDA))
            .corner_radius(18)
            .inner_margin(23);
        let mut fechar = false;
        let m = Modal::new(Id::new(("janela", tela)))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(175))
            .show(ctx, |ui| {
                self.conteudo(ui, tela, titulo_painel, &mut fechar)
            });
        if fechar || m.should_close() {
            self.modal = None;
        }
    }
    fn conteudo(&mut self, ui: &mut Ui, tela: Painel, titulo_painel: &str, concluir: &mut bool) {
        let mut fechar = false;
        ui.set_width(430.);
        let (r, _) = ui.allocate_exact_size(vec2(430., 35.), Sense::hover());
        texto(
            ui.painter(),
            r.left(),
            r.center().y,
            titulo_painel,
            titulo(22.),
            TEXTO,
        );
        if botao(
            ui,
            "sair",
            caixa(r.right() - 34., r.top(), 34., 34.),
            "x",
            "",
            Tipo::Leve,
            true,
        )
        .clicked()
        {
            fechar = true;
        }
        ui.add_space(2.);
        match tela {
            Painel::Efeitos => {
                ScrollArea::vertical().max_height(540.).show(ui, |ui| {
                ui.label(
                    RichText::new("Para itens locais em espera, exceto vídeos em edição.")
                        .color(APOIO)
                        .size(14.),
                );
                ui.horizontal(|ui| {
                    if ui.button("Nightcore").clicked() {
                        self.rascunho.speed = 1.25;
                        self.rascunho.pitch_semitones = 4.;
                    }
                    if ui.button("Daycore").clicked() {
                        self.rascunho.speed = 0.85;
                        self.rascunho.pitch_semitones = -3.;
                    }
                    if ui.button("Restaurar").clicked() {
                        self.rascunho = ConvertOptions {
                            quality: self.opcoes.quality,
                            strip_metadata: self.opcoes.strip_metadata,
                            ..Default::default()
                        };
                    }
                });
                controle(
                    ui,
                    "Velocidade",
                    &mut self.rascunho.speed,
                    0.25,
                    4.,
                    0.05,
                    "×",
                );
                controle(
                    ui,
                    "Tom",
                    &mut self.rascunho.pitch_semitones,
                    -12.,
                    12.,
                    1.,
                    " st",
                );
                let mut nivel = self.rascunho.shitpost as f64;
                controle(ui, "SHITPOST", &mut nivel, 0., 100., 1., "%");
                self.rascunho.shitpost = nivel as u32;
                ui.label(RichText::new("Deixa a imagem pixelada e o áudio estourado de propósito. Comece com o volume baixo.").size(13.).color(APOIO));
                chave(
                    ui,
                    "Psicodélico · cores em movimento",
                    &mut self.rascunho.psychedelic,
                );
                chave(ui, "Reproduzir ao contrário", &mut self.rascunho.reverse);
                ui.horizontal(|ui| {
                    ui.label("Áudio");
                    ComboBox::from_id_salt("filtro")
                        .selected_text(self.rascunho.audio_filter.label())
                        .width(235.)
                        .show_ui(ui, |ui| {
                            for v in [
                                AudioFilter::None,
                                AudioFilter::BassBoost,
                                AudioFilter::Muffled,
                                AudioFilter::Radio,
                                AudioFilter::Echo,
                            ] {
                                ui.selectable_value(&mut self.rascunho.audio_filter, v, v.label());
                            }
                        });
                });
                ui.separator();
                ui.label(RichText::new("Avançado").font(forte(16.)));
                let mut piorar = self.rascunho.worsen as f64;
                controle(ui, "Piorar qualidade", &mut piorar, 0., 100., 1., "%");
                self.rascunho.worsen = piorar as u32;
                chave(ui, "Reduzir ruído", &mut self.rascunho.denoise);
                chave(ui, "Nitidez", &mut self.rascunho.sharpen);
                chave(ui, "Normalizar volume", &mut self.rascunho.loudnorm);
                chave(ui, "Espelhar horizontal", &mut self.rascunho.flip_horizontal);
                chave(ui, "Espelhar vertical", &mut self.rascunho.flip_vertical);
                ui.horizontal(|ui| {
                    ui.label("Girar");
                    ComboBox::from_id_salt("girar")
                        .selected_text(format!("{}°", self.rascunho.rotate_degrees))
                        .width(120.)
                        .show_ui(ui, |ui| {
                            for g in [0, 90, 180, 270] {
                                ui.selectable_value(
                                    &mut self.rascunho.rotate_degrees,
                                    g,
                                    format!("{g}°"),
                                );
                            }
                        });
                    ui.label("Social");
                    ComboBox::from_id_salt("social")
                        .selected_text(self.rascunho.social.label())
                        .width(190.)
                        .show_ui(ui, |ui| {
                            for v in [
                                SocialPreset::None,
                                SocialPreset::Vertical9x16,
                                SocialPreset::Square1x1,
                                SocialPreset::Wide16x9,
                            ] {
                                ui.selectable_value(&mut self.rascunho.social, v, v.label());
                            }
                        });
                });
                let mut alvo = self.rascunho.target_size_mb.unwrap_or(0.);
                controle(ui, "Tamanho alvo", &mut alvo, 0., 100., 0.5, " MB");
                self.rascunho.target_size_mb = (alvo > 0.).then_some(alvo);
                ui.horizontal(|ui| {
                    if ui.button("Discord · 10 MB").clicked() {
                        self.rascunho.target_size_mb = Some(10.);
                    }
                    if ui.button("WhatsApp · 16 MB").clicked() {
                        self.rascunho.target_size_mb = Some(16.);
                    }
                    if ui.button("Sem alvo").clicked() {
                        self.rascunho.target_size_mb = None;
                    }
                });
                ui.label(RichText::new("Tamanho alvo 0 = desligado. O bitrate é calculado pela duração.").size(13.).color(APOIO));
                for (rotulo, campo, maximo, passo, sufixo) in [
                    ("Largura imagem", &mut self.rascunho.image_width, 3840., 10., " px"),
                    ("Altura vídeo", &mut self.rascunho.video_height, 2160., 10., " px"),
                    ("FPS", &mut self.rascunho.fps, 120., 1., " fps"),
                    ("Largura GIF", &mut self.rascunho.gif_width, 1280., 10., " px"),
                    ("Bitrate áudio", &mut self.rascunho.audio_bitrate_kbps, 320., 8., " kbps"),
                ] {
                    let mut v = campo.unwrap_or(0) as f64;
                    controle(ui, rotulo, &mut v, 0., maximo, passo, sufixo);
                    *campo = (v > 0.).then_some(v as u32);
                }
                ui.label(RichText::new("Nos controles acima, 0 = automático, sem limite.").size(13.).color(APOIO));
                });
                if acao_modal(ui, "Aplicar efeitos", true) {
                    self.opcoes = self.rascunho;
                    fechar = true;
                }
            }
            Painel::Edicao => {
                ui.label(RichText::new("Vídeos locais em espera sairão em MP4, sem os efeitos da fila. Para remover a edição, limpe os campos e aplique.").size(14.).color(APOIO));
                ui.horizontal(|ui| {
                    ui.label("De");
                    campo(ui, &mut self.inicio, "Início (s)");
                    ui.label("até");
                    campo(ui, &mut self.fim, "Fim (s)");
                });
                let ini = segundos(&self.inicio);
                let fim = segundos(&self.fim);
                let ok = ini.is_ok()
                    && fim.is_ok()
                    && fim
                        .unwrap_or(None)
                        .is_none_or(|f| f > ini.unwrap_or(None).unwrap_or(0.));
                if !ok {
                    ui.colored_label(ERRO, "Use segundos positivos e um fim maior que o início.");
                }
                chave(ui, "Corte preciso · demora mais", &mut self.corte.precise);
                chave(ui, "Remover áudio", &mut self.corte.mute);
                if self.corte.mute {
                    self.corte.replace_audio = None;
                }
                if let Some(arq) = self.corte.replace_audio.as_ref() {
                    let label = arq
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    let (area, _) = ui.allocate_exact_size(vec2(430., 34.), Sense::hover());
                    curto(
                        ui.painter(),
                        area.left(),
                        area.center().y,
                        366.,
                        &label,
                        forte(14.),
                        LILAS,
                    );
                    if botao(
                        ui,
                        "tirar",
                        caixa(area.right() - 36., area.top(), 34., 34.),
                        "x",
                        "",
                        Tipo::Leve,
                        true,
                    )
                    .clicked()
                    {
                        self.corte.replace_audio = None;
                    }
                    controle(
                        ui,
                        "Atraso",
                        &mut self.corte.audio_offset_secs,
                        0.,
                        10.,
                        0.05,
                        " s",
                    );
                    controle(
                        ui,
                        "Volume",
                        &mut self.corte.audio_volume,
                        0.05,
                        2.,
                        0.05,
                        "×",
                    );
                    chave(
                        ui,
                        "Manter o original baixo",
                        &mut self.corte.keep_original_quiet,
                    );
                    ui.label(
                        RichText::new("Uma faixa curta pode encurtar o vídeo. Confira a duração.")
                            .size(13.)
                            .color(AVISO),
                    );
                } else if ui
                    .add_enabled(!self.corte.mute, Button::new("Escolher outro áudio"))
                    .clicked()
                {
                    if let Some(a) = rfd::FileDialog::new()
                        .add_filter("Áudio", &["mp3", "wav", "m4a", "flac", "ogg"])
                        .pick_file()
                    {
                        self.corte.replace_audio = Some(a);
                        self.corte.audio_volume = 1.;
                        self.corte.audio_offset_secs = 0.;
                        self.corte.keep_original_quiet = false;
                    }
                }
                if acao_modal(ui, "Aplicar edição", ok) {
                    self.corte.trim_start = ini.unwrap();
                    self.corte.trim_end = fim.unwrap();
                    self.edicao = self.corte.clone();
                    fechar = true;
                }
            }
            Painel::Ajustes => {
                ui.label(RichText::new("Preferências salvas neste computador").color(APOIO));
                ui.horizontal(|ui| {
                    if ui.button("Escolher pasta").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            self.nova_pasta = p;
                        }
                    }
                    let nome = self
                        .nova_pasta
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    ui.add(Label::new(nome).truncate());
                });
                chave(
                    ui,
                    "Remover metadados ao converter",
                    &mut self.rascunho.strip_metadata,
                );
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Motores de mídia").font(forte(16.)));
                    if ui.button("Localizar motores").clicked() {
                        if let Some(d) = rfd::FileDialog::new().pick_folder() {
                            selecionar_motores(Some(d));
                        }
                    }
                    if pasta_motores().is_some() && ui.button("Usar padrão").clicked() {
                        selecionar_motores(None);
                    }
                });
                for (a, b) in [
                    ("ffmpeg", "FFmpeg"),
                    ("ffprobe", "ffprobe"),
                    ("yt-dlp", "yt-dlp"),
                ] {
                    let encontrado = if a == "yt-dlp" {
                        find_ytdlp().is_some()
                    } else {
                        find_tool(a).is_some()
                    };
                    let (area, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
                    texto(
                        ui.painter(),
                        area.left(),
                        area.center().y,
                        b,
                        fonte(14.),
                        TEXTO,
                    );
                    ui.painter().text(
                        area.right_center(),
                        Align2::RIGHT_CENTER,
                        if encontrado { "Encontrado" } else { "Ausente" },
                        forte(14.),
                        if encontrado { OK } else { AVISO },
                    );
                }
                ui.label(RichText::new("Opcional: escolha a pasta dos executáveis para usar motores específicos. Sem escolha, vale o motor embutido, a cópia atualizável do yt-dlp na sua pasta e o PATH. A escolha fica salva.").size(13.).color(APOIO));
                ui.horizontal(|ui| {
                    let rotulo = if self.atualizando {
                        "Atualizando yt-dlp…"
                    } else {
                        "Atualizar yt-dlp"
                    };
                    if ui
                        .add_enabled(!self.atualizando, Button::new(rotulo))
                        .clicked()
                    {
                        let ctx = ui.ctx().clone();
                        self.atualizar_ytdlp(&ctx);
                    }
                    ui.label(
                        RichText::new("Atualiza a cópia na sua pasta, sem tocar na do programa.")
                            .size(13.)
                            .color(APOIO),
                    );
                });
                if acao_modal(ui, "Salvar", true) {
                    self.pasta = self.nova_pasta.clone();
                    self.opcoes = self.rascunho;
                    fechar = true;
                }
            }
            Painel::Erro => {
                ScrollArea::vertical().max_height(250.).show(ui, |ui| {
                    ui.label(&self.mensagem);
                });
                if acao_modal(ui, "Entendi", true) {
                    fechar = true;
                }
            }
            Painel::Qualidade => {
                for (q, rot) in [
                    (Quality::High, "Alta"),
                    (Quality::Medium, "Equilibrada"),
                    (Quality::Low, "Leve · arquivo menor"),
                ] {
                    if ui.selectable_label(self.opcoes.quality == q, rot).clicked() {
                        self.opcoes.quality = q;
                        fechar = true;
                    }
                }
            }
            Painel::Formato(_) | Painel::Lote => {
                let candidatos = |i: &Item| {
                    i.estado == Estado::Espera
                        && i.link.is_none()
                        && !(i.tipo == MediaKind::Video && self.edicao.is_active())
                        && match tela {
                            Painel::Formato(id) => i.id == id,
                            _ => true,
                        }
                };
                if tela == Painel::Lote {
                    ui.label(
                        RichText::new("Só altera os itens compatíveis em espera.").color(APOIO),
                    );
                }
                let mut nenhum = true;
                ui.horizontal_wrapped(|ui| {
                    for fmt in [
                        "mp4", "mkv", "mov", "webm", "gif", "png", "jpg", "bmp", "webp", "mp3",
                        "m4a", "wav", "ogg", "flac",
                    ] {
                        let compativel =
                            |i: &Item| candidatos(i) && output_formats(i.tipo).contains(&fmt);
                        if self.itens.iter().any(compativel) {
                            nenhum = false;
                            if ui.button(fmt.to_uppercase()).clicked() {
                                for i in self.itens.iter_mut().filter(|i| compativel(i)) {
                                    i.formato = fmt.into();
                                }
                                fechar = true;
                            }
                        }
                    }
                });
                if nenhum {
                    ui.label("Termine ou remova a edição para mudar a saída.");
                }
            }
        }
        *concluir = fechar;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tempo_pt_br() {
        assert_eq!(segundos("4,25"), Ok(Some(4.25)));
        assert_eq!(segundos(""), Ok(None));
        assert!(segundos("-2").is_err());
        assert!(segundos("NaN").is_err());
    }
}
