use super::*;

/// Lê "4,5", "4.5" ou "1:05,5". Vazio é "sem valor".
fn segundos(s: &str) -> Result<Option<f64>, ()> {
    if s.trim().is_empty() {
        return Ok(None);
    }
    let mut total = 0.0;
    for parte in s.trim().split(':') {
        let valor: f64 = parte.trim().replace(',', ".").parse().map_err(|_| ())?;
        if !valor.is_finite() || valor < 0. || parte.trim().starts_with('-') {
            return Err(());
        }
        total = total * 60. + valor;
    }
    Ok(Some(total))
}
fn campo(ui: &mut Ui, v: &mut String, hint: &str) {
    ui.add(
        TextEdit::singleline(v)
            .desired_width(94.)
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
            ui.new_child(UiBuilder::new().max_rect(caixa(x, y - 18., r.width() - 450., 40.)));
        let resp = campo.add(
            TextEdit::singleline(&mut self.url)
                .desired_width(f32::INFINITY)
                .hint_text("Cole o link do vídeo aqui")
                .margin(Margin::symmetric(14, 10)),
        );
        if resp.changed() {
            self.previa = None;
            let colou = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_))));
            self.analisar_colado = colou && link_valido(self.url.trim());
        }
        seletor_video_audio(
            ui,
            caixa(r.right() - 410., y - 19., 196., 40.),
            &mut self.mp3,
        );
        if self.previa.is_some() {
            let mut parte = self.modal == Some(Painel::Trecho);
            alternador(
                ui,
                "quanto",
                caixa(r.right() - 410., y - 58., 386., 32.),
                &mut parte,
                [
                    ("Inteiro", "Baixar do começo ao fim"),
                    ("Apenas trecho", "Escolher o início e o fim antes de baixar"),
                ],
            );
            if parte && self.modal.is_none() {
                let ctx = ui.ctx().clone();
                self.abrir_trecho(&ctx);
            }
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
                self.baixar(None);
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
                "{}  •  {}{}  •  Melhor qualidade disponível",
                info.title,
                info.duration_label(),
                if q.is_empty() {
                    q
                } else {
                    format!("  •  {q}")
                }
            )
        } else {
            "Um link por vez. O download entra na mesma fila dos arquivos locais.".to_string()
        };
        curto(&p, x, y + 44., r.width() - 48., &sub, fonte(14.), APOIO);
    }
    pub(super) fn paineis(&mut self, ctx: &Context) {
        let Some(tela) = self.modal else { return };
        let cheia = self.reprodutor.as_ref().is_some_and(|p| p.tela_cheia);
        // Em tela cheia, Esc volta para a janela em vez de fechar.
        if cheia && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if let Some(previa) = &mut self.reprodutor {
                previa.definir_tela_cheia(ctx, false);
            }
        }
        let editor = matches!(tela, Painel::Editor(_));
        let frame = if cheia {
            Frame::NONE.fill(cor(0x05070B))
        } else {
            Frame::new()
                .fill(PAINEL)
                .stroke(Stroke::new(1.0_f32, BORDA))
                .corner_radius(18)
                .inner_margin(if editor { 14 } else { 23 })
        };
        let mut fechar = false;
        let m = Modal::new(Id::new(("janela", tela)))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(175))
            .show(ctx, |ui| {
                if cheia {
                    let r = ctx.screen_rect();
                    let (area, _) = ui.allocate_exact_size(r.size(), Sense::hover());
                    if let Some(previa) = &mut self.reprodutor {
                        previa.desenhar(ui, area, None);
                    }
                } else if editor {
                    self.painel_editor(ui, &mut fechar);
                } else {
                    self.conteudo(ui, tela, &mut fechar);
                }
            });
        if fechar || (!cheia && self.modal == Some(tela) && m.should_close()) {
            if let Some(previa) = &mut self.reprodutor {
                previa.definir_tela_cheia(ctx, false);
            }
            self.fechar_previas();
            // Uma ação do painel pode ter aberto outro (um aviso, por exemplo).
            if self.modal == Some(tela) {
                self.modal = None;
            }
        }
    }
    fn painel_editor(&mut self, ui: &mut Ui, fechar: &mut bool) {
        // Quase a janela toda, até um tamanho confortável de olhar.
        let tela = ui.ctx().screen_rect().size() - vec2(52., 52.);
        let (area, _) = ui.allocate_exact_size(tela.min(vec2(1560., 1020.)), Sense::hover());
        // O aviso conta a edição como está agora, ainda sem fechar.
        let resumo = self.editor.as_ref().and_then(|editor| {
            let item = self.itens.iter().find(|i| i.id == editor.item_id)?;
            let mut pedido = self.pedido_com(item, editor.edicao());
            if !item.escolheu {
                pedido.formato = "mp4".into();
            }
            Some(pedido.resumo())
        });
        let (Some(editor), Some(resumo)) = (&mut self.editor, resumo) else {
            *fechar = true;
            return;
        };
        let id = editor.item_id;
        match editor.desenhar(ui, area, &resumo) {
            editor::Acao::Nada => {}
            editor::Acao::Fechar => *fechar = true,
            editor::Acao::Exportar => self.exportar_do_editor(id),
        }
    }
    fn conteudo(&mut self, ui: &mut Ui, tela: Painel, concluir: &mut bool) {
        let mut fechar = false;
        let janela = ui.ctx().screen_rect().size();
        // Altura que sobra para o miolo: fora a margem, o título e o botão.
        let miolo_h = janela.y - 48. - 46. - 47.;
        let (titulo_painel, largura) = match tela {
            Painel::Efeitos => ("Efeitos", 820.),
            Painel::Edicao => ("Edição rápida", 1080.),
            Painel::Ajustes => ("Configurações", 560.),
            Painel::Erro => ("Atenção", 460.),
            Painel::Formato(_) => ("O que fazer", 640.),
            Painel::Qualidade => ("Qualidade", 430.),
            Painel::Lote => ("O que fazer com a fila", 640.),
            Painel::Previa(_) => ("Prévia", 1080.),
            Painel::Trecho => ("Apenas trecho", 760.),
            Painel::Editor(_) => ("Editor rápido", 1080.),
            Painel::Atualizacao => ("Atualização", 460.),
        };
        let largura_modal = f32::min(largura, janela.x - 94.);
        ui.set_width(largura_modal);
        let (r, _) = ui.allocate_exact_size(vec2(largura_modal, 35.), Sense::hover());
        let p = ui.painter();
        texto(p, r.left(), r.center().y, titulo_painel, titulo(22.), TEXTO);
        let sair = caixa(r.right() - 34., r.top(), 34., 34.);
        // Qual arquivo está na tela.
        let nome = match tela {
            Painel::Previa(id) | Painel::Formato(id) => self.itens.iter().find(|i| i.id == id),
            Painel::Edicao => self.itens.iter().find(|i| video_em_espera(i)),
            _ => None,
        }
        .map(|i| i.nome.clone())
        .or_else(|| {
            let info = self.previa.as_ref()?;
            (tela == Painel::Trecho).then(|| info.title.clone())
        });
        if let Some(nome) = nome {
            let x = r.left()
                + match tela {
                    Painel::Edicao => 158.,
                    Painel::Trecho => 176.,
                    Painel::Formato(_) => 140.,
                    _ => 88.,
                };
            let w = sair.left() - x - 12.;
            curto(p, x, r.center().y + 1., w, &nome, fonte(14.), APOIO);
        }
        if botao(ui, "sair", sair, "x", "", Tipo::Leve, true)
            .on_hover_text("Fechar (Esc)")
            .clicked()
        {
            fechar = true;
        }
        ui.add_space(2.);
        match tela {
            Painel::Previa(_) => {
                if let Some(previa) = &mut self.reprodutor {
                    let tam = vec2(largura_modal, miolo_h.clamp(320., 700.));
                    let (area, _) = ui.allocate_exact_size(tam, Sense::hover());
                    previa.desenhar(ui, area, None);
                }
            }
            Painel::Trecho => fechar |= self.painel_trecho(ui, vec2(largura_modal, miolo_h)),
            Painel::Editor(_) => {}
            Painel::Atualizacao => {
                if let Some(release) = self.atualizacao.clone() {
                    ui.label(
                        RichText::new(format!(
                            "Atualização disponível: v{} (você está na v{})",
                            release.versao,
                            atualizacao::VERSAO_ATUAL
                        ))
                        .font(forte(16.)),
                    );
                    let primeira_linha = release
                        .notas
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty() && !l.starts_with('#'))
                        .unwrap_or("Novidades e correções.")
                        .chars()
                        .take(140)
                        .collect::<String>();
                    ui.label(RichText::new(primeira_linha).color(APOIO).size(14.));
                    ui.label(RichText::new("Baixa, confere o hash, instala aqui e reinicia. Sem baixar nada na mão.").color(APOIO).size(13.));
                    if let Some(p) = self.baixando_update {
                        ui.add(ProgressBar::new(p).show_percentage().desired_width(430.));
                        if ui.button("Cancelar").clicked() {
                            self.update_cancel
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    } else {
                        ui.horizontal(|ui| {
                            if ui.button("Atualizar").clicked() {
                                let ctx = ui.ctx().clone();
                                self.aplicar_atualizacao(&ctx);
                            }
                            if ui.button("Agora não").clicked() {
                                fechar = true;
                            }
                        });
                    }
                } else {
                    ui.label("Nenhuma atualização disponível agora.");
                }
            }
            Painel::Efeitos => fechar |= self.painel_efeitos(ui, miolo_h),
            Painel::Edicao => fechar |= self.painel_edicao(ui, vec2(largura_modal, miolo_h)),
            Painel::Ajustes => fechar |= self.painel_ajustes(ui, miolo_h),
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
                fechar |= self.receitas_prontas(ui, tela, miolo_h - 190.);
                let candidatos = |i: &Item| {
                    i.estado == Estado::Espera
                        && (i.link.is_none() || tela != Painel::Lote)
                        && match tela {
                            Painel::Formato(id) => i.id == id,
                            _ => true,
                        }
                };
                secao(ui, "Só mudar o formato");
                let mut nenhum = true;
                let mut escolha = None;
                let suportados = formatos_imagem_suportados();
                ui.horizontal_wrapped(|ui| {
                    for fmt in [
                        "mp4", "mkv", "mov", "webm", "gif", "png", "jpg", "bmp", "webp", "tiff",
                        "avif", "ico", "mp3", "m4a", "wav", "ogg", "flac",
                    ] {
                        // TIFF/AVIF/ICO só aparecem onde o motor suporta.
                        if matches!(fmt, "tiff" | "avif" | "ico") && !suportados.contains(&fmt) {
                            continue;
                        }
                        let compativel = |i: &Item| {
                            candidatos(i)
                                && match i.link {
                                    Some(_) => ["mp4", "mp3"].contains(&fmt),
                                    None => output_formats(i.tipo).contains(&fmt),
                                }
                        };
                        let alvos: Vec<u64> = self
                            .itens
                            .iter()
                            .filter(|i| compativel(i))
                            .map(|i| i.id)
                            .collect();
                        if !alvos.is_empty() {
                            nenhum = false;
                            if ui.button(fmt.to_uppercase()).clicked() {
                                escolha = Some((fmt, alvos));
                            }
                        }
                    }
                });
                if let Some((fmt, alvos)) = escolha {
                    for i in self.itens.iter_mut().filter(|i| alvos.contains(&i.id)) {
                        i.formato = fmt.into();
                        i.escolheu = true;
                        i.pronta = None;
                    }
                    fechar = true;
                }
                if nenhum {
                    ui.label("Nenhum arquivo em espera para mudar.");
                }
                let imagem = self.itens.iter().any(|i| {
                    i.tipo == MediaKind::Image && !matches!(tela, Painel::Formato(id) if id != i.id)
                });
                if imagem {
                    ui.label(RichText::new("ICO sai em no máximo 256x256, o limite do formato. TIFF e AVIF aparecem só quando o motor presente suporta.").size(13.).color(APOIO));
                }
            }
        }
        *concluir = fechar;
    }
    /// Cartões do que dá para fazer, só com o que serve para cada tipo.
    /// Num arquivo valem para ele; na fila, para todos daquele tipo.
    fn receitas_prontas(&mut self, ui: &mut Ui, tela: Painel, altura: f32) -> bool {
        let mut escolha: Option<(ReceitaPronta, Vec<u64>)> = None;
        ScrollArea::vertical()
            .id_salt("receitas")
            .max_height(altura)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for tipo in [MediaKind::Video, MediaKind::Image, MediaKind::Audio] {
                    let alvos: Vec<&Item> = self
                        .itens
                        .iter()
                        .filter(|i| {
                            i.estado == Estado::Espera
                                && i.link.is_none()
                                && i.tipo == tipo
                                && !matches!(tela, Painel::Formato(id) if id != i.id)
                        })
                        .collect();
                    if alvos.is_empty() {
                        continue;
                    }
                    if tela == Painel::Lote {
                        let nome = match (tipo, alvos.len()) {
                            (MediaKind::Video, 1) => "1 vídeo".to_string(),
                            (MediaKind::Video, n) => format!("{n} vídeos"),
                            (MediaKind::Image, 1) => "1 imagem".to_string(),
                            (MediaKind::Image, n) => format!("{n} imagens"),
                            (_, 1) => "1 áudio".to_string(),
                            (_, n) => format!("{n} áudios"),
                        };
                        secao(ui, &nome);
                    }
                    for par in receitas::receitas_para(tipo).chunks(3) {
                        let (r, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::hover());
                        let w = (r.width() - 20.) / 3.;
                        for (n, receita) in par.iter().enumerate() {
                            let r = caixa(r.left() + n as f32 * (w + 10.), r.top(), w, 54.);
                            // O tamanho de hoje não vale para o vídeo editado:
                            // em câmera lenta ele cresce.
                            let serve = alvos.iter().any(|i| {
                                let editado = self.edicao_de(i).is_some();
                                receita.serve(&i.caminho, if editado { u64::MAX } else { i.bytes })
                            });
                            let ativa = alvos.iter().all(|i| i.pronta == Some(*receita));
                            let dica = if serve {
                                receita.dica()
                            } else {
                                "Já cabe, não precisa"
                            };
                            let nome = receita.nome();
                            if cartao(ui, (tipo.label(), n, &nome), r, &nome, dica, ativa, serve) {
                                let ids = alvos.iter().map(|i| i.id).collect();
                                escolha = Some((*receita, ids));
                            }
                        }
                    }
                }
            });
        let Some((receita, ids)) = escolha else {
            return false;
        };
        for i in self.itens.iter_mut().filter(|i| ids.contains(&i.id)) {
            i.usar_receita(receita);
        }
        true
    }
    fn painel_efeitos(&mut self, ui: &mut Ui, altura: f32) -> bool {
        ScrollArea::vertical()
            .max_height(altura - 56.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add(
                    Label::new(
                        RichText::new(
                            "Valem para os itens locais em espera e entram junto com a edição de cada vídeo.",
                        )
                        .color(APOIO)
                        .size(14.),
                    )
                    .truncate(),
                );
                let colunas = if ui.available_width() > 640. { 2 } else { 1 };
                ui.spacing_mut().item_spacing.x = 34.;
                ui.columns(colunas, |c| {
                    for ui in c.iter_mut() {
                        ui.spacing_mut().item_spacing.x = 10.;
                    }
                    self.efeitos_som(&mut c[0]);
                    self.efeitos_imagem(&mut c[colunas - 1]);
                });
            });
        let ok = acao_modal(ui, "Aplicar efeitos", true);
        if ok {
            self.opcoes = self.rascunho;
        }
        ok
    }
    fn efeitos_som(&mut self, ui: &mut Ui) {
        secao(ui, "Velocidade e tom");
        ui.horizontal(|ui| {
            if ui.button("Nightcore").clicked() {
                self.rascunho.speed = 1.25;
                self.rascunho.pitch_semitones = 4.;
            }
            if ui.button("Daycore").clicked() {
                self.rascunho.speed = 0.85;
                self.rascunho.pitch_semitones = -3.;
            }
            if ui
                .button("Restaurar")
                .on_hover_text("Volta todos os efeitos ao padrão")
                .clicked()
            {
                self.rascunho = ConvertOptions {
                    quality: self.opcoes.quality,
                    strip_metadata: self.opcoes.strip_metadata,
                    ..Default::default()
                };
            }
        });
        let e = &mut self.rascunho;
        controle(ui, "Velocidade", &mut e.speed, 0.25, 4., 0.05, "×");
        controle(ui, "Tom", &mut e.pitch_semitones, -12., 12., 1., " st");
        if ui
            .add_sized(
                vec2(ui.available_width(), 36.),
                Button::new("Ouvir como vai ficar"),
            )
            .clicked()
        {
            self.ouvir_pitch(ui.ctx());
        }
        if self.pitch.as_ref().is_some_and(|(_, saida)| saida.muda()) {
            ui.label(
                RichText::new("Nenhuma saída de áudio abriu neste computador.")
                    .size(13.)
                    .color(AVISO),
            );
        }
        chave(ui, "Ouvir ao arrastar", &mut self.pitch_auto);
        // Prévia sonora com descanso enquanto arrasta velocidade ou tom.
        if self.pitch_auto {
            let atual = (self.rascunho.speed, self.rascunho.pitch_semitones);
            let mudou = self
                .pitch_ultimo
                .is_none_or(|(_, v, p)| (v - atual.0).abs() > 0.001 || (p - atual.1).abs() > 0.001);
            let descansou = self
                .pitch_ultimo
                .is_none_or(|(quando, _, _)| quando.elapsed().as_millis() > 600);
            if mudou && descansou {
                self.pitch_ultimo = Some((std::time::Instant::now(), atual.0, atual.1));
                self.ouvir_pitch(ui.ctx());
            } else if mudou {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
        secao(ui, "Som");
        let e = &mut self.rascunho;
        lista(
            ui,
            "filtro",
            "Filtro de áudio",
            &mut e.audio_filter,
            &[
                AudioFilter::None,
                AudioFilter::BassBoost,
                AudioFilter::Muffled,
                AudioFilter::Radio,
                AudioFilter::Echo,
            ]
            .map(|v| (v, v.label().to_string())),
        );
        chave(ui, "Normalizar volume", &mut e.loudnorm);
        secao(ui, "Zoeira");
        let mut nivel = e.shitpost as f64;
        controle(ui, "SHITPOST", &mut nivel, 0., 100., 1., "%");
        e.shitpost = nivel as u32;
        dica(
            ui,
            "Deixa a imagem pixelada e o áudio estourado de propósito. Comece com o volume baixo.",
        );
        let mut piorar = e.worsen as f64;
        controle(ui, "Piorar qualidade", &mut piorar, 0., 100., 1., "%");
        e.worsen = piorar as u32;
        chave(ui, "Cores girando (simples)", &mut e.cores_girando);
        chave(ui, "Psicodélico progressivo", &mut e.psychedelic);
        if e.psychedelic {
            let mut intensidade = e.psychedelic_intensity as f64;
            controle(ui, "Intensidade", &mut intensidade, 1., 100., 1., "%");
            e.psychedelic_intensity = intensidade as u32;
            dica(
                ui,
                "Começa normal e vai distorcendo tela e áudio até o fim.",
            );
        }
        chave(ui, "Reproduzir ao contrário", &mut e.reverse);
    }
    fn efeitos_imagem(&mut self, ui: &mut Ui) {
        let e = &mut self.rascunho;
        secao(ui, "Imagem");
        chave(ui, "Reduzir ruído", &mut e.denoise);
        chave(ui, "Nitidez", &mut e.sharpen);
        chave(ui, "Espelhar horizontal", &mut e.flip_horizontal);
        chave(ui, "Espelhar vertical", &mut e.flip_vertical);
        lista(
            ui,
            "girar",
            "Girar",
            &mut e.rotate_degrees,
            &[0, 90, 180, 270].map(|g| (g, format!("{g}°"))),
        );
        lista(
            ui,
            "social",
            "Formato social",
            &mut e.social,
            &[
                SocialPreset::None,
                SocialPreset::Vertical9x16,
                SocialPreset::Square1x1,
                SocialPreset::Wide16x9,
            ]
            .map(|v| (v, v.label().to_string())),
        );
        lista(
            ui,
            "upscale",
            "Ampliar com qualidade",
            &mut e.upscale_height,
            &[
                (None, "Não ampliar".to_string()),
                (Some(720), "Até 720p".to_string()),
                (Some(1080), "Até 1080p".to_string()),
                (Some(2160), "Até 4K".to_string()),
            ],
        );
        dica(
            ui,
            "Redimensiona com o melhor filtro, sem inventar detalhe. Pode demorar em vídeos longos.",
        );
        secao(ui, "Tamanho do arquivo");
        let mut alvo = e.target_size_mb.unwrap_or(0.);
        controle(ui, "Tamanho alvo", &mut alvo, 0., 100., 0.5, " MB");
        e.target_size_mb = (alvo > 0.).then_some(alvo);
        ui.horizontal_wrapped(|ui| {
            for (rotulo, valor) in [
                ("Discord 10 MB", Some(10.)),
                ("WhatsApp 16 MB", Some(16.)),
                ("Sem alvo", None),
            ] {
                if ui.button(rotulo).clicked() {
                    e.target_size_mb = valor;
                }
            }
        });
        for (rotulo, campo, maximo, passo, sufixo) in [
            ("Largura imagem", &mut e.image_width, 3840., 10., " px"),
            ("Altura vídeo", &mut e.video_height, 2160., 10., " px"),
            ("FPS", &mut e.fps, 120., 1., " fps"),
            ("Largura GIF", &mut e.gif_width, 1280., 10., " px"),
            (
                "Bitrate áudio",
                &mut e.audio_bitrate_kbps,
                320.,
                8.,
                " kbps",
            ),
        ] {
            let mut v = campo.unwrap_or(0) as f64;
            controle(ui, rotulo, &mut v, 0., maximo, passo, sufixo);
            *campo = (v > 0.).then_some(v as u32);
        }
        dica(ui, "Em zero, o programa decide sozinho e não limita nada.");
    }
    /// Mini prévia do link com dois marcadores, para baixar só uma parte.
    /// Efeitos, velocidade e curva ficam no editor, depois de baixado.
    fn painel_trecho(&mut self, ui: &mut Ui, tam: Vec2) -> bool {
        let Some(info) = &self.previa else {
            return true;
        };
        let (area, _) =
            ui.allocate_exact_size(vec2(tam.x, tam.y.clamp(320., 560.)), Sense::hover());
        let palco = Rect::from_min_max(area.min, area.max - vec2(0., 98.));
        let (pula, endereco) = match &self.trecho.fonte {
            Some(Ok(f)) => (f.pula, f.previa.clone()),
            _ => (None, None),
        };
        if let (None, Some(url), true) = (&self.reprodutor, endereco, pula != Some(false)) {
            // Sempre leve: aqui é só para achar o ponto.
            self.reprodutor = Some(previa::Previa::abrir(ui.ctx(), url.into(), true));
        }
        let duracao = info
            .duration_secs
            .or_else(|| self.reprodutor.as_ref().and_then(|p| p.duracao()));
        if let (true, Some(d)) = (self.trecho.fim.is_empty() && !self.trecho.tocado, duracao) {
            self.trecho.fim = segundos_br(fim_sugerido(d));
        }
        match self.reprodutor.as_mut().filter(|p| p.erro.is_none()) {
            Some(previa) => {
                let mut ini = segundos(&self.trecho.inicio).ok().flatten();
                let mut fim = segundos(&self.trecho.fim).ok().flatten();
                let antes = (ini, fim);
                previa.desenhar(ui, palco, Some((&mut ini, &mut fim)));
                // Só mexe no campo quando o marcador andou: quem está
                // digitando não é interrompido.
                if ini != antes.0 {
                    self.trecho.inicio = segundos_br(ini.unwrap_or(0.));
                }
                if fim != antes.1 {
                    let fim = fim.or(duracao);
                    self.trecho.fim = fim.map(segundos_br).unwrap_or_default();
                }
            }
            None => {
                ui.painter().rect_filled(palco, 14, cor(0x0A0D14));
                borda(ui.painter(), palco, 14, BORDA);
                let aviso = match (&self.trecho.fonte, pula) {
                    (None, _) => "Consultando a fonte…",
                    (_, Some(false)) => {
                        "Esta fonte não tem prévia aqui. Escreva os tempos nos campos abaixo."
                    }
                    _ => "Não consegui tocar esta fonte. Escreva os tempos nos campos abaixo.",
                };
                centro(ui.painter(), palco, aviso, fonte(14.), APOIO);
            }
        }

        let y = palco.bottom() + 12.;
        let mut linha = ui.new_child(
            UiBuilder::new()
                .id_salt("tempos")
                .max_rect(caixa(area.left(), y, 380., 40.))
                .layout(Layout::left_to_right(Align::Center)),
        );
        let antes = self.trecho.fim.clone();
        campo(&mut linha, &mut self.trecho.inicio, "Início");
        linha.label("até");
        campo(&mut linha, &mut self.trecho.fim, "Fim");
        self.trecho.tocado |= self.trecho.fim != antes;
        let trecho = match (segundos(&self.trecho.inicio), segundos(&self.trecho.fim)) {
            (Ok(i), Ok(Some(f))) => Trecho::novo(i.unwrap_or(0.), f, duracao),
            _ => None,
        };
        if let Some(t) = trecho {
            let tempo = previa::relogio_fino(t.duracao());
            linha
                .label(RichText::new(tempo).font(forte(16.)).color(MENTA))
                .on_hover_text("Duração do trecho");
        }

        // O que esta fonte custa, dito antes de baixar.
        let ate = trecho.map_or("o fim do trecho".into(), |t| previa::relogio_fino(t.fim()));
        let (recado, tinta) = if trecho.is_none() && !self.trecho.fim.trim().is_empty() {
            (
                "Use segundos (4,5) ou minutos (1:05), com o fim depois do início.".to_string(),
                ERRO,
            )
        } else if self.trecho.fonte.is_none() {
            (String::new(), APOIO)
        } else {
            match pula {
                Some(true) if self.mp3 => ("Baixa só esta parte e salva em MP3.".into(), APOIO),
                Some(true) => ("Baixa só esta parte, sem refazer o vídeo.".into(), APOIO),
                Some(false) => (
                    format!("Esta fonte não deixa pular: o programa lê do começo até {ate}."),
                    AVISO,
                ),
                None => (
                    format!("Não sei se esta fonte deixa pular. Se não deixar, leio do começo até {ate}."),
                    AVISO,
                ),
            }
        };
        let w = area.width();
        curto(
            ui.painter(),
            area.left(),
            area.bottom() - 14.,
            w,
            &recado,
            fonte(13.),
            tinta,
        );

        let b = caixa(area.right() - 178., y - 1., 178., 42.);
        if botao(
            ui,
            "baixar-trecho",
            b,
            "download",
            "Baixar trecho",
            Tipo::Acao,
            trecho.is_some(),
        )
        .clicked()
        {
            self.baixar(trecho);
            return true;
        }
        let inteiro = caixa(b.left() - 150., y - 1., 140., 42.);
        if pula == Some(false)
            && botao(
                ui,
                "baixar-inteiro",
                inteiro,
                "",
                "Baixar inteiro",
                Tipo::Normal,
                true,
            )
            .on_hover_text("Baixar tudo e cortar depois em Editar")
            .clicked()
        {
            self.baixar(None);
            return true;
        }
        false
    }
    fn painel_edicao(&mut self, ui: &mut Ui, tam: Vec2) -> bool {
        // Prévia do primeiro vídeo em espera, com os marcadores do corte
        // ligados aos campos ao lado.
        if self.reprodutor.is_none() {
            if let Some(item) = self.itens.iter().find(|i| video_em_espera(i)) {
                let caminho = item.caminho.clone();
                let leve = self.salvo.previa_leve;
                self.reprodutor = Some(previa::Previa::abrir(ui.ctx(), caminho, leve));
            }
        }
        let (area, _) =
            ui.allocate_exact_size(vec2(tam.x, tam.y.clamp(380., 640.)), Sense::hover());
        let lateral = Rect::from_min_max(pos2(area.right() - 292., area.top()), area.max);
        let palco = Rect::from_min_max(area.min, pos2(lateral.left() - 20., area.bottom()));
        let duracao = self
            .reprodutor
            .as_ref()
            .and_then(|p| p.duracao())
            .unwrap_or(0.0);
        if duracao > 0.0 && std::mem::take(&mut self.preencher_corte) {
            self.inicio = "0,0".into();
            self.fim = segundos_br(duracao);
        }
        if let Some(previa) = &mut self.reprodutor {
            let mut ini = segundos(&self.inicio).ok().flatten();
            let mut fim = segundos(&self.fim).ok().flatten();
            let antes = (ini, fim);
            previa.desenhar(ui, palco, Some((&mut ini, &mut fim)));
            // Só mexe no campo quando o marcador andou: quem está
            // digitando não é interrompido.
            if ini != antes.0 {
                self.inicio = ini.map(segundos_br).unwrap_or_default();
            }
            if fim != antes.1 {
                self.fim = fim.map(segundos_br).unwrap_or_default();
            }
        } else {
            ui.painter().rect_filled(palco, 14, cor(0x0A0D14));
            borda(ui.painter(), palco, 14, BORDA);
            let aviso = "Adicione um vídeo à fila para ver o corte aqui.";
            centro(ui.painter(), palco, aviso, fonte(14.), APOIO);
        }

        let ini = segundos(&self.inicio);
        let fim = segundos(&self.fim);
        let ordem = match (ini, fim) {
            (Ok(i), Ok(f)) => f.is_none_or(|f| f > i.unwrap_or(0.)),
            _ => false,
        };
        let mut aplicar = false;
        let topo = Rect::from_min_max(lateral.min, lateral.max - vec2(0., 52.));
        let mut coluna = ui.new_child(UiBuilder::new().id_salt("corte").max_rect(topo));
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut coluna, |ui| self.controles_corte(ui, ini, fim, ordem));
        let baixo = caixa(lateral.left(), lateral.bottom() - 42., lateral.width(), 42.);
        if botao(
            ui,
            "confirmar",
            baixo,
            "",
            "Aplicar edição",
            Tipo::Acao,
            ordem,
        )
        .clicked()
        {
            let teto = if duracao > 0.0 { duracao } else { f64::MAX };
            self.corte.trim_start = ini.unwrap_or(None).filter(|v| *v > FOLGA);
            self.corte.trim_end = corte_do_campo(&self.fim, teto);
            self.edicao = self.corte.clone();
            aplicar = true;
        }
        aplicar
    }
    fn controles_corte(
        &mut self,
        ui: &mut Ui,
        ini: Result<Option<f64>, ()>,
        fim: Result<Option<f64>, ()>,
        ordem: bool,
    ) {
        secao(ui, "Corte");
        ui.horizontal(|ui| {
            campo(ui, &mut self.inicio, "Início");
            ui.label("até");
            campo(ui, &mut self.fim, "Fim");
        });
        if !ordem {
            ui.colored_label(
                ERRO,
                "Use segundos (4,5) ou minutos (1:05), com o fim depois do início.",
            );
        } else if let (Ok(i), Ok(Some(f))) = (ini, fim) {
            let trecho = previa::relogio_fino(f - i.unwrap_or(0.));
            dica(ui, &format!("Trecho de {trecho}"));
        }
        chave(ui, "Corte preciso", &mut self.corte.precise);
        dica(
            ui,
            if self.corte.precise {
                "Corta no ponto exato. Demora mais, porque refaz o vídeo."
            } else {
                "Rápido: encaixa no quadro-chave mais próximo do início."
            },
        );
        secao(ui, "Áudio");
        chave(ui, "Remover áudio", &mut self.corte.mute);
        if self.corte.mute {
            self.corte.replace_audio = None;
        }
        if let Some(arquivo) = self.corte.replace_audio.clone() {
            let nome = arquivo.file_name().unwrap_or_default().to_string_lossy();
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
            let x = r.left();
            curto(
                ui.painter(),
                x,
                r.center().y,
                r.width() - 40.,
                &nome,
                forte(14.),
                LILAS,
            );
            let tirar = caixa(r.right() - 34., r.top(), 34., 34.);
            if botao(ui, "tirar", tirar, "x", "", Tipo::Leve, true)
                .on_hover_text("Voltar ao áudio do vídeo")
                .clicked()
            {
                self.corte.replace_audio = None;
            }
            for (nome, valor, faixa, passo, sufixo) in [
                (
                    "Atraso",
                    &mut self.corte.audio_offset_secs,
                    (0., 10.),
                    0.05,
                    " s",
                ),
                (
                    "Volume",
                    &mut self.corte.audio_volume,
                    (0.05, 2.),
                    0.05,
                    "×",
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.label(nome);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let campo = DragValue::new(valor)
                            .range(faixa.0..=faixa.1)
                            .speed(passo / 4.)
                            .custom_formatter(move |n, _| {
                                format!("{n:.2}{sufixo}").replace('.', ",")
                            });
                        ui.add_sized(vec2(92., 32.), campo);
                    });
                });
            }
            chave(
                ui,
                "Manter o original baixo",
                &mut self.corte.keep_original_quiet,
            );
            dica(
                ui,
                "Se a faixa for mais curta que o vídeo, o fim fica em silêncio.",
            );
        } else if ui
            .add_enabled(
                !self.corte.mute && !self.escolhendo,
                Button::new("Trocar o áudio…").min_size(vec2(ui.available_width(), 36.)),
            )
            .clicked()
        {
            self.escolher = Some(Alvo::Trilha);
        }
        ui.add_space(4.);
        let n = self.itens.iter().filter(|i| video_em_espera(i)).count();
        let vale = match n {
            0 | 1 => String::new(),
            n => format!("Vale para os {n} vídeos em espera. "),
        };
        dica(
            ui,
            &format!("{vale}Os efeitos da fila entram junto. Sai em MP4 se você não escolher outro formato."),
        );
        let proprios = self
            .itens
            .iter()
            .any(|i| video_em_espera(i) && i.edicao.is_some());
        if proprios {
            dica(ui, "Vídeo já mexido no Editor rápido mantém a edição dele.");
        }
    }
    fn painel_ajustes(&mut self, ui: &mut Ui, altura: f32) -> bool {
        ScrollArea::vertical()
            .max_height(altura - 56.)
            .auto_shrink([false, true])
            .show(ui, |ui| self.ajustes(ui));
        let ok = acao_modal(ui, "Salvar", true);
        if ok {
            self.pasta = self.nova_pasta.clone();
            self.opcoes = self.rascunho;
        }
        ok
    }
    fn ajustes(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        secao(ui, "Pasta de saída");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.escolhendo, Button::new("Escolher pasta"))
                .clicked()
            {
                self.escolher = Some(Alvo::PastaSaida);
            }
            let nome = self.nova_pasta.file_name().unwrap_or_default();
            ui.add(Label::new(nome.to_string_lossy()).truncate());
        });
        secao(ui, "Preferências");
        chave(
            ui,
            "Remover metadados ao converter",
            &mut self.rascunho.strip_metadata,
        );
        chave(
            ui,
            "Procurar atualizações ao abrir",
            &mut self.salvo.verificar_atualizacoes,
        );
        chave(ui, "Prévia leve (até 854x480)", &mut self.salvo.previa_leve);
        dica(
            ui,
            "Desligada, a prévia mostra até 1080p e pede mais do computador.",
        );
        if self.atualizacao.is_some() && ui.button("Ver atualização disponível").clicked() {
            self.modal = Some(Painel::Atualizacao);
        }
        secao(ui, "Motores de mídia");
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
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
            let p = ui.painter();
            texto(p, area.left(), area.center().y, b, fonte(14.), TEXTO);
            p.text(
                area.right_center(),
                Align2::RIGHT_CENTER,
                if encontrado { "Encontrado" } else { "Ausente" },
                forte(14.),
                if encontrado { OK } else { AVISO },
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.escolhendo, Button::new("Localizar motores"))
                .on_hover_text("Escolha a pasta onde estão os executáveis")
                .clicked()
            {
                self.escolher = Some(Alvo::Motores);
            }
            if pasta_motores().is_some() && ui.button("Usar padrão").clicked() {
                selecionar_motores(None);
            }
            let rotulo = if self.atualizando {
                "Atualizando yt-dlp…"
            } else {
                "Atualizar yt-dlp"
            };
            if ui
                .add_enabled(!self.atualizando, Button::new(rotulo))
                .on_hover_text("Atualiza a cópia na sua pasta, sem tocar na do programa")
                .clicked()
            {
                self.atualizar_ytdlp(&ctx);
            }
        });
        dica(
            ui,
            "Sem escolha, vale o motor que veio com o programa, a cópia atualizável do yt-dlp e o PATH, nesta ordem.",
        );
    }
}
/// Os campos arredondam para décimos: até aqui, é a ponta do vídeo.
const FOLGA: f64 = 0.06;
/// Fim do corte escrito no campo; a ponta do vídeo não é corte. Sem
/// isto, aplicar sem mexer reencodava tudo e encurtava os vídeos mais
/// longos da fila.
pub(super) fn corte_do_campo(campo: &str, duracao: f64) -> Option<f64> {
    segundos(campo)
        .ok()
        .flatten()
        .filter(|v| *v < duracao - FOLGA)
}
/// Vídeo local que a Edição rápida alcança.
fn video_em_espera(i: &Item) -> bool {
    i.estado == Estado::Espera
        && i.tipo == MediaKind::Video
        && i.link.is_none()
        && i.caminho.is_file()
}
pub(super) fn segundos_br(v: f64) -> String {
    format!("{v:.1}").replace('.', ",")
}
/// Cartão de uma receita: nome em cima, o que ela faz embaixo.
fn cartao(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    r: Rect,
    nome: &str,
    dica: &str,
    ativa: bool,
    livre: bool,
) -> bool {
    let resp = botao(ui, id, r, "", "", Tipo::Normal, livre);
    let p = ui.painter();
    if ativa {
        borda(p, r, 10, MENTA);
    }
    let (forte_, fraca) = if livre {
        (TEXTO, APOIO)
    } else {
        (cor(0x8490AA), cor(0x8490AA))
    };
    let w = r.width() - 26.;
    curto(
        p,
        r.left() + 14.,
        r.top() + 18.,
        w,
        nome,
        forte(15.),
        forte_,
    );
    curto(p, r.left() + 14., r.top() + 37., w, dica, fonte(13.), fraca);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, livre, format!("{nome}: {dica}")));
    resp.clicked()
}
fn secao(ui: &mut Ui, nome: &str) {
    ui.add_space(4.);
    ui.label(RichText::new(nome).font(forte(16.)));
}
fn dica(ui: &mut Ui, s: &str) {
    // Fora da coluna justificada, que esticaria os espaços da frase.
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.label(RichText::new(s).size(13.).color(APOIO));
    });
}
/// Nome à esquerda e lista de opções à direita.
fn lista<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: &str,
    nome: &str,
    valor: &mut T,
    opcoes: &[(T, String)],
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(nome).font(forte(14.)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let atual = opcoes.iter().find(|(v, _)| v == valor);
            ComboBox::from_id_salt(id)
                .selected_text(atual.map(|(_, n)| n.as_str()).unwrap_or_default())
                .width(180.)
                .show_ui(ui, |ui| {
                    for (v, n) in opcoes {
                        ui.selectable_value(valor, v.clone(), n);
                    }
                });
        });
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tempo_pt_br() {
        assert_eq!(segundos("4,25"), Ok(Some(4.25)));
        assert_eq!(segundos(""), Ok(None));
        assert_eq!(segundos("1:05,5"), Ok(Some(65.5)));
        assert_eq!(segundos("1:00:01"), Ok(Some(3601.)));
        assert!(segundos("1:-5").is_err());
        assert!(segundos("-2").is_err());
        assert!(segundos("NaN").is_err());
    }
}
