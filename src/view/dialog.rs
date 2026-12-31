//! As janelas sobre o vídeo com o jeito dos diálogos de um app de desktop.
//! Toda janela nasce em [`window`], e o quadro em que elas são desenhadas
//! passa por [`frame`]:
//!
//! - o Tab não para no título nem no X de fechar (arrasta-se com o mouse; o
//!   Esc fecha);
//! - o controle clicado fica com o foco, como se o Tab tivesse chegado nele;
//! - o controle com o foco ganha um contorno amarelo (o realce do egui quase
//!   não aparece);
//! - as janelas arrastáveis saem da tela até sobrar só um pedaço do título.

use super::*;

/// Onde a janela fica.
#[derive(Clone, Copy)]
pub enum Placement {
    /// Presa no lugar: o canto (ou o centro) `align` da tela, afastado por
    /// `offset`.
    Fixed(Align2, Vec2),
    /// Arrastável, também para fora da tela (ver [`window`]). Abre com o
    /// ponto `pivot` dela em `pos`; depois o egui lembra onde ficou.
    Draggable { pivot: Align2, pos: Pos2 },
}

/// A janela `name` (o id dela, único no app), com o título `title`. Sem
/// recolher nem mudar de tamanho (quem quiser, pede de novo no que volta).
///
/// Uma janela [`Placement::Draggable`] pode ser arrastada para fora da
/// tela, para baixo e para os lados, até sobrar só um pedaço do título dela
/// (por onde se arrasta de volta): para ver a letra grande, ou o vídeo,
/// atrás. Para cima, só até a borda (o título não sumiria).
pub fn window<'open>(
    ctx: &egui::Context,
    name: &str,
    title: impl Into<egui::WidgetText>,
    placement: Placement,
) -> egui::Window<'open> {
    let id = id(name);
    let window = egui::Window::new(title)
        .id(id)
        .collapsible(false)
        .resizable(false);
    match placement {
        Placement::Fixed(align, offset) => window.anchor(align, offset),
        Placement::Draggable { pivot, pos } => window
            .pivot(pivot)
            .default_pos(pos)
            .constrain_to(off_screen_limits(ctx, id)),
    }
}

/// O id da janela `name` (ver [`window`]).
pub(super) fn id(name: &str) -> egui::Id {
    egui::Id::unique(("janela", name))
}

/// Desenha as janelas de um quadro com `draw`. `primary`: a janela do app
/// que recebe o teclado; nas cópias (as das projeções) só desenha.
pub fn frame<R>(ctx: &egui::Context, primary: bool, draw: impl FnOnce() -> R) -> R {
    if primary {
        pass_title_bar(ctx);
    }
    let out = draw();
    if primary {
        focus_clicked_control(ctx);
        skip_title_bar(ctx);
        draw_focus_ring(ctx);
    }
    out
}

/// Quanto do título de uma janela fica na tela quando ela é arrastada para
/// fora: a altura dele, embaixo; a largura, nos lados.
const TITLE_LEFT_VISIBLE: Vec2 = Vec2::new(120.0, 36.0);

/// O egui só deixa a janela inteira dentro do retângulo dado: ele passa da
/// tela o tamanho da janela (a do quadro anterior) menos o pedaço do título.
fn off_screen_limits(ctx: &egui::Context, id: egui::Id) -> Rect {
    let mut limits = ctx.content_rect();
    if let Some(size) = ctx.memory(|m| m.area_rect(id)).map(|r| r.size()) {
        let out = (size - TITLE_LEFT_VISIBLE).max(Vec2::ZERO);
        limits.min.x -= out.x;
        limits.max.x += out.x;
        limits.max.y += out.y;
    }
    limits
}

/// Afastamento e espessura do contorno do foco do teclado.
const FOCUS_RING_GAP: f32 = 2.0;
const FOCUS_RING_WIDTH: f32 = 2.0;

/// Contorno amarelo no controle com o foco do teclado (Tab). Os campos de
/// texto já mostram o cursor e a borda.
fn draw_focus_ring(ctx: &egui::Context) {
    let Some(id) = ctx.memory(|m| m.focused()) else {
        return;
    };
    // No título e no X o foco só passa (ver `skip_title_bar`): sem o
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

/// O egui não deixa tirar o título e o X do Tab: o título (das janelas que
/// se arrastam) tem o id `"__title_click"` da janela, e o X é o controle
/// pequeno no canto de cima, à direita. Se o foco do teclado caiu num deles,
/// anota o sentido (Tab ou Shift+Tab), e [`pass_title_bar`] o passa adiante
/// no quadro seguinte. Numa janela sem outro controle (a lista de atalhos),
/// o foco ia e voltava entre os dois para sempre: depois de [`MAX_SKIPS`]
/// seguidos, ele sai.
fn skip_title_bar(ctx: &egui::Context) {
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
            d.insert_temp(pass_id(), via);
            d.insert_temp(skips_id(), skips + 1);
        });
        ctx.request_repaint();
    }
}

/// Passa adiante o foco que caiu no título ou no X (ver
/// [`skip_title_bar`]), antes de desenhar as janelas.
fn pass_title_bar(ctx: &egui::Context) {
    if let Some(via) = ctx.data_mut(|d| d.remove_temp::<egui::FocusDirection>(pass_id())) {
        ctx.memory_mut(|m| m.move_focus(via));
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

/// Distância do canto da janela em que fica o X de fechar.
const CLOSE_BUTTON_ZONE: f32 = 48.0;

fn skips_id() -> egui::Id {
    egui::Id::unique("pulos-do-titulo")
}

fn pass_id() -> egui::Id {
    egui::Id::unique("pular-o-x")
}

/// O controle clicado numa janela fica com o foco, como se tivesse chegado
/// nele pelo Tab: as setas e o Tab continuam dali.
fn focus_clicked_control(ctx: &egui::Context) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    /// Uma janela arrastável, com o X, como as do app; `button`: com um
    /// botão dentro (senão, só texto, como a lista de atalhos).
    fn harness(button: bool) -> Harness<'static, bool> {
        Harness::builder().allow_missing_glyphs().build_ui_state(
            move |ui, open: &mut bool| {
                let ctx = ui.ctx().clone();
                frame(&ctx, true, || {
                    let placement = Placement::Draggable {
                        pivot: Align2::LEFT_TOP,
                        pos: Pos2::new(20.0, 20.0),
                    };
                    window(&ctx, "teste", "Janela de teste", placement)
                        .open(open)
                        .show(&ctx, |ui| {
                            ui.label("Um texto comprido, para a janela ficar larga.");
                            ui.add_space(200.0);
                            if button {
                                let _ = ui.button("Botão");
                            }
                        });
                });
            },
            true,
        )
    }

    fn area(h: &Harness<bool>) -> Rect {
        h.ctx.memory(|m| m.area_rect(id("teste"))).unwrap()
    }

    fn tab(h: &mut Harness<bool>, modifiers: egui::Modifiers) {
        h.event(egui::Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
    }

    /// O contorno amarelo do foco, entre o que foi desenhado.
    fn ring(h: &Harness<bool>) -> bool {
        h.output().shapes.iter().any(|c| {
            matches!(&c.shape, egui::epaint::Shape::Rect(r)
                if r.stroke.color == YELLOW && r.stroke.width == FOCUS_RING_WIDTH)
        })
    }

    #[test]
    /// A janela sai da tela pelo título, para baixo e para os lados, até
    /// sobrar só um pedaço dele, e não some; para cima, só até a borda.
    fn sai_da_tela_ate_sobrar_o_titulo() {
        let mut h = harness(true);
        h.run();
        let screen = h.ctx.content_rect();
        assert!(area(&h).height() > TITLE_LEFT_VISIBLE.y + 100.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Arrasta pelo título, ao lado do nome
        let drag = |h: &mut Harness<bool>, by: Vec2| {
            let from = area(h).left_top() + Vec2::new(200.0, 12.0);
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
            area(h)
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
    /// Numa janela sem outro controle, o Tab não para no título nem no X, e
    /// o foco não fica indo e voltando entre os dois.
    fn tab_nao_para_no_titulo() {
        let mut h = harness(false);
        h.run();
        for _ in 0..3 {
            tab(&mut h, egui::Modifiers::NONE);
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
    /// Com um botão, o Tab e o Shift+Tab caem nele, passando por cima do
    /// título e do X, e ele ganha o contorno.
    fn tab_vai_para_o_botao() {
        for modifiers in [egui::Modifiers::NONE, egui::Modifiers::SHIFT] {
            let mut h = harness(true);
            h.run();
            tab(&mut h, modifiers);
            h.run();
            assert!(h.get_by_label("Botão").is_focused());
            assert!(ring(&h));
        }
    }

    #[test]
    /// O botão clicado fica com o foco (e o contorno).
    fn clique_da_o_foco() {
        let mut h = harness(true);
        h.run();
        h.get_by_label("Botão").click();
        h.run();
        assert!(h.get_by_label("Botão").is_focused());
        assert!(ring(&h));
    }
}
