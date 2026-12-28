//! Monitores e janelas de projeção em tela cheia.

use crate::monitors::Monitor;
use eframe::egui;
use std::time::{Duration, Instant};

/// Monitores e projeção em tela cheia (F11, M).
pub(super) struct Projection {
    pub(super) monitors: Vec<Monitor>,
    pub(super) monitor_error: Option<String>,
    /// Monitores escolhidos para a projeção (mesma ordem de `monitors`).
    pub(super) selected: Vec<bool>,
    /// Projetando agora.
    pub(super) active: bool,
    pub(super) error: Option<String>,
    /// A janela principal foi minimizada por estar sob a projeção.
    pub(super) root_minimized: bool,
    /// Janelas de projeção com tamanho diferente do monitor: quando foi a
    /// última tentativa de corrigir e quantas já foram (ver `keep_on_monitor`).
    pub(super) refits: std::collections::HashMap<egui::ViewportId, (Instant, u8)>,
}

impl Projection {
    /// Os monitores escolhidos.
    pub(super) fn chosen(&self) -> impl Iterator<Item = &Monitor> {
        self.monitors
            .iter()
            .zip(&self.selected)
            .filter(|(_, s)| **s)
            .map(|(m, _)| m)
    }

    /// As janelas de projeção abertas (nenhuma, se não está projetando).
    pub(super) fn ids(&self) -> Vec<egui::ViewportId> {
        if !self.active {
            return Vec::new();
        }
        self.chosen().map(projection_id).collect()
    }

    /// O monitor onde está o centro da janela de `ctx`, se dá para saber.
    pub(super) fn monitor_of(&self, ctx: &egui::Context) -> Option<usize> {
        let (rect, ppp) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.native_pixels_per_point.unwrap_or(1.0))
        });
        rect.and_then(|r| {
            let c = r.center() * ppp; // em pixels físicos, como os monitores
            self.monitors.iter().position(|m| {
                c.x >= m.x as f32
                    && c.x < (m.x + m.width as i32) as f32
                    && c.y >= m.y as f32
                    && c.y < (m.y + m.height as i32) as f32
            })
        })
    }

    /// A tela com que comparar o vídeo (proporção e resolução), em pixels
    /// físicos: numa janela de projeção, o monitor dela; na principal, o
    /// primeiro projetor, se está projetando, senão o monitor onde ela está.
    pub(super) fn screen_for(&self, ctx: &egui::Context) -> Option<(i32, i32)> {
        let id = ctx.viewport_id();
        let size = |m: &Monitor| (m.width as i32, m.height as i32);
        if let Some(m) = self.chosen().find(|m| projection_id(m) == id) {
            return Some(size(m));
        }
        if let Some(m) = self.chosen().next().filter(|_| self.active) {
            return Some(size(m));
        }
        if let Some(i) = self.monitor_of(ctx) {
            return Some(size(&self.monitors[i]));
        }
        // Sem a lista de monitores: o que o egui sabe do monitor desta janela
        self.viewport_monitor_size(ctx)
    }

    /// Nome e tamanho (pixels físicos) do monitor onde está a janela de
    /// `ctx`, para o diagnóstico das telas (Ctrl+M).
    pub(super) fn identify(&self, ctx: &egui::Context) -> (String, Option<(i32, i32)>) {
        let id = ctx.viewport_id();
        let monitor = self
            .chosen()
            .find(|m| projection_id(m) == id)
            .or_else(|| self.monitor_of(ctx).map(|i| &self.monitors[i]));
        match monitor {
            Some(m) => (
                format!("Monitor {} · {}", m.index + 1, m.name),
                Some((m.width as i32, m.height as i32)),
            ),
            None => ("Esta tela".to_string(), self.viewport_monitor_size(ctx)),
        }
    }

    /// O que o egui sabe do monitor da janela de `ctx`, em pixels físicos.
    pub(super) fn viewport_monitor_size(&self, ctx: &egui::Context) -> Option<(i32, i32)> {
        ctx.input(|i| {
            let v = i.viewport();
            let ppp = v.native_pixels_per_point.unwrap_or(1.0);
            v.monitor_size
                .map(|s| ((s.x * ppp).round() as i32, (s.y * ppp).round() as i32))
        })
    }

    /// A janela de projeção de `ctx` cobre o monitor dela? No Windows, com
    /// monitores de orientação (ou escala) diferentes, a tela cheia às vezes
    /// sai com o tamanho de outro monitor (um monitor em pé recebe a janela
    /// deitada). Se o tamanho não bate, pede de novo a tela cheia naquele
    /// monitor: uma vez por segundo, no máximo 5 vezes.
    pub(super) fn keep_on_monitor(&mut self, ctx: &egui::Context) {
        let id = ctx.viewport_id();
        let Some(m) = self.chosen().find(|m| projection_id(m) == id).cloned() else {
            return;
        };
        let (inner, ppp) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.native_pixels_per_point.unwrap_or(1.0))
        });
        let Some(inner) = inner else {
            return;
        };
        let (w, h) = (inner.width() * ppp, inner.height() * ppp);
        let (mw, mh) = (m.width as f32, m.height as f32);
        let same_orientation = (w >= h) == (mw >= mh);
        let close = (w - mw).abs() <= mw * 0.1 && (h - mh).abs() <= mh * 0.1;
        if same_orientation && close {
            return;
        }
        // A primeira tentativa espera 1 s: a janela pode estar se ajustando
        let (last, tries) = self.refits.entry(id).or_insert((Instant::now(), 0));
        if last.elapsed() < Duration::from_secs(1) || *tries >= 5 {
            ctx.request_repaint_after(Duration::from_secs(1));
            return;
        }
        *last = Instant::now();
        *tries += 1;
        eprintln!(
            "🖥️  Projeção em {} com {}×{} em vez de {}×{}: refazendo a tela cheia ({}ª vez)",
            m.name, w as i32, h as i32, m.width, m.height, tries
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::SetMonitor(m.index));
    }

    /// A janela principal (`ctx`) está num monitor que recebe a projeção?
    pub(super) fn covers_root(&self, ctx: &egui::Context) -> bool {
        if !self.active {
            return false;
        }
        match self.monitor_of(ctx) {
            Some(i) => self.selected.get(i).copied().unwrap_or(false),
            // Sem como saber: com um monitor só, a projeção certamente o cobre
            None => self.monitors.len() <= 1,
        }
    }
}

pub(super) fn projection_id(monitor: &Monitor) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("projecao", monitor.index))
}
