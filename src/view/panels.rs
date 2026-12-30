//! Janelas sobre o vídeo: monitores (m), fonte (t f), texto (t e),
//! filtros (f), apagar os excluídos (Shift+X), a lista de atalhos (?) e a
//! pergunta da análise (a de configurações fica em `settings`); e o foco do teclado nelas
//! (o contorno amarelo, o clique que dá o foco, o X fora do Tab).

use super::*;

/// A tela simulada, como a janela de monitores a mostra e muda.
#[derive(Clone, Copy, PartialEq)]
pub struct SimulatedScreen {
    /// Ligada (v).
    pub on: bool,
    /// Largura e altura, em pixels.
    pub size: (i32, i32),
    /// Na projeção, no tamanho real (r), e não o maior possível.
    pub exact: bool,
}

/// Janela (tecla M) para escolher os monitores de projeção. Cada mudança
/// volta como a [`Action`] da tecla que faz o mesmo (1 a 9, v, r).
pub fn draw_monitor_panel(
    ctx: &egui::Context,
    open: &mut bool,
    monitors: &[Monitor],
    monitor_error: Option<&str>,
    selected: &[bool],
    projecting: bool,
    simulated: SimulatedScreen,
) -> Vec<Action> {
    let mut actions = Vec::new();
    egui::Window::new("Monitores de projeção")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::RIGHT_TOP, Vec2::new(-20.0, 20.0))
        .show(ctx, |ui| {
            // Cada monitor numa linha só: a janela cresce até caber o texto
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if let Some(e) = monitor_error {
                ui.colored_label(ERROR_RED, e);
            }
            if monitors.is_empty() {
                ui.label("Nenhum monitor encontrado.");
            }
            for (i, (m, sel)) in monitors.iter().zip(selected).enumerate() {
                let mut on = *sel;
                if ui.checkbox(&mut on, m.describe()).changed() {
                    actions.push(Action::ToggleMonitor(i + 1));
                }
            }
            if !monitors.is_empty() {
                ui.label(
                    RichText::new("As teclas 1, 2, 3… ligam e desligam cada monitor")
                        .size(12.0)
                        .color(NOTE_COLOR),
                );
            }
            ui.separator();
            // A tela simulada: os selos e a projeção como na tela do culto
            simulated_screen_choice(ui, simulated, &mut actions);
            ui.separator();
            ui.horizontal(|ui| {
                if projecting {
                    if ui.button("◼ Parar projeção (Esc)").clicked() {
                        actions.push(Action::StopProjection);
                    }
                } else if ui
                    .button(format!(
                        "▶ Projetar ({})",
                        own_key(Win::Monitors, Action::ToggleProjection)
                    ))
                    .clicked()
                {
                    actions.push(Action::ToggleProjection);
                }
            });
        });
    actions
}

/// Frase de teste da janela de fonte: todas as letras, em maiúsculas e
/// minúsculas, e as letras acentuadas do português (e o Ç), também nos
/// dois casos.
pub const FONT_SAMPLE: &str = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG\n\
                               the quick brown fox jumps over the lazy dog\n\
                               ÁÀÂÃÉÊÍÓÔÕÚÇ\n\
                               áàâãéêíóôõúç";

/// O que a janela de fonte guarda entre um quadro e outro.
#[derive(Default)]
pub struct FontPanelUi {
    /// Texto da busca na lista de fontes.
    pub search: String,
    /// Mostrar a [`FONT_SAMPLE`] no lugar da letra, só enquanto a janela está
    /// aberta (ao fechar, volta a letra de verdade).
    pub sample: bool,
    /// Mostrar só as fontes preferidas (★) na lista.
    pub only_favorites: bool,
}

/// Janela (t f) para escolher a fonte da letra, o estilo e o tamanho. Na
/// lista, além das teclas de lista, ← → mudam o tamanho e o Espaço marca a
/// fonte atual como preferida (☆). `scroll_to_current`: rolar a lista até a
/// fonte atual (ao abrir). Devolve o estilo novo quando algo muda.
pub fn draw_font_panel(
    ctx: &egui::Context,
    open: &mut bool,
    catalog: Option<&FontCatalog>,
    panel: &mut FontPanelUi,
    style: &LyricsStyle,
    scroll_to_current: bool,
) -> Option<LyricsStyle> {
    let mut new = style.clone();
    draggable_off_screen(
        egui::Window::new("Fonte da letra")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_width(340.0)
        .default_pos(Pos2::new(20.0, 20.0))
        ,ctx,
        "fonte",
    )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Fonte:");
                match &style.font {
                    Some(f) => ui.strong(&f.family),
                    None => ui.strong("Padrão (negrito)"),
                };
            });
            let Some(catalog) = catalog else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Procurando as fontes instaladas…");
                });
                return;
            };

            ui.add(
                egui::TextEdit::singleline(&mut panel.search)
                    .id(font_search_id())
                    .hint_text("Buscar fonte…")
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                let count = style.favorite_fonts.len();
                ui.add_enabled_ui(count > 0 || panel.only_favorites, |ui| {
                    ui.toggle_value(
                        &mut panel.only_favorites,
                        format!("★ Só as preferidas ({})", count),
                    )
                    .on_hover_text("Mostra só as fontes marcadas com ★, para comparar entre elas");
                });
            });
            let query = panel.search.to_lowercase();
            let shown: Vec<_> = catalog
                .families
                .iter()
                .filter(|f| f.name.to_lowercase().contains(&query))
                .filter(|f| !panel.only_favorites || style.favorite_fonts.contains(&f.name))
                .collect();
            // Mantém o peso/itálico anteriores, se a família nova tiver
            let (w, it) = style
                .font
                .as_ref()
                .map(|f| (f.weight, f.italic))
                .unwrap_or((700, false));
            let pick = |fam: &crate::fonts::Family| Some(fam.closest(w, it).choice(&fam.name));
            // Posição na lista (uma variante agrupada conta como a família
            // que a representa)
            let current = style
                .font
                .as_ref()
                .and_then(|f| catalog.find(&f.family))
                .and_then(|fam| shown.iter().position(|f| f.name == fam.name));

            let label = |i: usize| shown[i].name.clone();
            let out = ListBox::new("fontes", shown.len(), current)
                .max_height(FONT_LIST_HEIGHT)
                .type_ahead(&label)
                .extra_keys(&[Key::ArrowLeft, Key::ArrowRight, Key::Space])
                .default_focus()
                .keys_from(font_search_id())
                .scroll_to_selected(scroll_to_current)
                .show(ui, |ui, i, selected| {
                    let fam = shown[i];
                    ui.horizontal(|ui| {
                        let favorite = new.favorite_fonts.contains(&fam.name);
                        let (star, color, tip) = if favorite {
                            ("★", Color32::from_rgb(0xfa, 0xcc, 0x15), "Tirar das preferidas")
                        } else {
                            ("☆", NOTE_COLOR, "Marcar como preferida (Espaço)")
                        };
                        // As linhas não são paradas do Tab: a lista é uma só
                        let star = egui::Button::new(RichText::new(star).color(color))
                            .frame(false)
                            .sense(Sense::CLICK);
                        if ui.add(star).on_hover_text(tip).clicked() {
                            new.toggle_favorite(&fam.name);
                        }
                        let name =
                            egui::Button::selectable(selected, &fam.name).sense(Sense::CLICK);
                        ui.add(name).clicked()
                    })
                    .inner
                });
            if let Some(i) = out.picked {
                new.font = pick(shown[i]);
            }
            for key in out.keys {
                match key {
                    Key::ArrowLeft => new.resize(-1),
                    Key::ArrowRight => new.resize(1),
                    // A ☆ da fonte atual (a família que a representa na lista)
                    _ => {
                        if let Some(fam) = current.map(|i| shown[i]) {
                            new.toggle_favorite(&fam.name);
                        }
                    }
                }
            }
            if shown.is_empty() {
                ui.label(if panel.only_favorites && query.is_empty() {
                    "Nenhuma fonte preferida: marque com ☆ na lista."
                } else {
                    "Nenhuma fonte encontrada."
                });
            }
            // Separa a lista do peso e dos ajustes da fonte escolhida
            ui.separator();

            if let Some(font) = &style.font {
                if let Some(fam) = catalog.find(&font.family) {
                    let current = fam.closest(font.weight, font.italic);
                    let labels: Vec<String> = fam.faces.iter().map(|f| f.label()).collect();
                    let selected = fam
                        .faces
                        .iter()
                        .position(|f| f.weight == current.weight && f.italic == current.italic)
                        .unwrap_or(0);
                    ui.horizontal(|ui| {
                        if let Some(i) = combo(ui, "peso", "Peso", &labels, selected) {
                            new.font = Some(fam.faces[i].choice(&fam.name));
                        }
                    });
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Usar fonte padrão").clicked() {
                    new.font = None;
                }
                ui.toggle_value(&mut panel.sample, "Frase de teste")
                    .on_hover_text("Mostra todas as letras, maiúsculas, minúsculas e acentos, no lugar da letra (até fechar esta janela)");
            });

            ui.separator();
            let effects = ["Normal", "Sombra", "Borda"].map(String::from);
            if let Some(effect) =
                Options::new("efeito", &effects, Some(new.effect()), OptionsLook::RadioRow).show(ui)
            {
                new.set_effect(effect);
            }
            ui.horizontal(|ui| {
                // Tamanho da fonte que está escolhida (cada uma guarda o seu)
                ui.label("Tamanho:");
                let mut size = new.size_percent();
                // Borda na cor da fonte selecionada na lista: é o tamanho
                // atual (o "100%" ao lado é um botão)
                let selected = ui.visuals().selection.bg_fill;
                egui::Frame::new()
                    .stroke(Stroke::new(2.0, selected))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::same(1))
                    .show(ui, |ui| {
                        ui.add(
                            egui::DragValue::new(&mut size)
                                .range(crate::style::SIZE_MIN..=crate::style::SIZE_MAX)
                                .speed(1.0)
                                .suffix("%"),
                        );
                    });
                if size != 100 && ui.button("100%").clicked() {
                    size = 100;
                }
                new.set_size_percent(size);
            });
            if panel.only_favorites {
                ui.weak("Só as preferidas: o tamanho vale para todas elas, para comparar.");
            }
            ui.weak(
                "Na lista: ↑ ↓ trocam a fonte (ou digite a primeira letra), ← → mudam \
                 o tamanho e Espaço marca a ☆. Tab passa pelos outros controles.",
            );
        });
    (new != *style).then_some(new)
}

/// Altura da lista de fontes (rola se não couber).
const FONT_LIST_HEIGHT: f32 = 220.0;

/// O que aconteceu na janela de texto.
pub enum TextPanelEvent {
    /// Ctrl+S: o rascunho vai para a tela.
    Save,
    /// Esc com o cursor no texto: descarta e fecha.
    Discard,
}

/// Janela (t e) para editar o texto da letra. Edita um rascunho (`draft`):
/// a letra na tela só muda com Ctrl+S; Esc ou fechar descarta. Só a janela
/// hospedeira (`primary`) lê Ctrl+S e Esc (as cópias nos projetores só
/// acompanham).
pub fn draw_text_panel(
    ctx: &egui::Context,
    open: &mut bool,
    draft: &mut String,
    focus: bool,
    slide: (usize, usize),
    primary: bool,
) -> Option<TextPanelEvent> {
    let mut event = None;
    if primary && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S)) {
        event = Some(TextPanelEvent::Save);
    }
    let esc = ctx.input(|i| i.key_pressed(Key::Escape));
    draggable_off_screen(
        egui::Window::new("Texto da letra")
            .open(open)
            .collapsible(false)
            .resizable(true)
            .default_width(420.0)
            .default_pos(Pos2::new(380.0, 20.0)),
        ctx,
        "texto",
    )
    .show(ctx, |ui| {
        ui.weak("Uma linha em branco separa os slides.");
        let editor = egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(draft)
                        .desired_rows(10)
                        .desired_width(f32::INFINITY),
                )
            })
            .inner;
        if focus {
            editor.request_focus();
        }
        // O Esc tira o cursor do texto (o egui faz isso): aqui, também
        // descarta e fecha. Sem o cursor no texto, o Esc normal fecha.
        if primary && esc && editor.lost_focus() {
            event = Some(TextPanelEvent::Discard);
        }
        ui.horizontal(|ui| {
            let (shown, total) = slide;
            match total {
                0 => ui.label("Sem texto"),
                1 => ui.label("1 slide"),
                _ => ui.label(format!("Slide {} de {}", shown + 1, total)),
            };
            if *draft != crate::style::SAMPLE_LYRICS && ui.button("Texto de exemplo").clicked() {
                *draft = crate::style::SAMPLE_LYRICS.to_string();
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Salvar (Ctrl+S)").clicked() {
                event = Some(TextPanelEvent::Save);
            }
            ui.weak("Esc descarta as alterações");
        });
    });
    event
}

/// Cor de amostra de cada grupo na janela de filtros.
pub(super) fn family_color(name: &str) -> Color32 {
    let hex = match name {
        "Rosa" => "#ec4899",
        "Vermelho" => "#dc2626",
        "Laranja" => "#ea7a0c",
        "Bege" => "#c8a47e",
        "Amarelo" => "#eab308",
        "Verde" => "#16a34a",
        "Ciano" => "#06b6d4",
        "Azul" => "#2563eb",
        "Roxo" => "#7c3aed",
        _ => "#6b7280",
    };
    Color32::from_hex(hex).unwrap_or(Color32::GRAY)
}

/// O que foi clicado na janela de filtros.
/// Janela (tecla f) de filtros: avaliação, tipo, emenda e grupo de cor. A
/// lista de cores é a principal da janela (↑ ↓ andam nela sem precisar do
/// Tab); a, t e l circulam os outros filtros (tratados em `window_actions`).
/// As cores vêm da análise (configurações, aba Análise de vídeos);
/// `analyzing` é o andamento dela (feitos, total).
pub fn draw_filter_panel(
    ctx: &egui::Context,
    open: &mut bool,
    state: &AppState,
    analyzing: Option<(usize, usize)>,
) -> Option<Action> {
    let mut event = None;
    draggable_off_screen(
        egui::Window::new("Filtros")
            .open(open)
            .collapsible(false)
            .resizable(false)
            .default_width(260.0)
            .default_pos(Pos2::new(20.0, 20.0)),
        ctx,
        "filtros",
    )
    .show(ctx, |ui| {
        ui.set_max_width(300.0);
        let mut set = |action| event = Some(action);
        section_title(
            ui,
            "Avaliação",
            Some(&own_key(Win::Filters, Action::CycleRatingFilter)),
        );
        let rating =
            |f: RatingFilter| format!("{} ({})", f.label(), state.count_with(|s| s.rating = f));
        if let Some(f) = choice(
            ui,
            "Avaliação",
            &RatingFilter::ALL,
            state.filters().rating,
            rating,
            OptionsLook::Chips,
        ) {
            set(Action::SetRatingFilter(f));
        }
        ui.add_space(SECTION_GAP);
        section_title(
            ui,
            "Tipo",
            Some(&own_key(Win::Filters, Action::CycleKindFilter)),
        );
        let kind = |f: KindFilter| format!("{} ({})", f.label(), state.count_with(|s| s.kind = f));
        if let Some(f) = choice(
            ui,
            "Tipo",
            &KindFilter::ALL,
            state.filters().kind,
            kind,
            OptionsLook::Chips,
        ) {
            set(Action::SetKindFilter(f));
        }
        ui.add_space(SECTION_GAP);
        section_title(
            ui,
            "Emenda do loop",
            Some(&own_key(Win::Filters, Action::CycleLoopFilter)),
        );
        let seam = |f: LoopFilter| format!("{} ({})", f.label(), state.count_with(|s| s.loop_ = f));
        if let Some(f) = choice(
            ui,
            "Emenda do loop",
            &LoopFilter::ALL,
            state.filters().loop_,
            seam,
            OptionsLook::Chips,
        ) {
            set(Action::SetLoopFilter(f));
        }
        ui.add_space(SECTION_GAP);
        section_title(ui, "Cor", Some("↑ ↓"));
        if state.has_analysis() {
            let options = state.color_options();
            let current = state.filters().color.as_deref();
            let selected = options.iter().position(|(o, _)| o.as_deref() == current);
            let out = ListBox::new("Cor", options.len(), selected)
                .default_focus()
                .show(ui, |ui, i, selected| {
                    let (option, count) = &options[i];
                    ui.horizontal(|ui| {
                        color_swatch(ui, option.as_deref());
                        let label = format!("{} ({})", option.as_deref().unwrap_or("Todas"), count);
                        ui.add(egui::Button::selectable(selected, label).sense(Sense::CLICK))
                            .clicked()
                    })
                    .inner
                });
            if let Some(i) = out.picked {
                event = Some(Action::SetColorFilter(i));
            }
            ui.add_space(4.0);
            let video = |action| key_for(Place::Video, action).unwrap_or_default().0;
            ui.weak(format!(
                "{} {} trocam o vídeo · {} galeria · {} limpa tudo · {} ou Esc fecha",
                video(Action::Prev),
                video(Action::Next),
                video(Action::ToggleGallery),
                own_key(Win::Filters, Action::ClearFilters),
                own_key(Win::Filters, Action::ToggleFilterPanel),
            ));
            ui.separator();
        } else {
            ui.label("As cores dos vídeos desta pasta ainda não foram analisadas.");
            ui.weak("A análise fica nas configurações (Ctrl+,), aba Análise de vídeos.");
        }
        if let Some((done, total)) = analyzing {
            ui.weak(format!("Analisando os vídeos… {} de {}", done, total));
        }
    });
    event
}

/// O quadradinho da cor de um grupo na lista de cores ("Todas": um
/// arco-íris pequeno).
fn color_swatch(ui: &mut egui::Ui, group: Option<&str>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
    match group {
        Some(g) => {
            ui.painter().rect_filled(rect, 3.0, family_color(g));
        }
        None => {
            let colors = ["Vermelho", "Amarelo", "Verde", "Azul"];
            let w = rect.width() / colors.len() as f32;
            for (k, c) in colors.iter().enumerate() {
                let r = Rect::from_min_size(
                    rect.min + Vec2::new(w * k as f32, 0.0),
                    Vec2::new(w, rect.height()),
                );
                ui.painter().rect_filled(r, 0.0, family_color(c));
            }
        }
    }
}

/// Janela (Shift+X) que confirma e manda para a lixeira os vídeos marcados
/// para excluir. Devolve [`Action::ConfirmPurge`] quando o usuário confirma.
pub fn draw_purge_panel(
    ctx: &egui::Context,
    bar: BottomBar,
    open: &mut bool,
    plan: &crate::curation::PurgePlan,
) -> Option<Action> {
    let mut confirmed = None;
    let mut cancel = false;
    egui::Window::new("Apagar excluídos")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_width(380.0)
        .anchor(Align2::CENTER_CENTER, bar.center_offset(ctx))
        .show(ctx, |ui| {
            if plan.is_empty() {
                ui.label("Nenhum vídeo marcado para excluir (x).");
                return;
            }
            let n = plan.to_delete.len();
            if n > 0 {
                ui.label(format!(
                    "{} vídeo(s) marcado(s) com x ({}) vão para a lixeira:",
                    n,
                    size_label(plan.total_bytes())
                ));
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (name, size) in &plan.to_delete {
                            ui.horizontal(|ui| {
                                ui.label(name);
                                ui.weak(size_label(*size));
                            });
                        }
                    });
            }
            if !plan.orphans.is_empty() {
                ui.add_space(4.0);
                ui.weak(format!(
                    "Também tira do {} {} marcação(ões) de vídeos que não existem mais.",
                    crate::curation::CURATION_FILE,
                    plan.orphans.len()
                ));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let label = if n > 0 {
                    format!("Mover {} para a lixeira", n)
                } else {
                    "Limpar as marcações".to_string()
                };
                let button =
                    egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(RED);
                if ui.add(button).clicked() {
                    confirmed = Some(Action::ConfirmPurge);
                }
                if ui.button("Cancelar").clicked() {
                    cancel = true;
                }
            });
            ui.weak("Dá para recuperar os vídeos pela lixeira do sistema.");
        });
    if cancel {
        *open = false;
    }
    confirmed
}

/// Id fixo do campo de busca de fonte (com o foco nele, ↑ ↓ ainda andam na
/// lista).
fn font_search_id() -> egui::Id {
    egui::Id::unique("busca-fonte")
}

/// Nome e versão do app ("Curador de Vídeos em Loop" e a do Cargo.toml), para a lista
/// de atalhos, as configurações e o --version: quem testa sabe qual .exe
/// está rodando.
pub fn app_version() -> &'static str {
    concat!("Curador de Vídeos em Loop ", env!("CARGO_PKG_VERSION"))
}

/// Janela de atalhos (? ou F1): todas as teclas e cliques, por assunto. Em
/// telas largas, em duas ou três colunas, para caber sem rolar; se ainda
/// assim faltar altura (telas pequenas), rola.
pub fn draw_help_panel(ctx: &egui::Context, bar: BottomBar, open: &mut bool) {
    // Só a área acima da barra: a janela não cobre a barra
    let screen = bar.free_rect(ctx);
    let sections = super::SECTIONS;
    // Seções de cada coluna, com alturas parecidas
    let columns: Vec<&[super::Section]> = if screen.width() >= 1500.0 {
        vec![&sections[..2], &sections[2..4], &sections[4..]]
    } else if screen.width() >= 1100.0 {
        vec![&sections[..3], &sections[3..]]
    } else {
        vec![sections]
    };
    // A janela toda (título incluído) quase da altura da tela
    let max_height = (screen.height() - 60.0).max(120.0);
    // Dá para arrastar (para os lados, para ler o que não coube numa tela
    // pequena), mas abre sempre no centro (não onde foi deixada da outra vez)
    let window = draggable_off_screen(
        egui::Window::new("Atalhos")
            .open(open)
            .collapsible(false)
            .resizable(false)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(screen.center()),
        ctx,
        HELP_WINDOW,
    );
    let layer = egui::LayerId::new(egui::Order::Middle, help_window_id());
    let opening = !ctx.memory(|m| m.areas().visible_last_frame(&layer));
    let window = if opening {
        window.current_pos(screen.center())
    } else {
        window
    };
    window.show(ctx, |ui| {
        egui::ScrollArea::vertical()
            .max_height(max_height)
            // Só rola se não couber nem com a altura da tela toda
            .min_scrolled_height(max_height)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    for (i, column) in columns.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(28.0);
                        }
                        ui.vertical(|ui| help_sections(ui, column));
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "? ou F1 abre e fecha esta lista; Esc fecha.   {}",
                        app_version()
                    ))
                    .color(NOTE_COLOR),
                );
            });
    });
}

/// Boas-vindas, sem pasta aberta (a primeira vez): o app aparece antes da
/// janela de escolher a pasta, que só abre pelo botão ou pelo Ctrl+O.
pub fn draw_welcome(ctx: &egui::Context, bar: BottomBar) -> Option<Action> {
    let mut action = None;
    egui::Window::new("Curador de Vídeos em Loop")
        .id(egui::Id::unique("boas-vindas"))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, bar.center_offset(ctx))
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(
                "Escolha a pasta onde estão os vídeos de fundo. O app mostra um \
                 de cada vez, com a letra por cima, para você marcar os que \
                 valem a pena.",
            );
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                let button = egui::Button::new(
                    RichText::new("Escolher a pasta dos vídeos (Ctrl+O)").size(16.0),
                );
                if ui.add(button).clicked() {
                    action = Some(Action::ChangeFolder);
                }
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new("Nas próximas vezes, o app já abre na última pasta usada.")
                    .color(NOTE_COLOR),
            );
        });
    action
}

/// Contorno amarelo no controle com o foco do teclado (Tab): o realce do
/// egui quase não aparece. Os campos de texto já mostram o cursor e a borda.
pub fn draw_focus_ring(ctx: &egui::Context) {
    let Some(id) = ctx.memory(|m| m.focused()) else {
        return;
    };
    // No título e no X o foco só passa (ver `skip_close_button`): sem o
    // contorno, que piscaria
    if ctx.text_edit_focused() || in_title_bar(ctx, id) {
        return;
    }
    let Some(resp) = ctx.read_response(id) else {
        return;
    };
    // Numa lista que rola, só a parte visível do controle (interact_rect)
    if resp.interact_rect.is_negative() || resp.interact_rect.area() <= 0.0 {
        return;
    }
    ctx.layer_painter(resp.layer_id).rect_stroke(
        resp.interact_rect.expand(FOCUS_RING_GAP),
        CornerRadius::same(4),
        Stroke::new(FOCUS_RING_WIDTH, YELLOW),
        egui::StrokeKind::Outside,
    );
}

/// O título e o X de fechar das janelas não são paradas do Tab, como nos
/// diálogos de desktop (arrasta-se com o mouse; o Esc fecha). O egui não
/// deixa tirá-los do Tab: o título (das janelas que se arrastam) tem o id
/// `"__title_click"` da janela, e o X é o controle pequeno no canto de cima,
/// à direita. Se o foco do teclado caiu num deles, anota o sentido (Tab ou
/// Shift+Tab), e [`pass_close_button`] o passa adiante no quadro seguinte.
/// Numa janela sem outro controle (a lista de atalhos), o foco ia e voltava
/// entre os dois para sempre: depois de [`MAX_SKIPS`] seguidos, ele sai.
pub fn skip_close_button(ctx: &egui::Context) {
    let Some((id, via)) = ctx.memory(|m| m.focused().zip(m.focused_via())) else {
        return;
    };
    if !matches!(
        via,
        egui::FocusDirection::Next | egui::FocusDirection::Previous
    ) {
        return;
    }
    let skips = ctx.data(|d| d.get_temp::<usize>(skips_id())).unwrap_or(0);
    if !in_title_bar(ctx, id) {
        ctx.data_mut(|d| d.remove::<usize>(skips_id()));
    } else if skips >= MAX_SKIPS {
        ctx.data_mut(|d| d.remove::<usize>(skips_id()));
        ctx.memory_mut(|m| m.surrender_focus(id));
    } else {
        ctx.data_mut(|d| {
            d.insert_temp(close_skip_id(), via);
            d.insert_temp(skips_id(), skips + 1);
        });
        ctx.request_repaint();
    }
}

/// O controle `id` é o título de uma janela ou o X de fechar dela.
fn in_title_bar(ctx: &egui::Context, id: egui::Id) -> bool {
    let Some(resp) = ctx.read_response(id) else {
        return false;
    };
    let window_id = resp.layer_id.id;
    let Some(window) = ctx.memory(|m| m.area_rect(window_id)) else {
        return false;
    };
    let close = resp.rect.width() <= CLOSE_BUTTON_ZONE
        && resp.rect.right() >= window.right() - CLOSE_BUTTON_ZONE
        && resp.rect.top() <= window.top() + CLOSE_BUTTON_ZONE;
    let title = id == window_id.with("__title_click");
    resp.layer_id.order == egui::Order::Middle && (close || title)
}

/// Quantos controles do título (ele e o X) o Tab pula seguidos, no máximo.
const MAX_SKIPS: usize = 2;

fn skips_id() -> egui::Id {
    egui::Id::unique("pulos-do-titulo")
}

/// Passa adiante o foco que caiu no X (ver [`skip_close_button`]). Chamar
/// antes de desenhar as janelas.
pub fn pass_close_button(ctx: &egui::Context) {
    if let Some(via) = ctx.data_mut(|d| d.remove_temp::<egui::FocusDirection>(close_skip_id())) {
        ctx.memory_mut(|m| m.move_focus(via));
    }
}

/// Distância do canto da janela em que fica o X de fechar.
const CLOSE_BUTTON_ZONE: f32 = 48.0;

fn close_skip_id() -> egui::Id {
    egui::Id::unique("pular-o-x")
}

/// O controle clicado numa janela fica com o foco, como se tivesse chegado
/// nele pelo Tab: as setas e o Tab continuam dali.
pub fn focus_clicked_control(ctx: &egui::Context) {
    let Some(id) = ctx.interaction_snapshot(|s| s.clicked) else {
        return;
    };
    // O título (arrastado) e o X não ficam com o foco
    let in_window = ctx
        .read_response(id)
        .is_some_and(|r| r.sense.is_focusable() && r.layer_id.order == egui::Order::Middle)
        && !in_title_bar(ctx, id);
    if in_window {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

/// Afastamento e espessura do contorno do foco do teclado.
const FOCUS_RING_GAP: f32 = 2.0;
const FOCUS_RING_WIDTH: f32 = 2.0;

/// Espaço entre as seções de uma janela (filtros, atalhos).
pub(super) const SECTION_GAP: f32 = 12.0;

/// Título de seção das janelas, no amarelo do app, com a tecla que a
/// controla em cinza ao lado (os filtros: "Tipo  t").
/// A tecla de `action` com a janela `win` aberta (ver
/// [`super::WINDOW_KEYS`]).
fn own_key(win: Win, action: Action) -> String {
    key_for(Place::Window(win), action).unwrap_or_default().0
}

/// Quanto do título de uma janela fica na tela quando ela é arrastada para
/// fora: a altura dele, embaixo; a largura, nos lados.
const TITLE_LEFT_VISIBLE: Vec2 = Vec2::new(120.0, 36.0);

/// A janela `window` (de id `name`) pode ser arrastada para fora da tela,
/// para baixo e para os lados, até sobrar só um pedaço do título dela (por
/// onde se arrasta de volta): para ver a letra grande, ou o vídeo, atrás.
/// Para cima, só até a borda (o título não sumiria). O egui só deixa a
/// janela inteira dentro do retângulo dado: ele passa da tela o tamanho da
/// janela (a do quadro anterior) menos o pedaço do título.
pub(super) fn draggable_off_screen<'a>(
    window: egui::Window<'a>,
    ctx: &egui::Context,
    name: &str,
) -> egui::Window<'a> {
    let id = window_id(name);
    let mut limits = ctx.content_rect();
    if let Some(size) = ctx.memory(|m| m.area_rect(id)).map(|r| r.size()) {
        let out = (size - TITLE_LEFT_VISIBLE).max(Vec2::ZERO);
        limits.min.x -= out.x;
        limits.max.x += out.x;
        limits.max.y += out.y;
    }
    window.id(id).constrain_to(limits)
}

/// O id de uma janela que pode sair da tela (ver [`draggable_off_screen`]).
pub(super) fn window_id(name: &str) -> egui::Id {
    egui::Id::unique(("janela", name))
}

fn section_title(ui: &mut egui::Ui, title: &str, key: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().size(15.0).color(YELLOW));
        if let Some(key) = key {
            ui.label(RichText::new(format!("({key})")).color(NOTE_COLOR));
        }
    });
    ui.add_space(2.0);
}

const HELP_WINDOW: &str = "atalhos";

fn help_window_id() -> egui::Id {
    window_id(HELP_WINDOW)
}

fn help_sections(ui: &mut egui::Ui, sections: &[super::Section]) {
    for (i, section) in sections.iter().enumerate() {
        if i > 0 {
            ui.add_space(SECTION_GAP - 4.0);
        }
        // Na seção dos arquivos, a legenda das cores das teclas
        let legend = section
            .touches_files()
            .then_some("verde cria · vermelho apaga");
        section_title(ui, section.title, legend);
        egui::Grid::new(("atalhos", section.title))
            .num_columns(2)
            // Mesma largura mínima para a coluna das teclas em todas as
            // seções: as descrições ficam alinhadas uma embaixo da outra
            .min_col_width(110.0)
            .spacing([12.0, 2.0])
            .show(ui, |ui| {
                for s in section.shortcuts {
                    let mut job = egui::text::LayoutJob::default();
                    super::keys_job(&mut job, &s.keys(), s.files, TEXT_COLOR);
                    ui.label(job);
                    ui.label(s.description);
                    ui.end_row();
                }
            });
    }
}

/// Resoluções comuns de projetores e telas, para escolher com um clique.
const COMMON_SCREENS: &[(i32, i32)] = &[
    (1024, 768),
    (1280, 720),
    (1280, 800),
    (1366, 768),
    (1920, 1080),
    (1920, 1200),
];

/// Na janela de monitores: liga e desliga a tela simulada, a resolução dela
/// e como ela aparece na projeção. Desligada, as escolhas continuam à vista
/// (apagadas) e guardadas.
fn simulated_screen_choice(ui: &mut egui::Ui, sim: SimulatedScreen, actions: &mut Vec<Action>) {
    let mut on = sim.on;
    if ui.checkbox(&mut on, "Simular outra tela").changed() {
        actions.push(Action::ToggleSimulation);
    }
    ui.add_enabled_ui(sim.on, |ui| {
        let (mut width, mut height) = sim.size;
        let (w, h) = (&mut width, &mut height);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(w).range(320..=7680).suffix(" largura"));
            ui.label("×");
            ui.add(egui::DragValue::new(h).range(240..=4320).suffix(" altura"));
            ui.label(RichText::new(crate::aspect::label(*w, *h)).color(NOTE_COLOR));
        });
        ui.add_space(4.0);
        let labels: Vec<String> = COMMON_SCREENS
            .iter()
            .map(|(cw, ch)| format!("{cw}×{ch}"))
            .collect();
        // Outra resolução (digitada): nenhum botão escolhido
        let chosen = COMMON_SCREENS.iter().position(|&s| s == (*w, *h));
        if let Some(i) = Options::new("Resolução", &labels, chosen, OptionsLook::Chips).show(ui) {
            (*w, *h) = COMMON_SCREENS[i];
        }
        if (width, height) != sim.size {
            actions.push(Action::SetSimulatedSize(width, height));
        }
        // Como os botões das resoluções: o escolhido em azul (o mesmo que o r)
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(format!(
                "Na projeção ({}):",
                own_key(Win::Monitors, Action::ToggleSimulatedSize)
            ));
            let sizes = [false, true];
            let label = |exact| {
                if exact {
                    "tamanho real"
                } else {
                    "o maior possível"
                }
                .to_string()
            };
            if let Some(exact) = choice(
                ui,
                "Na projeção",
                &sizes,
                sim.exact,
                label,
                OptionsLook::Chips,
            ) {
                if exact != sim.exact {
                    actions.push(Action::ToggleSimulatedSize);
                }
            }
        });
    });
    ui.label(
        RichText::new(format!(
            "{} liga e desliga a simulação; {} troca o tamanho na projeção",
            own_key(Win::Monitors, Action::ToggleSimulation),
            own_key(Win::Monitors, Action::ToggleSimulatedSize)
        ))
        .size(12.0)
        .color(NOTE_COLOR),
    );
}

/// Pergunta se analisa os vídeos sem análise (modo "perguntar antes").
/// Devolve Some(true) para analisar, Some(false) para "agora não".
pub fn draw_analysis_prompt(ctx: &egui::Context, bar: BottomBar, pending: usize) -> Option<bool> {
    let mut answer = None;
    egui::Window::new("Analisar os vídeos?")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, bar.center_offset(ctx))
        .show(ctx, |ui| {
            ui.label(format!(
                "{} vídeo(s) desta pasta ainda não foram analisados.",
                pending
            ));
            ui.weak("A análise roda em segundo plano; dá para usar o app enquanto isso.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Analisar agora").clicked() {
                    answer = Some(true);
                }
                if ui.button("Agora não").clicked() {
                    answer = Some(false);
                }
            });
            ui.weak("Dá para mudar isso nas configurações (Ctrl+,), aba Análise de vídeos.");
        });
    answer
}

/// Texto normal dos popups.
pub const TEXT_COLOR: Color32 = Color32::from_gray(230);
/// Texto secundário (notas, dicas de tecla): mais apagado que o normal, mas
/// ainda legível sobre o fundo escuro das janelas.
pub const NOTE_COLOR: Color32 = Color32::from_gray(190);

/// Cores de texto com mais contraste em todas as janelas (o padrão do egui
/// deixa o texto cinza e as notas quase sumindo).
pub fn setup_visuals(ctx: &egui::Context) {
    // Sempre escuro: no Windows com tema claro o egui seguia o sistema e o
    // texto claro abaixo sumia no fundo branco dos popups.
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals.override_text_color = None;
        s.visuals.widgets.noninteractive.fg_stroke.color = TEXT_COLOR;
        s.visuals.widgets.inactive.fg_stroke.color = TEXT_COLOR;
        s.visuals.weak_text_color = Some(NOTE_COLOR);
        // Janelas com mais respiro que o padrão (8), principalmente nas
        // laterais: o texto não fica encostado na borda
        s.spacing.window_margin = egui::Margin::symmetric(24, 14);
    });
}

#[cfg(test)]
mod help_tests {
    use eframe::egui;
    #[test]
    /// O egui começa uma janela com 420 de altura; a de atalhos tem que
    /// crescer até caber a lista, se a tela deixar (sem rolar à toa).
    fn janela_de_atalhos_cresce_ate_caber() {
        let ctx = egui::Context::default();
        // Fontes maiores que as padrão, como as do app (o conteúdo passa dos
        // 420 de altura que o egui dá à janela no começo)
        ctx.all_styles_mut(|st| {
            for font in st.text_styles.values_mut() {
                font.size *= 1.6;
            }
        });
        let mut rect = None;
        for _ in 0..5 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1920.0, 1124.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let mut open = true;
                super::draw_help_panel(ui.ctx(), super::BottomBar::default(), &mut open);
            });
            out.textures_delta.clear();
            rect = ctx.memory(|m| m.area_rect(super::help_window_id()));
        }
        let rect = rect.expect("janela desenhada");
        // A lista (452 de altura com estas fontes) mais o título
        assert!(
            rect.height() > 480.0,
            "janela com {} de altura",
            rect.height()
        );
        // E no centro da tela
        assert!((rect.center().y - 1124.0 / 2.0).abs() < 1.0);
    }
}

#[cfg(test)]
mod keyboard_tests {
    use super::*;
    use crate::fonts::{Face, Family};
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct Fonts {
        style: LyricsStyle,
        ui: FontPanelUi,
        open: bool,
        catalog: FontCatalog,
        actions: Vec<Action>,
    }

    fn family(name: &str, weights: &[u16]) -> Family {
        let faces = weights
            .iter()
            .map(|&weight| Face {
                weight,
                italic: false,
                stretch_distance: 0,
                path: Default::default(),
                index: 0,
            })
            .collect();
        Family {
            name: name.to_string(),
            faces,
        }
    }

    /// A janela de fonte como no app: primeiro o mapa de teclas, depois a
    /// janela.
    fn fonts_harness() -> Harness<'static, Fonts> {
        let catalog = FontCatalog::from_families(vec![
            family("Arial", &[400, 700]),
            family("Bitter", &[300, 400, 700]),
            family("Cantarell", &[400]),
        ]);
        let style = LyricsStyle {
            font: Some(catalog.families[0].faces[0].choice("Arial")),
            ..Default::default()
        };
        // A ★ vem das fontes que o app carrega (aqui não importa o desenho)
        Harness::builder().allow_missing_glyphs().build_ui_state(
            |ui, st: &mut Fonts| {
                let ctx = ui.ctx().clone();
                let actions =
                    input_actions(&ctx, Keys::window(Win::Fonts, Place::Video), &Menu::None);
                st.actions.extend(actions);
                let shown = st.style.clone();
                if let Some(s) = draw_font_panel(
                    &ctx,
                    &mut st.open,
                    Some(&st.catalog),
                    &mut st.ui,
                    &shown,
                    false,
                ) {
                    st.style = s;
                }
            },
            Fonts {
                style,
                ui: FontPanelUi::default(),
                open: true,
                catalog,
                actions: Vec::new(),
            },
        )
    }

    fn font(h: &Harness<Fonts>) -> (String, u16) {
        let f = h.state().style.font.clone().expect("com fonte");
        (f.family, f.weight)
    }

    fn press(h: &mut Harness<Fonts>, key: Key) {
        h.key_press(key);
        h.run();
    }

    #[test]
    /// A janela de fonte sai da tela pelo título, para baixo e para os
    /// lados, até sobrar só um pedaço dele (para ver a letra grande atrás),
    /// e não some.
    fn janela_de_fonte_sai_da_tela_ate_sobrar_o_titulo() {
        let mut h = fonts_harness();
        h.run();
        let screen = h.ctx.content_rect();
        let window =
            |h: &Harness<Fonts>| h.ctx.memory(|m| m.area_rect(window_id("fonte"))).unwrap();
        assert!(window(&h).height() > TITLE_LEFT_VISIBLE.y + 100.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Arrasta pelo título, ao lado do nome
        let drag = |h: &mut Harness<Fonts>, by: Vec2| {
            let from = window(h).left_top() + Vec2::new(200.0, 12.0);
            let to = from + by;
            h.event(egui::Event::PointerMoved(from));
            h.step();
            h.event(button(from, true));
            h.step();
            for step in 1..=10 {
                h.event(egui::Event::PointerMoved(from + by * step as f32 / 10.0));
                h.step();
            }
            h.event(button(to, false));
            h.run();
            window(h)
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;
        let rect = drag(&mut h, Vec2::new(0.0, 5000.0));
        assert!(
            near(rect.top(), screen.bottom() - TITLE_LEFT_VISIBLE.y),
            "{rect:?}"
        );
        let rect = drag(&mut h, Vec2::new(5000.0, 0.0));
        assert!(
            near(rect.left(), screen.right() - TITLE_LEFT_VISIBLE.x),
            "{rect:?}"
        );
        let rect = drag(&mut h, Vec2::new(-10000.0, -10000.0));
        assert!(near(rect.right(), TITLE_LEFT_VISIBLE.x), "{rect:?}");
        assert!(near(rect.top(), 0.0), "{rect:?}");
    }

    #[test]
    /// O Tab não para no título nem no X; na lista de atalhos, que não tem
    /// outro controle, o foco não fica indo e voltando entre os dois.
    fn tab_nao_para_no_titulo() {
        let mut h = Harness::builder().allow_missing_glyphs().build_ui_state(
            |ui, open: &mut bool| {
                let ctx = ui.ctx().clone();
                pass_close_button(&ctx);
                draw_help_panel(&ctx, BottomBar::default(), open);
                skip_close_button(&ctx);
                draw_focus_ring(&ctx);
            },
            true,
        );
        h.run();
        // O contorno amarelo do foco, entre o que foi desenhado
        let ring = |h: &Harness<bool>| {
            h.output().shapes.iter().any(|c| {
                matches!(&c.shape, egui::epaint::Shape::Rect(r)
                    if r.stroke.color == YELLOW && r.stroke.width == FOCUS_RING_WIDTH)
            })
        };
        for _ in 0..3 {
            h.event(egui::Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            // Nem por um quadro o contorno aparece no título
            for _ in 0..4 {
                h.step();
                assert!(!ring(&h));
            }
            // Antes, não parava de redesenhar (o foco pulava a cada quadro)
            h.run();
            assert_eq!(h.ctx.memory(|m| m.focused()), None);
        }
    }

    #[test]
    /// A lista de atalhos sai da tela pelos lados (para ler o que não coube
    /// numa tela pequena) e, fechada, abre de novo no centro.
    fn atalhos_arrastam_e_abrem_no_centro() {
        let mut h = Harness::builder().allow_missing_glyphs().build_ui_state(
            |ui, open: &mut bool| {
                if *open {
                    draw_help_panel(ui.ctx(), BottomBar::default(), open);
                }
            },
            true,
        );
        h.run();
        let window = |h: &Harness<bool>| h.ctx.memory(|m| m.area_rect(help_window_id())).unwrap();
        let screen = h.ctx.content_rect();
        let center = window(&h).center();
        assert!((center.x - screen.center().x).abs() < 1.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let from = window(&h).left_top() + Vec2::new(120.0, 12.0);
        let by = Vec2::new(-5000.0, 0.0);
        h.event(egui::Event::PointerMoved(from));
        h.step();
        h.event(button(from, true));
        h.step();
        for step in 1..=10 {
            h.event(egui::Event::PointerMoved(from + by * step as f32 / 10.0));
            h.step();
        }
        h.event(button(from + by, false));
        h.run();
        assert!((window(&h).right() - TITLE_LEFT_VISIBLE.x).abs() < 1.0);
        *h.state_mut() = false;
        h.run();
        *h.state_mut() = true;
        h.run();
        assert!((window(&h).center().x - screen.center().x).abs() < 1.0);
    }

    #[test]
    fn janela_de_fonte_pelo_teclado() {
        let mut h = fonts_harness();
        // Sem nada com foco, as setas são da lista
        press(&mut h, Key::ArrowDown);
        assert_eq!(font(&h), ("Bitter".into(), 400));
        // ← → mudam o tamanho, o Espaço marca a ☆
        press(&mut h, Key::ArrowRight);
        assert_eq!(h.state().style.size_percent(), 110);
        press(&mut h, Key::Space);
        assert!(h.state().style.favorite_fonts.contains("Bitter"));
        // A primeira letra pula
        h.event(egui::Event::Text("c".into()));
        h.run();
        assert_eq!(font(&h).0, "Cantarell");
        press(&mut h, Key::ArrowUp);
        assert_eq!(font(&h).0, "Bitter");
        // Tab sai da lista para o Peso; ↓ troca o peso, e não a fonte
        press(&mut h, Key::Tab);
        press(&mut h, Key::ArrowDown);
        assert_eq!(font(&h), ("Bitter".into(), 700));
        // Aberto (Espaço), as setas continuam no Peso
        press(&mut h, Key::Space);
        press(&mut h, Key::ArrowUp);
        assert_eq!(font(&h), ("Bitter".into(), 400));
        // O primeiro Esc fecha só o combo; o segundo fecha a janela
        press(&mut h, Key::Escape);
        assert!(!h.state().actions.contains(&Action::Escape));
        press(&mut h, Key::Escape);
        assert!(h.state().actions.contains(&Action::Escape));
        // Nenhuma tecla virou atalho do vídeo atrás
        assert_eq!(h.state().actions, [Action::Escape]);
    }

    struct Settings {
        settings: crate::settings::Settings,
        tab: SettingsTab,
        open: bool,
        actions: Vec<Action>,
    }

    fn settings_harness() -> Harness<'static, Settings> {
        Harness::builder().build_ui_state(
            |ui, st: &mut Settings| {
                let ctx = ui.ctx().clone();
                st.actions.extend(input_actions(
                    &ctx,
                    Keys::window(Win::Settings, Place::Video),
                    &Menu::None,
                ));
                pass_close_button(&ctx);
                let status = AnalysisStatus {
                    running: None,
                    pending: 0,
                    total: 0,
                    error: None,
                };
                let shown = st.settings.clone();
                if let Some(SettingsEvent::Changed(s)) = draw_settings_panel(
                    &ctx,
                    BottomBar::default(),
                    &mut st.open,
                    &mut st.tab,
                    &shown,
                    &status,
                ) {
                    st.settings = s;
                }
                focus_clicked_control(&ctx);
                skip_close_button(&ctx);
            },
            Settings {
                settings: Default::default(),
                tab: SettingsTab::Bitrate,
                open: true,
                actions: Vec::new(),
            },
        )
    }

    #[test]
    /// Na janela de monitores, cada clique volta como a ação da tecla que
    /// faz o mesmo (1, v, r), sem mexer em nada por fora.
    fn janela_de_monitores_devolve_as_acoes() {
        let monitor = Monitor {
            index: 0,
            name: "Projetor".into(),
            x: 0,
            y: 0,
            width: 1280,
            height: 800,
            primary: false,
        };
        let label = monitor.describe();
        // O ▶ vem das fontes que o app carrega (aqui não importa o desenho)
        let mut h = Harness::builder().allow_missing_glyphs().build_ui_state(
            move |ui, actions: &mut Vec<Action>| {
                let mut open = true;
                let simulated = SimulatedScreen {
                    on: true,
                    size: (1280, 800),
                    exact: false,
                };
                actions.extend(draw_monitor_panel(
                    ui.ctx(),
                    &mut open,
                    std::slice::from_ref(&monitor),
                    None,
                    &[false],
                    false,
                    simulated,
                ));
            },
            Vec::new(),
        );
        for clicked in [
            label.as_str(),
            "Simular outra tela",
            "1920×1080",
            "tamanho real",
        ] {
            h.get_by_label(clicked).click();
            h.run();
        }
        assert_eq!(
            h.state(),
            &[
                Action::ToggleMonitor(1),
                Action::ToggleSimulation,
                Action::SetSimulatedSize(1920, 1080),
                Action::ToggleSimulatedSize,
            ]
        );
    }

    #[test]
    fn configuracoes_pelo_teclado() {
        use crate::settings::BitrateAlert;
        let mut h = settings_harness();
        // Sem nada com foco, ↓ entra no primeiro controle (as abas, não o X)
        h.key_press(Key::ArrowDown);
        h.run();
        h.key_press(Key::ArrowDown);
        h.run();
        assert_eq!(h.state().tab, SettingsTab::Analysis);
        h.key_press(Key::ArrowUp);
        h.run();
        assert_eq!(h.state().tab, SettingsTab::Bitrate);
        // Tab: das abas para as opções do alerta; ↓ troca a opção
        h.key_press(Key::Tab);
        h.run();
        h.key_press(Key::ArrowDown);
        h.run();
        assert_eq!(h.state().settings.alerta_bitrate, BitrateAlert::ALL[1]);
        // Shift+Tab volta às abas, passando por cima do X
        h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
        h.run();
        h.key_press(Key::ArrowDown);
        h.run();
        assert_eq!(h.state().tab, SettingsTab::Analysis);
        // Nada virou atalho do vídeo atrás
        assert_eq!(h.state().actions, []);
    }
}
