//! O vídeo atual na tela: qual o mpv abriu, qual a tela mostra durante a
//! troca (o anterior, até o novo abrir) e o modo emenda (j). O mpv fica atrás
//! de [`Playback`]; o relógio vem de fora (`now`), para os testes.

use crate::player::Player;
use crate::seam::{Phase, Seam, MIN_DURATION};
use crate::state::AppState;
use crate::view;
use std::path::Path;
use std::time::{Duration, Instant};

/// Na troca de vídeo, quanto tempo no máximo a tela segura o anterior (para
/// um vídeo lento ou com erro não deixar a barra parada).
const MAX_HOLD: Duration = Duration::from_secs(1);

/// O que o vídeo atual usa do player.
pub trait Playback {
    fn load(&mut self, path: &Path);
    fn stop(&mut self);
    fn set_pause(&mut self, pause: bool);
    fn set_speed(&mut self, speed: f64);
    fn duration(&self) -> Option<f64>;
    fn position(&self) -> Option<f64>;
    fn seek_exact(&mut self, secs: f64);
    /// As medidas (resolução, quadros por segundo...) já são do vídeo que
    /// está aberto agora.
    fn measures_fresh(&self) -> bool;
}

impl Playback for Player {
    fn load(&mut self, path: &Path) {
        Player::load(self, path);
    }
    fn stop(&mut self) {
        Player::stop(self);
    }
    fn set_pause(&mut self, pause: bool) {
        Player::set_pause(self, pause);
    }
    fn set_speed(&mut self, speed: f64) {
        Player::set_speed(self, speed);
    }
    fn duration(&self) -> Option<f64> {
        Player::duration(self)
    }
    fn position(&self) -> Option<f64> {
        Player::position(self)
    }
    fn seek_exact(&mut self, secs: f64) {
        Player::seek_exact(self, secs);
    }
    fn measures_fresh(&self) -> bool {
        Player::measures_fresh(self)
    }
}

/// O j apertado.
#[derive(Debug, PartialEq)]
pub enum SeamStart {
    Started,
    /// Vídeo curto demais para ver a emenda.
    TooShort,
    /// A duração ainda não chegou: nada acontece.
    Unknown,
}

pub struct Current {
    /// Índice do vídeo aberto no mpv (None: nenhum).
    loaded: Option<usize>,
    /// Quando ele começou a abrir.
    load_started: Instant,
    /// O vídeo que a tela mostra (contador, nome, dados, marcações).
    shown: Option<usize>,
    /// Modo emenda (j) e quando a fase atual começou.
    seam: Option<(Seam, Instant)>,
}

impl Current {
    pub fn new(now: Instant) -> Self {
        Current {
            loaded: None,
            load_started: now,
            shown: None,
            seam: None,
        }
    }

    /// Abre o vídeo atual de novo no próximo [`Current::sync`] (ele foi
    /// parado, ou a pasta foi trocada).
    pub fn reload(&mut self) {
        self.loaded = None;
    }

    /// Mantém o player tocando o vídeo atual na velocidade certa. Com a
    /// galeria aberta, ele fica parado (e não troca de arquivo a cada passo
    /// pela grade); com `purging` (a lixeira rodando), nada abre.
    pub fn sync(
        &mut self,
        player: &mut dyn Playback,
        state: &AppState,
        purging: bool,
        now: Instant,
    ) {
        if state.in_gallery() {
            self.seam = None;
        }
        let held = self.seam.is_some_and(|(s, _)| s.held());
        player.set_pause(state.in_gallery() || held);
        if state.in_gallery() || purging {
            return;
        }
        // None: nenhum vídeo atual (nenhum passa pelos filtros)
        let current = state.current_name().map(|_| state.index());
        if self.loaded != current {
            self.loaded = current;
            self.load_started = now;
            // O modo emenda continua no vídeo novo
            if self.seam.is_some() {
                self.seam = Some((Seam::waiting(), now));
            }
            match state.current_path() {
                Some(path) => player.load(&path),
                None => player.stop(),
            }
        }
        player.set_speed(state.playback_speed());
    }

    /// Na troca de vídeo, o anterior, que a tela continua mostrando até o
    /// player abrir o novo: aí contador, nome, dados e imagem mudam juntos (e
    /// não cada um quando o seu dado chega). Com ele, quanto falta para
    /// soltar (até [`MAX_HOLD`]). None: mostrar o atual.
    pub fn held(
        &mut self,
        player: Option<&dyn Playback>,
        state: &AppState,
        now: Instant,
    ) -> Option<(usize, Duration)> {
        let waited = now.saturating_duration_since(self.load_started);
        let opening = !state.in_gallery()
            && state.current_name().is_some()
            && player.is_some_and(|p| !p.measures_fresh())
            && waited < MAX_HOLD;
        match self.shown {
            Some(i) if opening && i != state.index() && i < state.video_names().len() => {
                Some((i, MAX_HOLD - waited))
            }
            _ => {
                self.shown = Some(state.index());
                None
            }
        }
    }

    /// Modo emenda ligado.
    pub fn in_seam(&self) -> bool {
        self.seam.is_some()
    }

    /// Volta ao loop normal.
    pub fn stop_seam(&mut self) {
        self.seam = None;
    }

    /// j: toca a emenda do loop (o fim e o começo do vídeo) e para.
    /// Apertado de novo, toca outra vez.
    pub fn play_seam(&mut self, player: &mut dyn Playback, now: Instant) -> SeamStart {
        match player.duration() {
            Some(d) if d >= MIN_DURATION => {
                let seam = Seam::new(d);
                player.seek_exact(seam.start_at());
                self.seam = Some((seam, now));
                SeamStart::Started
            }
            Some(_) => SeamStart::TooShort,
            None => SeamStart::Unknown,
        }
    }

    /// Avança o modo emenda conforme a posição do vídeo (parando depois da
    /// volta ao começo).
    pub fn poll_seam(&mut self, player: &mut dyn Playback, now: Instant) {
        let Some((seam, since)) = self.seam.as_mut() else {
            return;
        };
        if seam.phase == Phase::Waiting {
            // Vídeo novo: toca a emenda dele assim que a duração chegar (um
            // vídeo curto demais toca normal, e o modo segue para o próximo)
            if let Some(d) = player.duration().filter(|d| *d >= MIN_DURATION) {
                *seam = Seam::new(d);
                *since = now;
                player.seek_exact(seam.start_at());
            }
            return;
        }
        seam.elapsed = now.saturating_duration_since(*since).as_secs_f64();
        seam.phase = seam.step(player.position());
    }

    /// A barra fina embaixo do vídeo: a da emenda no modo emenda, senão a do
    /// vídeo todo se `progress` (a tecla p) estiver ligado.
    pub fn progress(&self, player: &dyn Playback, progress: bool) -> Option<view::Progress> {
        let pos = player.position();
        if let Some((seam, _)) = &self.seam {
            return Some(view::Progress {
                fraction: seam.fraction(pos),
                seam: true,
            });
        }
        if !progress {
            return None;
        }
        let duration = player.duration()?;
        Some(view::Progress {
            fraction: (pos? / duration).clamp(0.0, 1.0) as f32,
            seam: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curation::Curation;
    use crate::state::Action;
    use crate::store::Memory;
    use std::path::PathBuf;
    use std::sync::Arc;

    /// Um player de mentira: guarda o que pediram.
    #[derive(Default)]
    struct Fake {
        loaded: Vec<PathBuf>,
        stopped: bool,
        paused: bool,
        duration: Option<f64>,
        position: Option<f64>,
        seeks: Vec<f64>,
        fresh: bool,
    }

    impl Playback for Fake {
        fn load(&mut self, path: &Path) {
            self.loaded.push(path.to_path_buf());
            self.fresh = false;
        }
        fn stop(&mut self) {
            self.stopped = true;
        }
        fn set_pause(&mut self, pause: bool) {
            self.paused = pause;
        }
        fn set_speed(&mut self, _speed: f64) {}
        fn duration(&self) -> Option<f64> {
            self.duration
        }
        fn position(&self) -> Option<f64> {
            self.position
        }
        fn seek_exact(&mut self, secs: f64) {
            self.seeks.push(secs);
        }
        fn measures_fresh(&self) -> bool {
            self.fresh
        }
    }

    fn state() -> AppState {
        let store = Arc::new(Memory::default().folder("pasta", &["a.mp4", "b.mp4"]));
        AppState::new(store, "pasta".into(), Curation::default())
    }

    #[test]
    /// Na troca, a tela segura o vídeo anterior até o novo abrir, ou até
    /// 1 s; aí tudo muda junto.
    fn troca_de_uma_vez() {
        let t0 = Instant::now();
        let (mut s, mut p, mut c) = (state(), Fake::default(), Current::new(t0));
        c.sync(&mut p, &s, false, t0);
        assert_eq!(p.loaded, [PathBuf::from("pasta/a.mp4")]);
        p.fresh = true;
        assert_eq!(c.held(Some(&p), &s, t0), None);

        s.apply(Action::Next);
        c.sync(&mut p, &s, false, t0);
        assert_eq!(p.loaded.len(), 2);
        let ms = Duration::from_millis;
        assert_eq!(c.held(Some(&p), &s, t0 + ms(300)), Some((0, ms(700))));
        // O novo abriu: mostra ele
        p.fresh = true;
        assert_eq!(c.held(Some(&p), &s, t0 + ms(400)), None);

        // Um vídeo que não abre: depois de 1 s, mostra o novo assim mesmo
        s.apply(Action::Next);
        c.sync(&mut p, &s, false, t0 + ms(500));
        assert!(c.held(Some(&p), &s, t0 + ms(900)).is_some());
        assert_eq!(c.held(Some(&p), &s, t0 + ms(1600)), None);
    }

    #[test]
    /// O modo emenda continua no vídeo seguinte: espera a duração dele e
    /// toca a emenda dele.
    fn emenda_segue_para_o_proximo() {
        let t0 = Instant::now();
        let (mut s, mut p, mut c) = (state(), Fake::default(), Current::new(t0));
        c.sync(&mut p, &s, false, t0);
        assert_eq!(c.play_seam(&mut p, t0), SeamStart::Unknown);
        p.duration = Some(3.0);
        assert_eq!(c.play_seam(&mut p, t0), SeamStart::TooShort);
        assert!(!c.in_seam());
        p.duration = Some(30.0);
        assert_eq!(c.play_seam(&mut p, t0), SeamStart::Started);
        assert_eq!(p.seeks, [28.0]);

        s.apply(Action::Next);
        p.duration = None;
        c.sync(&mut p, &s, false, t0);
        c.poll_seam(&mut p, t0);
        assert_eq!(p.seeks.len(), 1); // ainda sem a duração do novo
        p.duration = Some(20.0);
        c.poll_seam(&mut p, t0);
        assert_eq!(p.seeks, [28.0, 18.0]);

        // A galeria para o vídeo e desliga o modo
        s.apply(Action::ToggleGallery);
        c.sync(&mut p, &s, false, t0);
        assert!(p.paused && !c.in_seam());
    }

    #[test]
    /// Com a lixeira rodando, nada abre; depois, abre de novo.
    fn lixeira_segura_o_video() {
        let t0 = Instant::now();
        let (s, mut p, mut c) = (state(), Fake::default(), Current::new(t0));
        c.sync(&mut p, &s, true, t0);
        assert!(p.loaded.is_empty());
        c.sync(&mut p, &s, false, t0);
        assert_eq!(p.loaded.len(), 1);
        c.reload();
        c.sync(&mut p, &s, false, t0);
        assert_eq!(p.loaded.len(), 2);
    }
}
