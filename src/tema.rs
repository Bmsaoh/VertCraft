//! Tema Aurora • eframe 0.31.1. Copie também assets/ e a licença OFL.
use eframe::egui::*;

pub const fn cor(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub const FUNDO: Color32 = cor(0x0D1018);
pub const PAINEL: Color32 = cor(0x171B27);
pub const CAMPO: Color32 = cor(0x202636);
pub const BORDA: Color32 = cor(0x2B3245);
pub const TEXTO: Color32 = cor(0xF4F6FF);
pub const APOIO: Color32 = cor(0xABB4CB);
pub const MENTA: Color32 = cor(0x57E6C1);
pub const TINTA: Color32 = cor(0x09261F);
pub const LILAS: Color32 = cor(0xB4A1FF);
pub const OK: Color32 = cor(0x73E6A7);
pub const ERRO: Color32 = cor(0xFF8799);
pub const AVISO: Color32 = cor(0xFFCA77);
pub fn forte(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("Forte".into()))
}
pub fn titulo(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("Titulo".into()))
}

pub fn aplicar(ctx: &Context) {
    let mut fontes = FontDefinitions::default();
    let lista = fontes.families[&FontFamily::Proportional].clone();
    for (nome, familia, dados) in [
        (
            "Manrope 500",
            FontFamily::Proportional,
            include_bytes!("../assets/fonts/Manrope-500.ttf").as_slice(),
        ),
        (
            "Manrope 700",
            FontFamily::Name("Forte".into()),
            include_bytes!("../assets/fonts/Manrope-700.ttf").as_slice(),
        ),
        (
            "Manrope 800",
            FontFamily::Name("Titulo".into()),
            include_bytes!("../assets/fonts/Manrope-800.ttf").as_slice(),
        ),
    ] {
        fontes
            .font_data
            .insert(nome.into(), FontData::from_static(dados).into());
        let mut ordem = lista.clone();
        ordem.insert(0, nome.into());
        fontes.families.insert(familia, ordem);
    }
    ctx.set_fonts(fontes);
    let mut estilo: Style = (*ctx.style()).clone();
    estilo.text_styles.insert(TextStyle::Heading, titulo(23.0));
    estilo
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(15.0));
    estilo
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(13.0));
    estilo.text_styles.insert(TextStyle::Button, forte(14.0));
    estilo.spacing.item_spacing = vec2(10.0, 10.0);
    estilo.spacing.button_padding = vec2(14.0, 8.0);
    estilo.spacing.interact_size = vec2(36.0, 36.0);
    estilo.spacing.slider_width = 180.0;
    // A barra de rolagem aparece mesmo parada: é o que avisa que o painel
    // continua para baixo.
    estilo.spacing.scroll.dormant_handle_opacity = 0.55;
    estilo.spacing.scroll.dormant_background_opacity = 0.25;
    // Lugar próprio para a barra: sem isto ela passa por cima dos botões.
    estilo.spacing.scroll.floating_allocated_width = 12.0;
    estilo.animation_time = 0.14;
    let mut v = Visuals::dark();
    v.panel_fill = FUNDO;
    v.window_fill = PAINEL;
    v.faint_bg_color = CAMPO;
    v.extreme_bg_color = FUNDO;
    v.window_stroke = Stroke::new(1.0_f32, BORDA);
    v.window_corner_radius = 16.into();
    v.menu_corner_radius = 10.into();
    v.override_text_color = Some(TEXTO);
    v.hyperlink_color = MENTA;
    v.warn_fg_color = AVISO;
    v.error_fg_color = ERRO;
    v.selection.bg_fill = cor(0x23564F);
    v.selection.stroke = Stroke::new(1.5_f32, MENTA);
    for (w, f, b, t) in [
        (&mut v.widgets.noninteractive, PAINEL, BORDA, APOIO),
        (&mut v.widgets.inactive, CAMPO, BORDA, TEXTO),
        (&mut v.widgets.hovered, cor(0x293349), cor(0x586880), TEXTO),
        (&mut v.widgets.active, cor(0x25443F), MENTA, MENTA),
        (&mut v.widgets.open, cor(0x263449), LILAS, TEXTO),
    ] {
        w.bg_fill = f;
        w.weak_bg_fill = f;
        w.bg_stroke = Stroke::new(1.0_f32, b);
        w.fg_stroke = Stroke::new(1.5_f32, t);
        w.corner_radius = 9.into();
        w.expansion = 0.0;
    }
    estilo.visuals = v;
    ctx.set_style(estilo);
}
