use super::*;
use crate::arte::{degradê, mistura};

impl Studio {
    pub(super) fn principal(&mut self, ui: &mut Ui) {
        let tela = ui.max_rect();
        let w = tela.width();
        let h = tela.height();
        let compacta = h < 705.0;
        let mg = if w < 980.0 { 22.0 } else { 36.0 };
        let topo = if compacta { 60.0 } else { 76.0 };
        let rodape = if compacta { 74.0 } else { 94.0 };
        let linha_h = if compacta { 77.0 } else { 94.0 };
        let p = ui.painter().clone();
        let dir = w - mg;
        let meio = topo * 0.5;
        linha(&p, pos2(0., topo), pos2(w, topo), BORDA, 1.);
        Image::new(&self.logo).paint_at(ui, caixa(mg, meio - 21., 42., 42.));
        texto(&p, mg + 51., meio, "VertCraft", titulo(25.), TEXTO);
        texto(
            &p,
            mg + 176.,
            meio + 2.,
            concat!("v", env!("CARGO_PKG_VERSION"), " Aurora"),
            fonte(13.),
            APOIO,
        );
        for (k, label, ic, l, larg) in [
            (false, "Converter", "troca", w / 2. - 165., 140.),
            (true, "Baixar por link", "link", w / 2. + 1., 164.),
        ] {
            let r = caixa(l, 0., larg, topo);
            let resp = ui
                .interact(r, Id::new(("tab", k)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                self.link = k;
            }
            let c = if self.link == k {
                MENTA
            } else if resp.hovered() {
                TEXTO
            } else {
                APOIO
            };
            icone(&p, ic, pos2(l + 21., meio), 20., c);
            texto(&p, l + 40., meio, label, forte(16.), c);
            if resp.has_focus() {
                borda(&p, r.shrink(6.), 8, LILAS);
            }
        }
        let t = ui
            .ctx()
            .animate_bool_with_time(Id::new("abas"), self.link, 0.15);
        p.rect_filled(
            caixa(w / 2. - 162. + 164. * t, topo - 2., 132. + 26. * t, 3.),
            2,
            MENTA,
        );
        if self.demo {
            let r = caixa(dir - 194., meio - 16., 136., 32.);
            let resp = ui
                .interact(r, Id::new("demo"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(r, 16, cor(0x25223D));
            p.circle_filled(pos2(r.left() + 15., meio), 3.5, LILAS);
            texto(&p, r.left() + 26., meio, "Demonstração", forte(13.), LILAS);
            if resp
                .on_hover_text("Sair da demonstração e limpar os exemplos")
                .clicked()
            {
                self.sair_demo();
            }
        }
        if botao(
            ui,
            "cog",
            caixa(dir - 40., meio - 20., 40., 40.),
            "config",
            "",
            Tipo::Leve,
            true,
        )
        .on_hover_text("Configurações")
        .clicked()
        {
            self.abrir(Painel::Ajustes);
        }
        if let Some(release) = &self.atualizacao {
            let aviso = caixa(mg, topo + 8., w - 2. * mg, 34.);
            p.rect_filled(aviso, 10, cor(0x17352E));
            borda(&p, aviso, 10, MENTA);
            texto(
                &p,
                aviso.left() + 14.,
                aviso.center().y,
                &format!("Atualização disponível: v{}", release.versao),
                forte(14.),
                MENTA,
            );
            if botao(
                ui,
                "ver-update",
                caixa(aviso.right() - 118., aviso.top() + 3., 106., 28.),
                "download",
                "Atualizar",
                Tipo::Acao,
                self.baixando_update.is_none(),
            )
            .clicked()
            {
                self.modal = Some(Painel::Atualizacao);
            }
        }
        let y = topo
            + if compacta { 16. } else { 26. }
            + if self.atualizacao.is_some() { 42. } else { 0. };
        // Com a fila cheia, a paisagem encolhe para a lista respirar.
        let hero_h = if self.link {
            if compacta {
                144.
            } else {
                200.
            }
        } else if self.itens.len() >= 4 {
            96.
        } else if compacta {
            144.
        } else {
            200.
        };
        let hero = caixa(mg, y, w - 2. * mg, hero_h);
        if self.link {
            self.banner_link(ui, hero);
        } else {
            self.banner(ui, hero, compacta || hero_h < 120.);
        }
        let y = hero.bottom() + if compacta || hero_h < 120. { 32. } else { 42. };
        texto(&p, mg, y, "Fila de tarefas", titulo(21.), TEXTO);
        let badge = caixa(mg + 161., y - 12., 32., 24.);
        p.rect_filled(badge, 8, CAMPO);
        centro(&p, badge, &self.itens.len().to_string(), forte(13.), APOIO);
        let ativos = self.itens.iter().any(|i| i.estado == Estado::Rodando);
        let espera = self
            .itens
            .iter()
            .any(|i| i.estado == Estado::Espera && i.link.is_none());
        let videos = self
            .itens
            .iter()
            .any(|i| i.estado == Estado::Espera && i.tipo == MediaKind::Video && i.link.is_none());
        let feitos = self
            .itens
            .iter()
            .any(|i| matches!(i.estado, Estado::Pronto(_)));
        let fx = self.opcoes
            != ConvertOptions {
                quality: self.opcoes.quality,
                strip_metadata: self.opcoes.strip_metadata,
                ..Default::default()
            };
        for (n, rot, ic, l, larg, aberto, habilitado) in [
            (
                Painel::Editor(0),
                "Editor rápido",
                "curva",
                dir - 654.,
                128.,
                self.itens.iter().any(|i| {
                    i.estado == Estado::Espera && i.edicao.as_ref().is_some_and(|e| e.is_active())
                }),
                videos,
            ),
            (
                Painel::Lote,
                "Formato",
                "ajustes",
                dir - 518.,
                112.,
                false,
                espera,
            ),
            (
                Painel::Efeitos,
                "Efeitos",
                "efeitos",
                dir - 396.,
                102.,
                fx,
                espera,
            ),
            (
                Painel::Edicao,
                "Edição rápida",
                "corte",
                dir - 284.,
                146.,
                self.edicao.is_active(),
                videos,
            ),
        ] {
            let rect = caixa(l, y - 18., larg, 36.);
            let b = botao(ui, ("modal", n), rect, ic, rot, Tipo::Normal, habilitado);
            if aberto {
                borda(&p, rect, 10, MENTA);
            }
            if b.on_hover_text(match n {
                Painel::Editor(_) => "Curva de velocidade e corte do primeiro vídeo em espera",
                Painel::Edicao => "Editar os vídeos locais em espera",
                Painel::Efeitos => "Ajustar efeitos dos itens em espera",
                _ => "Definir saída em lote",
            })
            .clicked()
            {
                if matches!(n, Painel::Editor(_)) {
                    if let Some(item) = self.itens.iter().find(|i| {
                        i.estado == Estado::Espera && i.tipo == MediaKind::Video && i.link.is_none()
                    }) {
                        let id = item.id;
                        let ctx = ui.ctx().clone();
                        self.abrir_editor(&ctx, id);
                    }
                } else {
                    self.abrir(n);
                }
            }
        }
        linha(
            &p,
            pos2(dir - 121., y - 11.),
            pos2(dir - 121., y + 11.),
            BORDA,
            1.,
        );
        if botao(
            ui,
            "limpar",
            caixa(dir - 110., y - 18., 110., 36.),
            "limpar",
            "Limpar",
            Tipo::Leve,
            feitos,
        )
        .on_hover_text("Remover os concluídos da lista, mantendo os arquivos")
        .clicked()
        {
            self.itens
                .retain(|i| !matches!(i.estado, Estado::Pronto(_)));
        }
        let inicio = y + if compacta { 31. } else { 38. };
        let lista = Rect::from_min_max(pos2(mg, inicio), pos2(dir, h - rodape - 8.));
        if self.itens.is_empty() {
            let m = lista.center();
            for (dx, dy, s, c) in [
                (-46., 6., "foto", cor(0x273149)),
                (46., 6., "nota", cor(0x302949)),
                (0., -3., "iniciar", cor(0x1B393D)),
            ] {
                let r = Rect::from_center_size(m + vec2(dx, dy - 40.), vec2(59., 56.));
                p.rect_filled(r, 13, c);
                borda(&p, r, 13, mistura(c, TEXTO, 0.12));
                icone(
                    &p,
                    s,
                    r.center(),
                    26.,
                    if dx == 0. {
                        MENTA
                    } else if dx > 0. {
                        LILAS
                    } else {
                        APOIO
                    },
                );
            }
            centro(
                &p,
                lista.translate(vec2(0., 21.)),
                "Sua fila está vazia",
                forte(19.),
                TEXTO,
            );
            centro(
                &p,
                lista.translate(vec2(0., 50.)),
                "Adicione um arquivo ou cole um link para começar.",
                fonte(15.),
                APOIO,
            );
        } else {
            let mut filho = ui.new_child(UiBuilder::new().max_rect(lista));
            filho.spacing_mut().item_spacing.y = 0.;
            let mut remover = None;
            ScrollArea::vertical()
                .id_salt("fila")
                .auto_shrink([false, false])
                .show_rows(&mut filho, linha_h, self.itens.len(), |ui, idx| {
                    for k in idx {
                        let (r, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), linha_h),
                            Sense::hover(),
                        );
                        let r = caixa(
                            r.left(),
                            r.top(),
                            r.width(),
                            linha_h - if compacta { 8. } else { 12. },
                        );
                        let id = self.itens[k].id;
                        if self.linha_item(ui, k, r) {
                            remover = Some(id);
                        }
                    }
                });
            if let Some(id) = remover {
                self.itens.retain(|i| i.id != id);
            }
        }
        let f = caixa(0., h - rodape, w, rodape);
        p.rect_filled(f, 0, cor(0x121620));
        linha(&p, f.left_top(), f.right_top(), BORDA, 1.);
        let y = f.center().y;
        let largura = dir - mg - 478.;
        let destino = caixa(mg, y - 24., largura, 48.);
        let resp = ui
            .interact(destino, Id::new("pasta"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let quadrado = caixa(mg, y - 21., 42., 42.);
        p.rect_filled(quadrado, 10, CAMPO);
        icone(
            &p,
            "pasta",
            quadrado.center(),
            22.,
            if resp.hovered() { MENTA } else { APOIO },
        );
        texto(&p, mg + 56., y - 12., "Salvar em", fonte(13.), APOIO);
        let nome = if self.pasta == default_output_dir() {
            "Downloads / VertCraft".to_owned()
        } else {
            self.pasta
                .file_name()
                .unwrap_or(self.pasta.as_os_str())
                .to_string_lossy()
                .to_string()
        };
        let nome = if self.pasta == default_output_dir()
            && self
                .pasta
                .parent()
                .and_then(|d| d.file_name())
                .is_some_and(|a| a != "Downloads")
            && !self.demo
        {
            "VertCraft".to_owned()
        } else {
            nome
        };
        curto(
            &p,
            mg + 56.,
            y + 10.,
            largura - 86.,
            &nome,
            forte(15.),
            TEXTO,
        );
        let tam = p.layout_no_wrap(nome, forte(15.), TEXTO).size().x;
        icone(
            &p,
            "seta",
            pos2(mg + 74. + tam.min(largura - 86.), y + 10.),
            15.,
            APOIO,
        );
        if resp.on_hover_text("Escolher pasta de saída").clicked() {
            self.escolher = Some(Alvo::PastaSaida);
        }
        let q = match self.opcoes.quality {
            Quality::High => "Alta",
            Quality::Medium => "Equilibrada",
            Quality::Low => "Leve",
        };
        texto(&p, dir - 456., y, "Qualidade", fonte(14.), APOIO);
        if seletor(
            ui,
            "qualidade",
            caixa(dir - 372., y - 21., 144., 42.),
            q,
            true,
        ) {
            self.abrir(Painel::Qualidade);
        }
        let n = self
            .itens
            .iter()
            .filter(|i| i.estado == Estado::Espera)
            .count();
        let s = if ativos || self.rodando {
            "Parar fila".to_owned()
        } else if self.itens.iter().any(|i| {
            i.estado == Estado::Espera && (i.link.is_some() || self.edicao_de(i).is_some())
        }) {
            format!("Iniciar fila ({n})")
        } else if n == 0 {
            "Converter".into()
        } else {
            format!("Converter ({n})")
        };
        let stop = ativos || self.rodando;
        let b = botao(
            ui,
            "vai",
            caixa(dir - 204., y - 24., 204., 48.),
            if stop { "parar" } else { "iniciar" },
            &s,
            if stop { Tipo::Parar } else { Tipo::Acao },
            stop || n > 0,
        );
        if b.clicked() {
            if stop {
                self.cancelar(true);
            } else {
                self.so.clear();
                self.rodando = true;
                ui.ctx().request_repaint();
            }
        }
    }
    fn banner(&mut self, ui: &mut Ui, r: Rect, compacta: bool) {
        let hover = ui.input(|i| !i.raw.hovered_files.is_empty());
        let p = ui.painter().clone();
        let raio = 18;
        for i in 1..=3 {
            p.rect_filled(
                r.translate(vec2(0., i as f32 * 2.0)),
                raio,
                Color32::from_black_alpha(16),
            );
        }
        p.rect_filled(r, raio, cor(0x191D32));
        let arte_w = (r.height() * 3.56).min(r.width() * 0.71);
        let img = caixa(r.right() - arte_w, r.top(), arte_w, r.height());
        Image::new(&self.paisagem)
            .corner_radius(CornerRadius {
                nw: 0,
                ne: raio,
                sw: 0,
                se: raio,
            })
            .paint_at(ui, img);
        let x = r.left() + if compacta { 24. } else { 32. };
        let pequeno = r.height() < 120.;
        let y = r.top()
            + if pequeno {
                26.
            } else if compacta {
                31.
            } else {
                47.
            };
        texto(
            &p,
            x,
            y,
            if hover {
                "Solte para adicionar"
            } else if !crate::ambiente::recebe_arrastados() {
                "Cole seus arquivos aqui"
            } else {
                "Solte seus arquivos aqui"
            },
            titulo(if pequeno {
                21.
            } else if compacta {
                25.
            } else {
                30.
            }),
            TEXTO,
        );
        if !pequeno {
            texto(
                &p,
                x,
                y + if compacta { 29. } else { 36. },
                if crate::ambiente::recebe_arrastados() {
                    "Converta imagens, vídeos e áudios em lote."
                } else {
                    "Copie no gerenciador de arquivos e use Ctrl+V."
                },
                fonte(15.),
                cor(0xC1C8DF),
            );
        }
        let b = if pequeno {
            caixa(x + 330., r.center().y - 20., 203., 40.)
        } else {
            caixa(
                x,
                r.bottom() - if compacta { 56. } else { 73. },
                203.,
                if compacta { 40. } else { 44. },
            )
        };
        if botao(
            ui,
            "adicionar",
            b,
            "mais",
            "Adicionar arquivos",
            Tipo::Acao,
            true,
        )
        .clicked()
        {
            self.escolher = Some(Alvo::Fila);
        }
        let key = caixa(b.right() + 16., b.center().y - 13., 70., 26.);
        let _ = pequeno;
        borda(&p, key, 6, cor(0x444969));
        centro(&p, key, "Ctrl + O", forte(12.), cor(0xBEC6DD));
        borda(&p, r, raio, if hover { MENTA } else { cor(0x3B3D62) });
    }
    fn linha_item(&mut self, ui: &mut Ui, k: usize, r: Rect) -> bool {
        let item = &self.itens[k];
        let id = item.id;
        if !ui.is_rect_visible(r) {
            return false;
        }
        let p = ui.painter().clone();
        let y = r.center().y;
        let l = r.left();
        let d = r.right();
        let foco = ui.rect_contains_pointer(r);
        p.rect_filled(r, 14, if foco { cor(0x1B2030) } else { PAINEL });
        borda(&p, r, 14, if foco { cor(0x3E485F) } else { cor(0x252B3B) });
        let mini = Rect::from_center_size(pos2(l + 56., y), vec2(80., 50.));
        let mini_resp = ui
            .interact(mini, Id::new(("mini-previa", id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Abrir na prévia");
        if mini_resp.clicked() && item.link.is_none() {
            let ctx = ui.ctx().clone();
            self.abrir_previa(&ctx, id);
            return false;
        }
        if let Some(img) = &item.mini {
            Image::new(img).corner_radius(8).paint_at(ui, mini);
        } else if item.tipo == MediaKind::Audio {
            p.rect_filled(mini, 8, cor(0x302652));
            for n in 0..23 {
                let h = (3. + (n as f32 * 4.57).sin().abs() * (n as f32 * 0.15).sin() * 27.).abs();
                p.rect_filled(
                    caixa(mini.left() + 6. + 3. * n as f32, y - 0.5 * h, 2., h),
                    1,
                    mistura(cor(0x9B84FF), cor(0xF1B8FF), n as f32 / 24.),
                );
            }
        } else {
            p.rect_filled(mini, 8, CAMPO);
            icone(
                &p,
                if item.link.is_some() {
                    "link"
                } else if item.tipo == MediaKind::Video {
                    "iniciar"
                } else {
                    "foto"
                },
                mini.center(),
                24.,
                LILAS,
            );
        }
        if item.tipo == MediaKind::Video && item.mini.is_some() {
            p.circle_filled(mini.center(), 12., Color32::from_black_alpha(128));
            icone(&p, "iniciar", mini.center(), 14., TEXTO);
        }
        let x = l + r.width() * 0.423;
        let (detalhes, passou) = match (&item.estado, &item.resultado) {
            (Estado::Pronto(_), Some((linha, passou))) => (linha.as_str(), *passou),
            _ => (item.detalhes.as_str(), false),
        };
        curto(
            &p,
            l + 112.,
            y - 12.,
            x - l - 125.,
            &item.nome,
            forte(16.),
            TEXTO,
        );
        curto(
            &p,
            l + 112.,
            y + 13.,
            x - l - 125.,
            detalhes,
            fonte(13.),
            if passou { AVISO } else { APOIO },
        );
        let origem = if item.link.is_some() {
            "URL".to_owned()
        } else {
            item.caminho
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_uppercase()
        };
        // Download pronto: no lugar da conversão, que ele não tem, ficam
        // os próximos passos.
        let baixado = item.link.is_some() && matches!(item.estado, Estado::Pronto(_));
        if !baixado {
            texto(&p, x, y, &origem, forte(13.), APOIO);
            icone(&p, "para", pos2(x + 64., y), 17., APOIO);
        }
        let video = item.tipo == MediaKind::Video;
        let editavel = item.estado == Estado::Espera;
        // Em espera, a linha conta o que vai entrar no arquivo.
        let resumo = (editavel && item.link.is_none()).then(|| self.pedido_de(item).resumo());
        let destino = resumo
            .as_ref()
            .map_or_else(|| item.formato.to_uppercase(), |r| r.formato.clone());
        let pronta = item
            .pronta
            .filter(|_| self.edicao_de(item).is_none())
            .map(|r| r.nome());
        let formato = !baixado
            && seletor(
                ui,
                ("fmt", id),
                caixa(x + 86., y - 18., 100., 36.),
                &destino,
                editavel,
            );
        let mut usar = None;
        if baixado {
            let b = caixa(x - 6., y - 17., 98., 34.);
            if botao(
                ui,
                ("converter", id),
                b,
                "",
                "Converter",
                Tipo::Normal,
                true,
            )
            .on_hover_text("Põe o arquivo baixado na fila e abre as opções")
            .clicked()
            {
                usar = Some(false);
            }
            let b = caixa(b.right() + 8., b.top(), 74., 34.);
            if video
                && botao(ui, ("editar", id), b, "", "Editar", Tipo::Normal, true)
                    .on_hover_text("Editar rapidamente: corte, velocidade e som do arquivo baixado")
                    .clicked()
            {
                usar = Some(true);
            }
        }
        let sx = x + if r.width() < 940. { 214. } else { 242. };
        let direita = d - 78.;
        let estado = item.estado.clone();
        let mut remover = false;
        let acao = caixa(d - 55., y - 18., 36., 36.);
        match estado {
            Estado::Rodando => {
                let t = item.pct;
                texto(
                    &p,
                    sx,
                    y - 11.,
                    if item.link.is_some() {
                        "Baixando"
                    } else {
                        "Convertendo"
                    },
                    forte(13.),
                    MENTA,
                );
                if t > 0. {
                    p.text(
                        pos2(direita, y - 11.),
                        Align2::RIGHT_CENTER,
                        format!("{:.0}%", t * 100.),
                        forte(13.),
                        MENTA,
                    );
                }
                let trilho = caixa(sx, y + 8., direita - sx, 6.);
                p.rect_filled(trilho, 3, cor(0x323B50));
                if t > 0. {
                    let tr = if self.demo && !self.rodando {
                        t
                    } else {
                        ui.ctx()
                            .animate_value_with_time(Id::new(("pct", id)), t, 0.16)
                    };
                    let fim = trilho.left() + tr * trilho.width();
                    let a = cor(0x45C3B1);
                    degradê(&p, caixa(sx, y + 8., fim - sx, 6.), a, MENTA);
                    p.circle_filled(pos2(fim, y + 11.), 3., MENTA);
                } else {
                    let t = ui.input(|i| (i.time as f32 * 3.).sin() * 0.5 + 0.5);
                    p.rect_filled(
                        caixa(
                            sx + t * trilho.width() * 0.72,
                            y + 8.,
                            trilho.width() * 0.28,
                            6.,
                        ),
                        3,
                        MENTA,
                    );
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(33));
                }
                if botao(ui, ("x", id), acao, "x", "", Tipo::Leve, true)
                    .on_hover_text("Cancelar este item")
                    .clicked()
                {
                    self.cancelar(false);
                }
            }
            Estado::Pronto(path) => {
                icone(&p, "ok", pos2(sx + 10., y), 20., OK);
                texto(&p, sx + 28., y, "Concluído", forte(14.), OK);
                if botao(
                    ui,
                    ("previa", id),
                    acao.translate(vec2(-88., 0.)),
                    "olho",
                    "",
                    Tipo::Leve,
                    true,
                )
                .on_hover_text("Prévia do resultado")
                .clicked()
                {
                    let ctx = ui.ctx().clone();
                    self.abrir_previa(&ctx, id);
                }
                if botao(ui, ("reeditar", id), acao.translate(vec2(-44., 0.)), "voltar", "", Tipo::Leve, true)
                    .on_hover_text("Editar e repetir — usa o arquivo original com os mesmos ajustes. Nada é apagado.")
                    .clicked()
                {
                    self.reeditar(id);
                }
                if botao(ui, ("ok", id), acao, "abrir", "", Tipo::Leve, true)
                    .on_hover_text("Abrir pasta de saída")
                    .clicked()
                {
                    if let Some(dir) = path.parent() {
                        if let Err(e) = open_folder(dir) {
                            self.aviso(e);
                        }
                    } else {
                        self.aviso("Esta é uma demonstração. Adicione um arquivo real para abrir o resultado.");
                    }
                }
            }
            Estado::Espera => {
                icone(&p, "tempo", pos2(sx + 10., y), 20., APOIO);
                let editor = item.tipo == MediaKind::Video && item.link.is_none();
                let resumo = resumo.filter(|r| pronta.is_some() || !r.vazio());
                if let Some(resumo) = resumo {
                    let nome = pronta.unwrap_or_else(|| resumo.titulo());
                    let lista = resumo.lista();
                    let fim = acao.left() - if editor { 50. } else { 6. };
                    let w = fim - sx - 28.;
                    let duas = !lista.is_empty() && lista != nome;
                    let acima = if duas { 9. } else { 0. };
                    curto(&p, sx + 28., y - acima, w, &nome, forte(14.), TEXTO);
                    if duas {
                        curto(&p, sx + 28., y + 10., w, &lista, fonte(12.5), APOIO);
                    }
                    ui.interact(
                        caixa(sx, y - 20., fim - sx, 40.),
                        Id::new(("resumo", id)),
                        Sense::hover(),
                    )
                    .on_hover_text(resumo.completo());
                } else {
                    texto(&p, sx + 28., y, "Aguardando", forte(14.), APOIO);
                }
                if editor
                    && botao(
                        ui,
                        ("editor", id),
                        acao.translate(vec2(-44., 0.)),
                        "curva",
                        "",
                        Tipo::Leve,
                        true,
                    )
                    .on_hover_text("Editor rápido: curva de velocidade e corte deste vídeo")
                    .clicked()
                {
                    let ctx = ui.ctx().clone();
                    self.abrir_editor(&ctx, id);
                }
                remover = botao(ui, ("x", id), acao, "x", "", Tipo::Leve, true)
                    .on_hover_text("Remover da fila")
                    .clicked();
            }
            Estado::Falhou(_) | Estado::Cancelado => {
                let falha = matches!(estado, Estado::Falhou(_));
                let campo = caixa(sx, y - 16., 120., 32.);
                texto(
                    &p,
                    sx,
                    y,
                    if falha { "Ver erro" } else { "Cancelado" },
                    forte(14.),
                    if falha { ERRO } else { AVISO },
                );
                if let Estado::Falhou(e) = estado {
                    if ui
                        .interact(campo, Id::new(("erro", id)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.aviso(e);
                    }
                }
                if botao(ui, ("reeditar-falha", id), acao.translate(vec2(-84., 0.)), "efeitos", "", Tipo::Leve, true)
                    .on_hover_text("Editar e repetir — usa o arquivo original com os mesmos ajustes. Nada é apagado.")
                    .clicked()
                {
                    self.reeditar(id);
                }
                if botao(
                    ui,
                    ("retry", id),
                    acao.translate(vec2(-40., 0.)),
                    "voltar",
                    "",
                    Tipo::Leve,
                    true,
                )
                .on_hover_text("Voltar à fila")
                .clicked()
                {
                    self.itens[k].estado = Estado::Espera;
                }
                remover = botao(ui, ("x", id), acao, "x", "", Tipo::Leve, true)
                    .on_hover_text("Remover")
                    .clicked();
            }
        }
        if formato {
            self.abrir(Painel::Formato(id));
        }
        if let Some(editar) = usar {
            let ctx = ui.ctx().clone();
            self.usar_baixado(&ctx, id, editar);
        }
        remover
    }
}
fn seletor(ui: &mut Ui, id: impl std::hash::Hash, r: Rect, s: &str, livre: bool) -> bool {
    let resp = ui.interact(
        r,
        ui.make_persistent_id(id),
        if livre {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    if livre {
        p.rect_filled(r, 9, if resp.hovered() { cor(0x2D354C) } else { CAMPO });
        borda(
            p,
            r,
            9,
            if resp.has_focus() {
                MENTA
            } else {
                cor(0x384058)
            },
        );
        texto(p, r.left() + 13., r.center().y, s, forte(14.), TEXTO);
        icone(p, "seta", r.right_center() - vec2(17., 0.), 15., APOIO);
        resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    } else {
        texto(p, r.left() + 13., r.center().y, s, forte(14.), TEXTO);
        false
    }
}
