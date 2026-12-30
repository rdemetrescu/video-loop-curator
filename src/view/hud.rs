//! O que aparece por cima da cena: a barra (HUD) com as informações e os
//! botões, os indicadores das marcações (desenhados com formas, sem depender
//! de emojis), a paleta de cores e os avisos rápidos.

use super::*;

pub(super) fn kbd_job(job: &mut LayoutJob, key: &str, files: Files) {
    // As teclas que mexem nos arquivos se destacam: verde as que gravam
    // arquivos novos, vermelho a que apaga
    let background = match files {
        Files::Creates => KBD_CREATES,
        Files::Deletes => KBD_DELETES,
        Files::None => KBD_BG,
    };
    job.append(
        &format!(" {} ", key),
        0.0,
        TextFormat {
            font_id: FontId::monospace(12.0),
            color: Color32::WHITE,
            background,
            ..Default::default()
        },
    );
}

pub(super) fn text_job(job: &mut LayoutJob, text: &str, color: Color32, leading: f32) {
    job.append(
        text,
        leading,
        TextFormat {
            font_id: FontId::proportional(14.0),
            color,
            ..Default::default()
        },
    );
}

pub(super) fn key_button(
    key: &str,
    label: &str,
    active: Option<Color32>,
    active_text: Color32,
) -> egui::Button<'static> {
    let mut job = LayoutJob::default();
    kbd_job(&mut job, key, Files::None);
    let text_color = if active.is_some() {
        active_text
    } else {
        Color32::WHITE
    };
    text_job(&mut job, label, text_color, 6.0);
    // Sem o foco do Tab: cada botão da barra já tem a tecla dele, e o Tab
    // fica para os controles das janelas
    let mut b = egui::Button::new(job)
        .corner_radius(6.0)
        .sense(egui::Sense::CLICK);
    b = match active {
        Some(c) => b.fill(c).stroke(Stroke::new(1.0, c)),
        None => b
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, BORDER_GRAY)),
    };
    b
}

/// Os atalhos do rodapé: só os principais, para caber numa linha mesmo em
/// telas de notebook (o resto fica na janela de atalhos).
pub(super) const FOOTER: &[(&[Action], &str)] = &[
    (&[Action::Prev, Action::Next], "Trocar"),
    (&[Action::ToggleMonitorPanel], "Monitores"),
    (&[Action::ToggleSettingsPanel], "Configurações"),
    (&[Action::ToggleHelpPanel], "Atalhos"),
];

/// O rodapé sem vídeos (nenhuma pasta aberta, ou uma pasta vazia): no lugar
/// de trocar de vídeo, abrir uma pasta.
pub(super) const FOOTER_EMPTY: &[(&[Action], &str)] = &[
    (&[Action::ChangeFolder], "Abrir uma pasta"),
    (&[Action::ToggleMonitorPanel], "Monitores"),
    (&[Action::ToggleSettingsPanel], "Configurações"),
    (&[Action::ToggleHelpPanel], "Atalhos"),
];

/// As teclas de um atalho como no rodapé: cada uma num "botão" escuro.
pub(super) fn keys_job(job: &mut LayoutJob, keys: &[String], files: Files, color: Color32) {
    for (k, key) in keys.iter().enumerate() {
        if k > 0 {
            text_job(job, " ", color, 0.0);
        }
        kbd_job(job, key, files);
    }
}

/// As teclas de `actions` em `place`, cada uma num "botão" escuro, e o
/// nome: um item do rodapé.
pub(super) fn footer_job(
    job: &mut LayoutJob,
    place: Place,
    actions: &[Action],
    label: &str,
    color: Color32,
) {
    for (k, action) in actions.iter().enumerate() {
        if k > 0 {
            text_job(job, " ", color, 0.0);
        }
        let (key, files) = key_for(place, *action).unwrap_or_default();
        kbd_job(job, &key, files);
    }
    text_job(job, label, color, 6.0);
}

/// A tecla de marcar como `status` (os botões da barra).
fn status_key(status: Status) -> String {
    key_for(Place::Video, Action::ToggleStatus(status))
        .unwrap_or_default()
        .0
}

/// Dicas de atalho, um item por label para que a quebra de linha (em janelas
/// estreitas) nunca separe a tecla do nome.
pub(super) fn shortcuts(ui: &mut egui::Ui, has_videos: bool) {
    let gray = Color32::from_gray(230);
    let items = if has_videos { FOOTER } else { FOOTER_EMPTY };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
        for (i, (actions, label)) in items.iter().enumerate() {
            let mut job = LayoutJob::default();
            footer_job(&mut job, Place::Video, actions, label, gray);
            if i + 1 < items.len() {
                text_job(&mut job, "  |  ", gray, 0.0);
            }
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
        }
    });
}

/// Paleta do vídeo: uma faixa com as cores principais, cada uma com largura
/// proporcional à presença dela no vídeo. Passando o mouse, mostra a família.
pub(super) fn draw_palette(ui: &mut egui::Ui, colors: &crate::analysis::VideoAnalysis) {
    let size = Vec2::new(90.0, 16.0);
    wrap_before(ui, size.x);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let mut x = rect.left();
    for sw in &colors.paleta {
        let Ok(color) = Color32::from_hex(&sw.cor) else {
            continue;
        };
        let w = sw.peso * size.x;
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w + 0.5, size.y)),
            0.0,
            color,
        );
        x += w;
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, Color32::from_white_alpha(80)),
        egui::StrokeKind::Inside,
    );
    response.on_hover_ui(|ui| {
        ui.strong(format!(
            "{} · brilho {:.0}%",
            colors.familia,
            colors.brilho * 100.0
        ));
        for sw in &colors.paleta {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
                if let Ok(c) = Color32::from_hex(&sw.cor) {
                    ui.painter().rect_filled(r, 2.0, c);
                }
                let of = if sw.nome.starts_with("Fundo") {
                    "da imagem"
                } else {
                    "das cores"
                };
                ui.label(format!("{} · {:.0}% {}", sw.nome, sw.parte * 100.0, of));
            });
        }
    });
}

/// Contador, filtro de cor, paleta, nome do vídeo e os dados dele (a primeira linha da
/// barra; também aparece sozinha segurando Shift nos modos mais limpos).
/// `video`: se há um vídeo na tela. Na galeria sem nenhum quadrinho (nenhum
/// vídeo passa pelos filtros), o vídeo atual não aparece, e os dados dele
/// também não.
/// O texto da linha de dados do vídeo, sem desenhar: o contador, os
/// filtros ligados e o vídeo atual, ou por que não há nenhum.
#[derive(Debug, PartialEq)]
pub(super) struct InfoText {
    /// "5 / 102"; "– / 102" com o atual fora do filtro.
    pub counter: String,
    /// Os filtros ligados: (rótulo, valor).
    pub filters: Vec<(Option<&'static str>, String)>,
    /// O vídeo atual, ou por que não há nenhum.
    pub current: Result<String, &'static str>,
}

impl InfoText {
    /// `video`: há um vídeo para mostrar (na galeria vazia, não).
    pub(super) fn of(state: &AppState, shown: &Shown, video: bool) -> Self {
        let current = match shown.name.as_ref().filter(|_| video) {
            Some(name) => Ok(name.clone()),
            None if !state.has_folder() => Err("Nenhuma pasta aberta."),
            None if state.video_names().is_empty() => Err("Nenhum vídeo encontrado nesta pasta."),
            None => Err("Nenhum vídeo passa pelos filtros (Shift+F desliga todos)."),
        };
        InfoText {
            counter: shown.counter.clone(),
            filters: state.filters().active(),
            current,
        }
    }
}

pub(super) fn info_row(ui: &mut egui::Ui, state: &AppState, shown: &Shown, video: bool) {
    let text = InfoText::of(state, shown, video);
    let info = &shown.info;
    egui::Frame::new()
        .fill(BLUE)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(&text.counter).strong().color(Color32::WHITE));
        });
    // Os filtros ligados: só a borda laranja, para chamar a atenção sem
    // parecer um alerta (os alertas laranja são cheios)
    for (label, value) in &text.filters {
        let label = label.map(|l| (l, NOTE_COLOR, false));
        outline_chip(ui, ORANGE, &[label, Some((value, Color32::WHITE, true))]);
    }
    // A tela simulada ligada (v): em amarelo, como no Ctrl+M, para não
    // esquecer que os selos e a projeção não são os da tela de verdade. Na
    // projeção, também como ela aparece (r troca)
    if let Some((w, h)) = info.simulated {
        let size = format!("{w}×{h}");
        let mode = info.simulated_exact.map(|exact| {
            let text = if exact {
                "· tamanho real"
            } else {
                "· ampliada"
            };
            (text, NOTE_COLOR, false)
        });
        outline_chip(
            ui,
            YELLOW,
            &[
                Some(("Tela simulada:", NOTE_COLOR, false)),
                Some((&size, YELLOW, true)),
                mode,
            ],
        )
        .on_hover_text("v volta à tela real; na projeção, r troca o tamanho");
    }
    let name = match text.current {
        Ok(name) => name,
        Err(why) => {
            ui.label(RichText::new(why).strong().size(14.0).color(Color32::WHITE));
            return;
        }
    };
    if let Some(colors) = &shown.colors {
        draw_palette(ui, colors);
    }
    ui.label(
        RichText::new(name)
            .strong()
            .size(14.0)
            .color(Color32::WHITE),
    );
    // O que não casa com a tela (resolução menor, outra proporção) ou pesa
    // demais vira um selo colorido; o resto é texto, com o número claro e a
    // unidade apagada (a unidade é o rótulo). Separador "·" dentro de cada
    // assunto e um espaço maior entre os assuntos.
    let mut previous: Option<(u8, bool)> = None; // (grupo, era selo)
    for field in info.fields(shown.look.speed) {
        let is_chip = field.alert != Alert::None;
        let group = field.kind.group();
        match previous {
            Some((g, _)) if g != group => ui.add_space(14.0),
            Some((_, was_chip)) if !was_chip && !is_chip => {
                ui.label(RichText::new("·").size(14.0).color(UNIT_COLOR));
            }
            Some(_) => ui.add_space(2.0),
            None => ui.add_space(6.0),
        }
        let response = match field.alert {
            Alert::None => ui.label(number_job(&field.text)),
            alert => {
                let (fill, color) = match alert {
                    Alert::Heavy => (RED, Color32::WHITE),
                    Alert::Cut => (PURPLE, Color32::WHITE),
                    Alert::Audio => (RED, Color32::WHITE),
                    _ => (ORANGE, Color32::BLACK),
                };
                chip(ui, &field.text, fill, color)
            }
        };
        response.on_hover_text(field.kind.hint());
        previous = Some((group, is_chip));
    }
}

/// Unidades e separadores da linha de dados do vídeo: bem mais apagados que
/// os números (brancos), mas ainda legíveis sobre a barra escura.
const UNIT_COLOR: Color32 = Color32::from_gray(150);

/// Texto de um dado do vídeo com os números brancos e o resto (unidades,
/// setas) apagado: "29,97 fps", "30 fps · 0,5× → 15 fps".
fn number_job(text: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (i, word) in text.split(' ').enumerate() {
        if i > 0 {
            text_job(&mut job, " ", UNIT_COLOR, 0.0);
        }
        let number = word.starts_with(|c: char| c.is_ascii_digit());
        let color = if number { Color32::WHITE } else { UNIT_COLOR };
        text_job(&mut job, word, color, 0.0);
    }
    job
}

/// Largura de um texto (uma linha), para medir um selo antes de desenhá-lo.
fn text_width(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x
}

/// Numa linha que quebra (`horizontal_wrapped`), passa para a linha de
/// baixo se um selo de `width` não cabe no resto desta: o egui só quebra
/// textos soltos, e um selo (uma moldura) passaria da borda, cortado.
fn wrap_before(ui: &mut egui::Ui, width: f32) {
    let at_start = ui.cursor().min.x <= ui.max_rect().min.x + 1.0;
    if !at_start && ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
}

/// Selo só com a borda (os filtros ligados, a tela simulada): os pedaços
/// (texto, cor, em negrito) lado a lado; os `None` ficam de fora.
fn outline_chip(
    ui: &mut egui::Ui,
    border: Color32,
    parts: &[Option<(&str, Color32, bool)>],
) -> egui::Response {
    const GAP: f32 = 5.0;
    let parts: Vec<_> = parts.iter().flatten().collect();
    let body = ui.style().text_styles[&egui::TextStyle::Body].size;
    let text: f32 = parts.iter().map(|(t, _, _)| text_width(ui, t, body)).sum();
    let gaps = GAP * parts.len().saturating_sub(1) as f32;
    // A margem da moldura (8 de cada lado) e a espessura da borda
    wrap_before(ui, text + gaps + 19.0);
    egui::Frame::new()
        .stroke(Stroke::new(1.5, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (text, color, strong) in parts {
                    let mut rich = RichText::new(*text).color(*color);
                    if *strong {
                        rich = rich.strong();
                    }
                    ui.label(rich);
                }
            });
        })
        .response
}

/// Selo de alerta nos dados do vídeo (laranja: não casa com a tela;
/// vermelho: arquivo pesado).
fn chip(ui: &mut egui::Ui, text: &str, fill: Color32, color: Color32) -> egui::Response {
    wrap_before(ui, text_width(ui, text, 14.0) + 16.0);
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).strong().size(14.0).color(color))
        })
        .inner
}

/// Fundo da barra inferior e da linha de informações: quase opaco, para o
/// texto continuar legível sobre vídeos claros (faíscas, raios de luz).
const BAR_FILL: Color32 = Color32::from_rgba_unmultiplied_const(15, 15, 15, 230);

/// Só a linha de informações, no canto da barra (Shift segurado nos modos
/// "só indicadores" e "só vídeo").
/// `screen`: a área da cena (a tela toda, ou a tela simulada na projeção).
pub(super) fn draw_info_overlay(
    ctx: &egui::Context,
    screen: Rect,
    state: &AppState,
    shown: &Shown,
    indicators: Option<Rect>,
) -> Rect {
    // Até os indicadores do canto direito (desenhados antes, neste quadro):
    // numa tela estreita, os dados quebram em mais linhas em vez de passar
    // por cima deles
    let indicators = indicators.map_or(0.0, |r| r.width());
    let gap = if indicators > 0.0 {
        indicators + 16.0
    } else {
        0.0
    };
    // A moldura tem 14 de margem de cada lado
    let max_width = (screen.width() - 40.0 - gap - 28.0).max(200.0);
    let shown = egui::Area::new(egui::Id::unique("info-shift"))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(screen.left_bottom() + Vec2::new(20.0, -20.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(BAR_FILL)
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_max_width(max_width);
                    // Como na barra completa: cada linha da altura dos selos,
                    // e cada texto inteiro (a linha quebra entre os itens)
                    ui.horizontal_wrapped(|ui| {
                        let body = ui.text_style_height(&egui::TextStyle::Body);
                        ui.set_row_height(body.max(14.0) + 8.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        info_row(ui, state, shown, true);
                    });
                });
        });
    shown.response.rect
}

/// Barra inferior completa (modo "tudo" do H). Devolve as ações dos botões
/// clicados e onde ela ficou.
pub fn draw_hud(
    ctx: &egui::Context,
    screen: Rect,
    state: &AppState,
    shown: &Shown,
    extra_error: Option<&str>,
) -> (Vec<Action>, Rect) {
    let mut actions = Vec::new();
    let width = (screen.width() - 40.0).max(200.0);

    // Na área da cena (na projeção da tela simulada, dentro dela)
    let shown = egui::Area::new(egui::Id::unique("hud"))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(screen.left_bottom() + Vec2::new(20.0, -20.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(BAR_FILL)
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(38)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(20, 12))
                .show(ui, |ui| {
                    ui.set_width(width - 40.0);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

                    // Linha 1: contador, nome do arquivo, erro | resumo. Em
                    // janelas estreitas, os dados quebram em mais linhas (sem
                    // isso o fim da linha, e o resumo, eram cortados)
                    egui::Sides::new().shrink_left().wrap().show(
                        ui,
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                // Cada linha com a altura dos selos (texto +
                                // margem de 4 em cima e embaixo): sem isso, o
                                // texto solto ficava mais alto que o dos selos
                                let body = ui.text_style_height(&egui::TextStyle::Body);
                                ui.set_row_height(body.max(14.0) + 8.0);
                                // Cada texto inteiro, sem quebrar por dentro: a
                                // linha quebra entre os itens, e cada um fica
                                // centralizado na altura (quebrando por dentro,
                                // o egui encosta o texto no topo da linha)
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                info_row(ui, state, shown, true);
                                for err in [state.error(), extra_error].into_iter().flatten() {
                                    ui.label(RichText::new(err).color(ERROR_RED));
                                }
                            });
                        },
                        |ui| {
                            if !state.has_folder() {
                                return;
                            }
                            let (sel, del) = state.counts();
                            ui.label(
                                RichText::new(format!(
                                    "★ {} selecionados · ✕ {} p/ excluir",
                                    sel, del
                                ))
                                .size(14.0)
                                .color(NOTE_COLOR),
                            );
                        },
                    );

                    // Linha 2: atalhos | Selecionar, Excluir e tags
                    // (em janelas estreitas os atalhos quebram em mais linhas)
                    egui::Sides::new().shrink_left().wrap().show(
                        ui,
                        |ui| {
                            shortcuts(ui, !state.video_names().is_empty());
                        },
                        |ui| {
                            // Sem vídeo na tela, não há o que marcar
                            if shown.name.is_none() {
                                return;
                            }
                            // Sides desenha o lado direito da direita para a esquerda
                            let mark = &shown.mark;
                            for (i, tag) in state.tags().iter().enumerate().rev() {
                                let key = tag_key(tag).unwrap_or_default();
                                let active = mark.has_tag(tag).then_some(TEAL);
                                if ui
                                    .add(key_button(&key, tag, active, Color32::WHITE))
                                    .clicked()
                                {
                                    actions.push(Action::ToggleTag(i));
                                }
                            }
                            let excluir = mark.status == Some(Status::Excluir);
                            let label = if excluir { "✕ Excluir" } else { "Excluir" };
                            let key = status_key(Status::Excluir);
                            if ui
                                .add(key_button(
                                    &key,
                                    label,
                                    excluir.then_some(RED),
                                    Color32::WHITE,
                                ))
                                .clicked()
                            {
                                actions.push(Action::ToggleStatus(Status::Excluir));
                            }
                            let sel = mark.status == Some(Status::Selecionado);
                            let label = if sel {
                                "★ Selecionado"
                            } else {
                                "☆ Selecionar"
                            };
                            let key = status_key(Status::Selecionado);
                            if ui
                                .add(key_button(
                                    &key,
                                    label,
                                    sel.then_some(YELLOW),
                                    Color32::BLACK,
                                ))
                                .clicked()
                            {
                                actions.push(Action::ToggleStatus(Status::Selecionado));
                            }
                        },
                    );
                });
        });
    (actions, shown.response.rect)
}

#[derive(Clone, Copy)]
pub(super) enum Indicator {
    Selected,
    Dimmed,
    Slow,
    Counter,
}

/// Modo "só indicadores" do H (e o Shift no "só vídeo"): indicadores
/// compactos no canto inferior direito. Os ícones são desenhados com formas
/// (não dependem de fontes de emoji do sistema). Devolve onde ficaram (None:
/// nenhum).
pub fn draw_indicators(ctx: &egui::Context, screen: Rect, mark: &Mark) -> Option<Rect> {
    let icons = indicator_icons(mark);
    if icons.is_empty() {
        return None;
    }
    let shown = egui::Area::new(egui::Id::unique("indicadores"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(screen.right_bottom() + Vec2::new(-20.0, -20.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(15, 15, 15, 153))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for icon in icons {
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(indicator_width(icon), 30.0),
                                egui::Sense::hover(),
                            );
                            paint_indicator(ui.painter(), rect, icon);
                        }
                    });
                });
        });
    Some(shown.response.rect)
}

pub(super) fn indicator_width(icon: Indicator) -> f32 {
    if matches!(icon, Indicator::Slow) {
        46.0
    } else {
        30.0
    }
}

/// Ícones das marcações de um vídeo, na ordem em que aparecem.
pub(super) fn indicator_icons(mark: &crate::curation::Mark) -> Vec<Indicator> {
    let mut icons = Vec::new();
    if mark.status == Some(Status::Selecionado) {
        icons.push(Indicator::Selected);
    }
    if mark.has_tag(TAG_ESCURECER) {
        icons.push(Indicator::Dimmed);
    }
    if mark.has_tag(TAG_DEVAGAR) {
        icons.push(Indicator::Slow);
    }
    if mark.has_tag(TAG_CONTADOR) {
        icons.push(Indicator::Counter);
    }
    icons
}

pub(super) fn paint_indicator(painter: &egui::Painter, rect: Rect, icon: Indicator) {
    let c = rect.center();
    let white = Color32::WHITE;
    match icon {
        Indicator::Selected => {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "★",
                FontId::proportional(28.0),
                YELLOW,
            );
        }
        Indicator::Dimmed => paint_crescent(painter, c, 12.0, white),
        Indicator::Slow => paint_turtle(painter, c, white),
        Indicator::Counter => {
            // cronômetro: mostrador, botão em cima e ponteiro
            let center = c + Vec2::new(0.0, 2.5);
            let r = 11.0;
            painter.circle_stroke(center, r, Stroke::new(2.5, white));
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(center.x, center.y - r - 2.5),
                    Vec2::new(7.0, 3.5),
                ),
                1.0,
                white,
            );
            painter.line_segment(
                [center, center + Vec2::new(4.5, -6.0)],
                Stroke::new(2.5, white),
            );
            painter.circle_filled(center, 2.0, white);
        }
    }
}

/// Tartaruga de perfil (olhando para a direita), em 46×30.
pub(super) fn paint_turtle(painter: &egui::Painter, c: Pos2, color: Color32) {
    let base = c.y + 5.0; // linha de baixo do casco
    let sx = c.x - 3.0; // centro do casco
    let (rx, ry) = (13.0, 11.0);
    let p = |x: f32, y: f32| Pos2::new(x, y);
    // patas, rabo, pescoço e cabeça (por baixo do casco)
    for lx in [sx - 8.0, sx + 6.0] {
        painter.rect_filled(
            Rect::from_min_max(p(lx - 2.5, base - 1.0), p(lx + 2.5, base + 5.0)),
            2.0,
            color,
        );
    }
    painter.add(egui::Shape::convex_polygon(
        vec![
            p(sx - rx + 1.0, base - 3.0),
            p(sx - rx + 1.0, base),
            p(sx - rx - 4.0, base),
        ],
        color,
        Stroke::NONE,
    ));
    painter.rect_filled(
        Rect::from_min_max(p(sx + rx - 3.0, base - 6.0), p(sx + rx + 4.0, base - 1.0)),
        2.0,
        color,
    );
    painter.circle_filled(p(sx + rx + 6.0, base - 6.0), 4.0, color);
    // casco: meia elipse
    let dome: Vec<Pos2> = (0..=32)
        .map(|i| {
            let t = std::f32::consts::PI * i as f32 / 32.0;
            p(sx + rx * t.cos(), base - ry * t.sin())
        })
        .collect();
    painter.add(egui::Shape::convex_polygon(dome, color, Stroke::NONE));
    // desenho do casco
    let line = Stroke::new(1.6, Color32::from_rgb(30, 30, 36));
    painter.line_segment([p(sx - rx, base), p(sx + rx, base)], line);
    painter.add(egui::Shape::line(
        vec![
            p(sx - 5.0, base - 1.5),
            p(sx - 3.0, base - 7.0),
            p(sx + 3.0, base - 7.0),
            p(sx + 5.0, base - 1.5),
        ],
        line,
    ));
    painter.line_segment([p(sx - 3.0, base - 7.0), p(sx - 6.0, base - 9.5)], line);
    painter.line_segment([p(sx + 3.0, base - 7.0), p(sx + 6.0, base - 9.5)], line);
}

/// Lua crescente: região do círculo externo fora de um círculo deslocado.
pub(super) fn paint_crescent(painter: &egui::Painter, c: Pos2, r1: f32, color: Color32) {
    let d = Vec2::new(r1 * 0.55, -r1 * 0.35); // deslocamento do círculo que "morde"
    let r2 = r1 * 0.9;
    let dist = d.length();
    let u = d / dist;
    let perp = Vec2::new(-u.y, u.x);
    // interseções dos dois círculos
    let a = (r1 * r1 - r2 * r2 + dist * dist) / (2.0 * dist);
    let h = (r1 * r1 - a * a).max(0.0).sqrt();
    let p_plus = c + u * a + perp * h;
    let p_minus = c + u * a - perp * h;

    // arco de cada círculo de p+ a p-, passando pela direção oposta a `d`
    let base = (-u).angle();
    let wrap = |x: f32| {
        let tau = std::f32::consts::TAU;
        (x + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI
    };
    let arc = |center: Pos2, radius: f32, n: usize| -> Vec<Pos2> {
        let d0 = wrap((p_plus - center).angle() - base);
        let d1 = wrap((p_minus - center).angle() - base);
        (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let ang = base + d0 + (d1 - d0) * t;
                center + Vec2::angled(ang) * radius
            })
            .collect()
    };
    let n = 32;
    let outer = arc(c, r1, n);
    let inner = arc(c + d, r2, n);

    let mut mesh = egui::Mesh::default();
    for (o, i) in outer.iter().zip(&inner) {
        mesh.colored_vertex(*o, color);
        mesh.colored_vertex(*i, color);
    }
    for k in 0..n as u32 {
        let (o0, i0, o1, i1) = (2 * k, 2 * k + 1, 2 * k + 2, 2 * k + 3);
        mesh.add_triangle(o0, i0, o1);
        mesh.add_triangle(i0, i1, o1);
    }
    painter.add(egui::Shape::mesh(mesh));
    // contorno fino para suavizar as bordas (antialiasing)
    let mut outline = outer;
    outline.extend(inner.into_iter().rev());
    painter.add(egui::Shape::closed_line(outline, Stroke::new(1.0, color)));
}

/// O contador da barra: "5 / 102" (com filtro, a posição dentro dele).
pub(super) fn counter_label(state: &AppState) -> String {
    let (pos, total) = state.position();
    if total == 0 {
        "0 / 0".to_string()
    } else if !state.current_visible() {
        // O vídeo atual saiu do filtro (ex.: acabou de ser marcado)
        format!("– / {}", total)
    } else {
        format!("{} / {}", pos + 1, total)
    }
}

/// O vídeo atual no diagnóstico das telas: o contador ("5 / 102") e o nome.
pub fn identify_file(shown: &Shown) -> Option<(String, String)> {
    let name = shown.name.as_ref()?;
    Some((shown.counter.clone(), name.clone()))
}

/// Diagnóstico das telas (Ctrl+M): no lugar do vídeo e da letra, a
/// identificação desta tela (monitor, resolução e proporção) e, para
/// comparar, os dados do vídeo atual em relação a ela (com os mesmos selos
/// laranja da barra). Desenhado direto no painter, centralizado, sem quebrar
/// linhas.
///
/// `simulated`: `info.screen` é a tela simulada (janela de monitores), e
/// não o monitor: a resolução dela sai em amarelo.
pub fn draw_identify(
    ui: &mut egui::Ui,
    title: &str,
    info: &VideoInfo,
    simulated: bool,
    file: Option<(&str, &str)>,
) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, Color32::BLACK);
    // Proporcional à tela, para ser legível de longe também no projetor; e
    // reduzido se não couber na largura (monitor em pé)
    let big = (rect.height() / 8.0).clamp(36.0, 160.0);
    let (natural, _) = identify_lines(painter, title, info, simulated, big);
    let big = (big * (rect.width() * 0.9 / natural).min(1.0)).max(12.0);
    let (_, (title, screen_line, video_line)) =
        identify_lines(painter, title, info, simulated, big);
    let small = big * 0.35;
    let gray = NOTE_COLOR;
    let has_video = video_line.len() > 1;

    // O mesmo espaço entre as três linhas
    let spacing = big * 0.22;
    let title_h = title.size().y;
    let total_h = title_h
        + spacing
        + line_height(&screen_line, big)
        + if has_video {
            spacing + line_height(&video_line, small)
        } else {
            0.0
        };
    let mut y = rect.center().y - total_h / 2.0;
    let cx = rect.center().x;
    painter.galley(Pos2::new(cx - title.size().x / 2.0, y), title, gray);
    y += title_h + spacing;
    y += draw_line(painter, cx, y, &screen_line, big);
    if has_video {
        draw_line(painter, cx, y + spacing, &video_line, small);
    }
    // No canto de baixo à esquerda, como na barra: qual vídeo é (o contador
    // no selo azul e o nome do arquivo), fora do bloco do centro
    if let Some((counter, name)) = file {
        let size = (rect.height() / 50.0).clamp(14.0, 28.0);
        let pad = Vec2::new(size * 0.6, size * 0.25);
        let counter = painter.layout_no_wrap(
            counter.to_string(),
            FontId::proportional(size),
            Color32::WHITE,
        );
        let name = painter.layout_no_wrap(name.to_string(), FontId::proportional(size), gray);
        let margin = size * 1.2;
        let chip = Rect::from_min_size(
            Pos2::new(
                rect.left() + margin,
                rect.bottom() - margin - counter.size().y - pad.y * 2.0,
            ),
            counter.size() + pad * 2.0,
        );
        painter.rect_filled(chip, size * 0.35, BLUE);
        painter.galley(chip.min + pad, counter, Color32::WHITE);
        let name_pos = Pos2::new(
            chip.right() + size * 0.6,
            chip.center().y - name.size().y / 2.0,
        );
        painter.galley(name_pos, name, gray);
    }
}

type IdentifyLines = (std::sync::Arc<egui::Galley>, Vec<Piece>, Vec<Piece>);

/// As três linhas do diagnóstico com a letra grande em `big`, e a largura da
/// mais larga delas.
fn identify_lines(
    painter: &egui::Painter,
    title: &str,
    info: &VideoInfo,
    simulated: bool,
    big: f32,
) -> (f32, IdentifyLines) {
    // A tela simulada em amarelo, para não passar pelo monitor de verdade
    let screen_color = if simulated { YELLOW } else { Color32::WHITE };
    let small = big * 0.35;
    let gray = NOTE_COLOR;
    let galley = |text: String, size: f32, color: Color32| {
        painter.layout_no_wrap(text, FontId::proportional(size), color)
    };

    let title = galley(title.to_string(), small, gray);
    // Tela: "1920×1200 [16:10]", a proporção numa caixa contornada
    let screen_line = match info.screen {
        Some((w, h)) => vec![
            Piece::plain(galley(format!("{w}×{h}"), big, screen_color)),
            Piece::boxed(
                galley(crate::aspect::label(w, h), big, screen_color),
                Chip::Outline(screen_color),
            ),
        ],
        None => vec![Piece::plain(galley(
            "Resolução desconhecida".into(),
            big,
            Color32::WHITE,
        ))],
    };
    // Vídeo: "Vídeo: [1920×1080] [16:9]", em selo laranja o que não casa
    let mut video_line = vec![Piece::plain(galley("Vídeo:".into(), small, gray))];
    for (text, alert) in info.parts(1.0).into_iter().take(2) {
        video_line.push(if alert != Alert::None {
            Piece::boxed(galley(text, small, Color32::BLACK), Chip::Warning)
        } else {
            Piece::plain(galley(text, small, gray))
        });
    }
    let width = title
        .size()
        .x
        .max(line_width(&screen_line, big))
        .max(line_width(&video_line, small));
    (width, (title, screen_line, video_line))
}

/// Moldura de um pedaço da linha do diagnóstico.
#[derive(Clone, Copy, PartialEq)]
enum Chip {
    None,
    /// Selo laranja preenchido: não casa com a tela.
    Warning,
    /// Caixa contornada: a proporção da tela (em branco; na tela simulada,
    /// em amarelo).
    Outline(Color32),
}

struct Piece {
    galley: std::sync::Arc<egui::Galley>,
    chip: Chip,
}

impl Piece {
    fn plain(galley: std::sync::Arc<egui::Galley>) -> Self {
        Piece {
            galley,
            chip: Chip::None,
        }
    }
    fn boxed(galley: std::sync::Arc<egui::Galley>, chip: Chip) -> Self {
        Piece { galley, chip }
    }
}

/// Folga interna das caixas, proporcional ao tamanho da letra.
fn chip_pad(size: f32) -> Vec2 {
    Vec2::new(size * 0.35, size * 0.08)
}

fn piece_width(p: &Piece, size: f32) -> f32 {
    p.galley.size().x
        + if p.chip == Chip::None {
            0.0
        } else {
            chip_pad(size).x * 2.0
        }
}

fn line_height(line: &[Piece], size: f32) -> f32 {
    let text = line.iter().map(|p| p.galley.size().y).fold(0.0, f32::max);
    if line.iter().any(|p| p.chip != Chip::None) {
        text + chip_pad(size).y * 2.0
    } else {
        text
    }
}

/// Largura da linha, com os espaços entre os pedaços.
fn line_width(line: &[Piece], size: f32) -> f32 {
    line.iter().map(|p| piece_width(p, size)).sum::<f32>()
        + size * 0.4 * line.len().saturating_sub(1) as f32
}

/// Desenha a linha centralizada em `cx`, a partir de `y`; devolve a altura.
fn draw_line(painter: &egui::Painter, cx: f32, y: f32, line: &[Piece], size: f32) -> f32 {
    let gap = size * 0.4;
    let width = line_width(line, size);
    let height = line_height(line, size);
    let pad = chip_pad(size);
    let radius = CornerRadius::same((size * 0.2).clamp(4.0, 24.0) as u8);
    let mut x = cx - width / 2.0;
    for p in line {
        let w = piece_width(p, size);
        let text_y = y + (height - p.galley.size().y) / 2.0;
        let chip = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, height));
        let text_x = match p.chip {
            Chip::None => x,
            Chip::Warning => {
                painter.rect_filled(chip, radius, ORANGE);
                x + pad.x
            }
            Chip::Outline(color) => {
                let stroke = Stroke::new((size * 0.04).max(1.5), color);
                painter.rect_stroke(chip, radius, stroke, egui::StrokeKind::Inside);
                x + pad.x
            }
        };
        painter.galley(Pos2::new(text_x, text_y), p.galley.clone(), Color32::WHITE);
        x += w + gap;
    }
    height
}

/// Até onde vai o que está desenhado embaixo (a barra, a linha do Shift,
/// os indicadores): as janelas e o menu de teclas ficam acima. `draw_main`
/// devolve esta medida, e o Core a passa para quem desenha depois.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct BottomBar {
    /// O topo do mais alto (None: nada embaixo).
    top: Option<f32>,
}

impl BottomBar {
    /// Anota uma área desenhada embaixo.
    pub(super) fn note(&mut self, rect: Rect) {
        self.top = Some(self.top.map_or(rect.top(), |t| t.min(rect.top())));
    }

    pub(super) fn and(mut self, other: Option<Rect>) -> Self {
        if let Some(rect) = other {
            self.note(rect);
        }
        self
    }

    /// A área livre de `screen`, acima do que está embaixo (pelo menos 200
    /// de altura).
    pub fn free(self, screen: Rect) -> Rect {
        let mut free = screen;
        if let Some(top) = self.top {
            free.max.y = top.clamp(screen.top() + 200.0, screen.bottom());
        }
        free
    }

    /// A área livre da janela.
    pub(super) fn free_rect(self, ctx: &egui::Context) -> Rect {
        self.free(ctx.content_rect())
    }

    /// Deslocamento, a partir do centro da janela, que leva ao centro da
    /// área livre (para `Window::anchor(CENTER_CENTER, ..)`).
    pub(super) fn center_offset(self, ctx: &egui::Context) -> Vec2 {
        self.free_rect(ctx).center() - ctx.content_rect().center()
    }

    /// Quanto o menu de teclas fica acima da borda de baixo de `screen`.
    fn menu_above(self, screen: Rect) -> f32 {
        self.top.map_or(20.0, |top| screen.bottom() - top + 12.0)
    }
}

/// Borda preta em volta das barras, para separá-las de um vídeo com as mesmas
/// cores (ciano, amarelo ou branco fortes).
const BAR_BORDER: f32 = 2.0;

/// Fim do vídeo na barra do modo emenda (o começo fica em amarelo).
const SEAM_CYAN: Color32 = Color32::from_rgb(0x22, 0xd3, 0xee);

/// Barra de progresso fina (p) na borda de baixo do vídeo, sempre no mesmo
/// lugar (por cima da barra de informações, se houver). No modo emenda (j),
/// uma barra também no alto (para quem está olhando a metade de cima), ciano
/// no fim do vídeo e amarela no começo, com um traço no meio marcando a volta
/// do loop, e um aviso.
pub(super) fn draw_progress(ctx: &egui::Context, rect: Rect, progress: Progress) {
    // Grossa o bastante para ser vista de canto de olho
    let height = 7.0;
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("barra-de-progresso"),
    ));
    // A borda preta fica do lado do vídeo (do outro, sai da tela)
    let bottom = Rect::from_min_max(
        Pos2::new(rect.left(), rect.bottom() - height),
        rect.right_bottom(),
    );
    if !progress.seam {
        let mut done = bottom;
        done.set_right(bottom.left() + bottom.width() * progress.fraction);
        painter.rect_filled(bottom.expand(BAR_BORDER), 0.0, Color32::BLACK);
        painter.rect_filled(bottom, 0.0, Color32::from_black_alpha(140));
        painter.rect_filled(done, 0.0, Color32::from_white_alpha(200));
        return;
    }
    let top = Rect::from_min_max(
        rect.left_top(),
        Pos2::new(rect.right(), rect.top() + height),
    );
    for track in [top, bottom] {
        draw_seam_track(&painter, track, progress.fraction);
    }
    let font = FontId::proportional(14.0);
    let label = "Emenda do loop · j toca de novo · Esc sai";
    let galley = painter.layout_no_wrap(label.into(), font, Color32::WHITE);
    let top_left = Pos2::new(rect.center().x - galley.size().x / 2.0, top.bottom() + 14.0);
    let text = Rect::from_min_size(top_left, galley.size());
    painter.rect_filled(text.expand(4.0), 4.0, Color32::from_black_alpha(170));
    painter.galley(text.min, galley, Color32::WHITE);
}

/// Uma barra do modo emenda: fim do vídeo em ciano, começo em amarelo. A
/// troca de cor na emenda chama a atenção mesmo sem olhar para a barra.
fn draw_seam_track(painter: &egui::Painter, track: Rect, fraction: f32) {
    let x_at = |f: f32| track.left() + track.width() * f;
    let span = |from: f32, to: f32| {
        Rect::from_min_max(
            Pos2::new(x_at(from), track.top()),
            Pos2::new(x_at(to), track.bottom()),
        )
    };
    painter.rect_filled(track.expand(BAR_BORDER), 0.0, Color32::BLACK);
    painter.rect_filled(track, 0.0, Color32::from_black_alpha(140));
    painter.rect_filled(span(0.0, 0.5), 0.0, SEAM_CYAN.gamma_multiply(0.25));
    painter.rect_filled(span(0.5, 1.0), 0.0, YELLOW.gamma_multiply(0.25));
    painter.rect_filled(span(0.0, fraction.min(0.5)), 0.0, SEAM_CYAN);
    if fraction > 0.5 {
        painter.rect_filled(span(0.5, fraction), 0.0, YELLOW);
    }
    let x = track.center().x;
    painter.line_segment(
        [Pos2::new(x, track.top()), Pos2::new(x, track.bottom())],
        Stroke::new(2.0, Color32::WHITE),
    );
}

/// Quadro do menu de teclas (estilo which-key.nvim): centralizado, logo
/// acima do que estiver desenhado embaixo (a barra, por exemplo). Mostra as
/// opções do menu aberto, ou o intervalo sendo digitado.
pub fn draw_menu(ctx: &egui::Context, menu: &Menu, timer: bool, interval: f64, bar: BottomBar) {
    let interval = format!("{} s", fmt_number(interval));
    let above = bar.menu_above(ctx.content_rect());
    egui::Area::new(egui::Id::unique("menu-teclas"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -above))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(15, 15, 15, 235))
                .stroke(Stroke::new(1.0, BORDER_GRAY))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let gray = NOTE_COLOR;
                    match menu {
                        Menu::None => {}
                        Menu::Text => {
                            let t = key_for(Place::Video, Action::OpenTextMenu).unwrap_or_default().0;
                            ui.label(
                                RichText::new(format!("{t}  Texto da letra"))
                                    .size(16.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            ui.add_space(6.0);
                            let timer_label = if timer {
                                "Desligar o temporizador"
                            } else {
                                "Ligar o temporizador"
                            };
                            let set_interval = format!("Intervalo dos slides (agora {interval})");
                            egui::Grid::new("menu-itens")
                                .num_columns(2)
                                .spacing(Vec2::new(12.0, 6.0))
                                .show(ui, |ui| {
                                    for item in TEXT_MENU {
                                        let label = match item.action() {
                                            Some(Action::ToggleSlideTimer) => timer_label,
                                            Some(Action::StartIntervalInput) => &set_interval,
                                            _ => item.description,
                                        };
                                        let mut job = LayoutJob::default();
                                        keys_job(&mut job, &item.keys(), item.files, Color32::WHITE);
                                        ui.label(job);
                                        ui.label(RichText::new(label).size(15.0).color(Color32::WHITE));
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(6.0);
                            ui.label(RichText::new("Esc cancela").size(12.0).color(gray));
                        }
                        Menu::Search(field) => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Buscar pelo nome:")
                                        .size(16.0)
                                        .color(Color32::WHITE),
                                );
                                field_widget(ui, field, "");
                            });
                            ui.label(
                                RichText::new(
                                    "Parte do nome, sem ligar para maiúsculas e acentos · \
                                     Enter mantém a busca · Esc volta ao que estava",
                                )
                                .size(12.0)
                                .color(gray),
                            );
                        }
                        Menu::Interval(field) => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Intervalo dos slides:")
                                        .size(16.0)
                                        .color(Color32::WHITE),
                                );
                                field_widget(ui, field, " s");
                            });
                            ui.label(
                                RichText::new(format!(
                                    "Agora: {interval} · Enter confirma e liga o temporizador · Esc cancela"
                                ))
                                .size(12.0)
                                .color(gray),
                            );
                        }
                    }
                });
        });
}

/// Um campo do menu de baixo como uma caixa de texto: o valor atual
/// selecionado (um bloco amarelo piscando) até digitar ou mover o cursor;
/// depois, um cursor fino piscando onde ele estiver. `suffix`: a unidade
/// depois do campo (" s" no intervalo).
fn field_widget(ui: &mut egui::Ui, field: &TextField, suffix: &str) {
    const BLINK: f64 = 0.53; // segundos aceso / apagado, como nos sistemas
    let time = ui.input(|i| i.time);
    let lit = ((time / BLINK) as u64).is_multiple_of(2);
    // Acorda na próxima troca do cursor
    let left = BLINK - time % BLINK;
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(left));
    let font = FontId::proportional(16.0);
    let mut job = LayoutJob::default();
    let mut add = |text: &str, color: Color32, background: Color32| {
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: font.clone(),
                color,
                background,
                ..Default::default()
            },
        );
    };
    let none = Color32::TRANSPARENT;
    // Selecionado, o próprio bloco pisca (como um cursor de bloco)
    let (fg, bg) = if field.selected && lit {
        (Color32::BLACK, YELLOW)
    } else {
        (YELLOW, none)
    };
    add(&field.text, fg, bg);
    add(suffix, YELLOW, none);
    let galley = ui.painter().layout_job(job);
    // Um pouco de folga à direita, para o cursor no fim do texto
    let size = galley.size() + Vec2::new(3.0, 0.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    // O cursor é uma linha por cima, sem largura própria: uma letra "▏"
    // ocupava espaço e parecia um espaço a mais no meio do texto
    if !field.selected && lit {
        let at = galley.pos_from_cursor(egui::text::CCursor::new(field.cursor));
        let x = rect.left() + at.left() + 0.5;
        ui.painter().line_segment(
            [
                egui::pos2(x, rect.top() + at.top() + 1.0),
                egui::pos2(x, rect.top() + at.bottom() - 1.0),
            ],
            Stroke::new(2.0, YELLOW),
        );
    }
    ui.painter().galley(rect.left_top(), galley, YELLOW);
}

/// Trabalho em andamento (ex.: compressão), no canto de cima à direita.
pub fn draw_status(ctx: &egui::Context, text: &str) {
    egui::Area::new(egui::Id::unique("status"))
        .anchor(Align2::RIGHT_TOP, Vec2::new(-16.0, 16.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_black_alpha(200))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(text).size(16.0).color(Color32::WHITE))
                            .wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
        });
}

/// Aviso rápido no topo da janela (ex.: efeito da letra trocado pelas setas).
pub fn draw_toast(ctx: &egui::Context, text: &str) {
    egui::Area::new(egui::Id::unique("aviso"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 30.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_black_alpha(200))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(text).size(20.0).color(Color32::WHITE))
                            .wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::RatingFilter;
    use crate::store::Memory;
    use std::sync::Arc;

    #[test]
    /// As janelas ficam acima do mais alto do que está embaixo, e com pelo
    /// menos 200 de altura.
    fn area_livre_acima_da_barra() {
        let screen = Rect::from_min_max(Pos2::ZERO, Pos2::new(1280.0, 800.0));
        assert_eq!(BottomBar::default().free(screen), screen);
        assert_eq!(BottomBar::default().menu_above(screen), 20.0);
        let bar = BottomBar::default()
            .and(Some(Rect::from_min_max(
                Pos2::new(0.0, 700.0),
                Pos2::new(900.0, 780.0),
            )))
            .and(Some(Rect::from_min_max(
                Pos2::new(1000.0, 740.0),
                Pos2::new(1260.0, 780.0),
            )))
            .and(None);
        assert_eq!(bar.free(screen).max.y, 700.0);
        assert_eq!(bar.menu_above(screen), 112.0);
        let tall = BottomBar::default().and(Some(Rect::from_min_max(
            Pos2::new(0.0, 50.0),
            Pos2::new(900.0, 780.0),
        )));
        assert_eq!(tall.free(screen).max.y, 200.0);
    }

    #[test]
    /// O contador e por que não há vídeo, em cada caso.
    fn texto_da_linha_de_dados() {
        let of = |s: &AppState| InfoText::of(s, &Shown::of(s, VideoInfo::default()), true);
        let none = AppState::without_folder(Arc::new(Memory::default()));
        assert_eq!(of(&none).current, Err("Nenhuma pasta aberta."));
        assert_eq!(of(&none).counter, "0 / 0");

        let store = Arc::new(Memory::default().folder("pasta", &["a.mp4", "b.mp4"]));
        let mut s = AppState::open(store, "pasta".into()).unwrap();
        let text = of(&s);
        assert_eq!(
            (text.counter.as_str(), text.current),
            ("1 / 2", Ok("a.mp4".into()))
        );
        // Favoritado com o filtro "não avaliados": continua na tela, fora da conta
        s.change_filters(|f| f.rating = RatingFilter::Unrated);
        s.toggle_status(Status::Selecionado);
        let text = of(&s);
        assert_eq!(text.counter, "– / 1");
        assert_eq!(text.filters, [(None, "Não avaliados".to_string())]);
        s.change_filters(|f| f.rating = RatingFilter::Excluded);
        assert_eq!(
            of(&s).current,
            Err("Nenhum vídeo passa pelos filtros (Shift+F desliga todos).")
        );
    }

    #[test]
    /// O rodapé, o da galeria e os botões da barra pedem as teclas à
    /// tabela de atalhos: nenhum fica sem tecla.
    fn rodape_e_botoes_tem_tecla() {
        let footers = [
            (Place::Video, FOOTER),
            (Place::Video, FOOTER_EMPTY),
            (Place::Gallery, super::super::gallery::GALLERY_FOOTER),
        ];
        for (place, items) in footers {
            for (actions, label) in items {
                for action in *actions {
                    assert!(key_for(place, *action).is_some(), "{label}: {action:?}");
                }
            }
        }
        assert_eq!(status_key(Status::Excluir), "x");
        assert_eq!(status_key(Status::Selecionado), "Espaço");
        for tag in crate::curation::DEFAULT_TAGS {
            assert!(tag_key(tag).is_some(), "{tag}");
        }
        assert_eq!(key_for(Place::Video, Action::OpenTextMenu).unwrap().0, "t");
    }
}
