//! Os slides da letra: qual está na tela e a troca automática.

use crate::style::LyricsStyle;
use eframe::egui;
use std::time::{Duration, Instant};

/// Intervalo dos slides que se pode digitar (t i), em segundos.
pub(super) const SLIDE_INTERVAL: std::ops::RangeInclusive<f64> = 0.5..=600.0;

/// Os slides da letra (blocos separados por linha em branco) e o temporizador.
/// O estado é único, então todas as janelas mostram o mesmo slide.
pub(super) struct Slides {
    /// Texto cujos slides estão passando (ao mudar, volta ao primeiro).
    pub(super) text: String,
    /// Slide exibido e desde quando (para o temporizador).
    pub(super) index: usize,
    pub(super) since: Instant,
    /// Troca automática (t t). Começa ligada.
    pub(super) timer: bool,
    /// Temporizador suspenso (no modo emenda, para a letra não trocar
    /// enquanto se olha a volta do loop), sem mudar o `timer`.
    pub(super) suspended: bool,
}

impl Slides {
    pub(super) fn new() -> Self {
        Slides {
            text: String::new(),
            index: 0,
            since: Instant::now(),
            timer: true,
            suspended: false,
        }
    }

    /// Suspende ou retoma o temporizador. Ao retomar, a contagem recomeça
    /// (o slide atual fica o intervalo inteiro antes de trocar).
    pub(super) fn suspend(&mut self, suspended: bool) {
        if self.suspended && !suspended {
            self.since = Instant::now();
        }
        self.suspended = suspended;
    }

    /// Slide a exibir agora: (texto, índice, total). Com o temporizador
    /// ligado, avança a cada `slide_interval_secs`; quando o texto muda, volta
    /// ao primeiro.
    pub(super) fn current(
        &mut self,
        ctx: &egui::Context,
        style: &LyricsStyle,
    ) -> (String, usize, usize) {
        if style.text != self.text {
            self.text = style.text.clone();
            self.index = 0;
            self.since = Instant::now();
        }
        let slides = crate::style::split_slides(&style.text);
        let total = slides.len();
        if total <= 1 {
            self.index = 0;
            return (slides.into_iter().next().unwrap_or_default(), 0, total);
        }
        if self.timer && !self.suspended {
            let interval =
                Duration::from_secs_f64(style.slide_interval_secs.max(*SLIDE_INTERVAL.start()));
            if self.since.elapsed() >= interval {
                self.index += 1;
                self.since = Instant::now();
            }
            // Garante o redesenho na hora da troca, mesmo sem quadro novo do vídeo
            let left = interval.saturating_sub(self.since.elapsed());
            ctx.request_repaint_after(left);
        }
        self.index %= total;
        (slides[self.index].clone(), self.index, total)
    }

    /// Próximo (`delta` 1) ou anterior (-1) slide, à mão: desliga o
    /// temporizador. Devolve (slide, total) para o aviso, se há mais de um.
    pub(super) fn step(&mut self, style: &LyricsStyle, delta: isize) -> Option<(usize, usize)> {
        let total = crate::style::split_slides(&style.text).len();
        if total <= 1 {
            return None;
        }
        self.index = (self.index as isize + delta).rem_euclid(total as isize) as usize;
        self.since = Instant::now();
        self.timer = false;
        Some((self.index + 1, total))
    }

    /// t t: liga/desliga o temporizador (e recomeça a contagem).
    pub(super) fn toggle_timer(&mut self) {
        self.set_timer(!self.timer);
    }

    /// Liga ou desliga o temporizador, recomeçando a contagem.
    pub(super) fn set_timer(&mut self, on: bool) {
        self.timer = on;
        self.since = Instant::now();
    }
}
