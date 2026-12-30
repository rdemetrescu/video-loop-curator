//! Em cada janela (a principal e as de projeção): com que tela comparar o
//! vídeo, onde desenhar (na projeção com a tela simulada, só no retângulo
//! dela) e, no diagnóstico das telas (Ctrl+M), o título. Sem egui: o Core
//! junta o que a janela sabe num [`Window`].

use crate::video_info::VideoInfo;
use crate::view;
use eframe::egui::Rect;

/// O que se sabe da janela que vai desenhar.
#[derive(Clone, Copy, Debug)]
pub(super) struct Window {
    /// É uma janela de projeção (não a principal).
    pub(super) projection: bool,
    /// A área da janela, em pontos.
    pub(super) area: Rect,
    /// Pixels físicos por ponto.
    pub(super) ppp: f32,
    /// A tela de referência, em pixels físicos: a do monitor da projeção,
    /// ou, na principal, o projetor (projetando) ou o monitor dela (ver
    /// `Projection::screen_for`).
    pub(super) reference: Option<(i32, i32)>,
    /// A tela simulada (v), se ligada.
    pub(super) simulated: Option<(i32, i32)>,
    /// Na projeção, a tela simulada no tamanho real (r).
    pub(super) exact: bool,
    /// Está projetando.
    pub(super) projecting: bool,
}

/// Onde e contra o quê a janela desenha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Target {
    /// Onde desenhar tudo (None: a janela toda). Na projeção com a tela
    /// simulada, o retângulo dela, com preto em volta: como ficaria na tela
    /// do culto.
    pub(super) frame: Option<Rect>,
    /// A tela com que os selos comparam o vídeo (`VideoInfo::screen`).
    pub(super) screen: Option<(i32, i32)>,
    pub(super) simulated: Option<(i32, i32)>,
    /// Projetando: se a tela simulada está no tamanho real (para a barra).
    pub(super) simulated_exact: Option<bool>,
}

impl Target {
    /// Põe nos dados do vídeo a tela com que comparar.
    pub(super) fn apply(&self, info: &mut VideoInfo) {
        info.screen = self.screen;
        info.simulated = self.simulated;
        info.simulated_exact = self.simulated_exact;
    }
}

impl Window {
    /// O retângulo da tela simulada nesta janela (só nas de projeção).
    fn frame(&self) -> Option<(Rect, (i32, i32))> {
        let sim = self.simulated.filter(|_| self.projection)?;
        Some((
            view::simulated_frame(self.area, sim, self.ppp, self.exact),
            sim,
        ))
    }

    /// Para o vídeo, a barra e a galeria.
    pub(super) fn target(&self) -> Target {
        let frame = self.frame();
        Target {
            frame: frame.map(|(rect, _)| rect),
            screen: frame.map(|(_, sim)| sim).or(self.reference),
            simulated: self.simulated,
            simulated_exact: self.projecting.then_some(self.exact),
        }
    }

    /// Para o diagnóstico das telas: `name` e `monitor`, o monitor onde a
    /// janela está (ver `Projection::identify`). Com a tela simulada, a
    /// comparação é com ela (em amarelo), e o título diz qual é o monitor
    /// de verdade. Na projeção, dentro do retângulo dela, com o tamanho dele
    /// na tela, em pixels: o da simulada só no tamanho real (r); ampliada,
    /// o de verdade (os selos do vídeo continuam comparando com a
    /// simulada).
    pub(super) fn identify(&self, name: String, monitor: Option<(i32, i32)>) -> (String, Target) {
        let sim = self.simulated;
        let title = match (sim, monitor) {
            (Some(_), Some((w, h))) => format!("Tela simulada · {name} é {w}×{h}"),
            (Some(_), None) => format!("Tela simulada · {name}"),
            (None, _) => name,
        };
        let mut target = Target {
            frame: None,
            screen: sim.or(monitor),
            simulated: sim,
            simulated_exact: None,
        };
        let Some((rect, s)) = self.frame() else {
            return (title, target);
        };
        let px = rect.size() * self.ppp;
        let shown = (px.x.round() as i32, px.y.round() as i32);
        target.frame = Some(rect);
        target.screen = Some(shown);
        let title = if shown == s {
            title
        } else {
            format!("{title} · ampliada de {}×{}", s.0, s.1)
        };
        (title, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, Vec2};

    /// Uma janela de projeção num projetor 1920×1080 (ppp 1), com a tela
    /// simulada 1280×800.
    fn projector() -> Window {
        Window {
            projection: true,
            area: Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1080.0)),
            ppp: 1.0,
            reference: Some((1920, 1080)),
            simulated: Some((1280, 800)),
            exact: false,
            projecting: true,
        }
    }

    #[test]
    /// Na projeção, a tela simulada é a referência e o retângulo onde se
    /// desenha; na principal, só a referência.
    fn tela_simulada_na_projecao_e_na_principal() {
        let t = projector().target();
        assert_eq!(t.screen, Some((1280, 800)));
        assert_eq!(t.frame.unwrap().size(), Vec2::new(1728.0, 1080.0));
        assert_eq!(t.simulated_exact, Some(false));
        let main = Window {
            projection: false,
            projecting: false,
            ..projector()
        };
        let t = main.target();
        assert_eq!((t.frame, t.screen), (None, Some((1920, 1080))));
        assert_eq!(t.simulated, Some((1280, 800)));
        assert_eq!(t.simulated_exact, None);
        let real = Window {
            simulated: None,
            ..projector()
        };
        assert_eq!(real.target().frame, None);
    }

    #[test]
    /// O título do diagnóstico: qual é o monitor de verdade, e se a tela
    /// simulada aparece ampliada.
    fn titulo_do_diagnostico() {
        let name = || "Monitor 2 · HDMI".to_string();
        let (title, t) = projector().identify(name(), Some((1920, 1080)));
        assert_eq!(
            title,
            "Tela simulada · Monitor 2 · HDMI é 1920×1080 · ampliada de 1280×800"
        );
        assert_eq!(t.screen, Some((1728, 1080)));
        let exact = Window {
            exact: true,
            ..projector()
        };
        let (title, t) = exact.identify(name(), Some((1920, 1080)));
        assert_eq!(title, "Tela simulada · Monitor 2 · HDMI é 1920×1080");
        assert_eq!(t.screen, Some((1280, 800)));
        let real = Window {
            simulated: None,
            ..projector()
        };
        let (title, t) = real.identify(name(), Some((1920, 1080)));
        assert_eq!(
            (title.as_str(), t.screen),
            ("Monitor 2 · HDMI", Some((1920, 1080)))
        );
    }
}
