//! O vídeo atual na tela: o mpv, qual vídeo ele abriu, qual a tela mostra
//! durante a troca (o anterior, até o novo abrir, com os dados dele) e o
//! modo emenda (j). O mpv fica atrás de [`Playback`] (nos testes, um player
//! de mentira); o relógio vem de fora (`now`).

use crate::ffmpeg::Probe;
use crate::player::Player;
use crate::seam::{Phase, Seam, MIN_DURATION};
use crate::settings::BitrateAlert;
use crate::state::AppState;
use crate::video_info::VideoInfo;
use crate::view;
use std::path::{Path, PathBuf};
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
    /// As medidas do vídeo aberto.
    fn measures(&self) -> Probe;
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
    fn measures(&self) -> Probe {
        Player::measures(self)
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

pub struct Current<P: Playback = Player> {
    /// O mpv (None: não deu para abrir; o app segue sem vídeo).
    player: Option<P>,
    /// Índice do vídeo aberto no mpv (None: nenhum).
    loaded: Option<usize>,
    /// Quando ele começou a abrir.
    load_started: Instant,
    /// O vídeo que a tela mostra (contador, nome, dados, marcações).
    shown: Option<usize>,
    /// Modo emenda (j) e quando a fase atual começou.
    seam: Option<(Seam, Instant)>,
    /// Tamanho do arquivo do vídeo atual (lido uma vez por vídeo).
    file_size: Option<(PathBuf, Option<u64>)>,
    /// Os últimos dados mostrados do vídeo tocando: na troca, continuam até
    /// o mpv ter os do novo, e aí mudam todos juntos (sem piscar nem misturar
    /// os dois vídeos).
    shown_info: Option<VideoInfo>,
}

impl<P: Playback> Current<P> {
    pub fn new(player: Option<P>, now: Instant) -> Self {
        Current {
            player,
            loaded: None,
            load_started: now,
            shown: None,
            seam: None,
            file_size: None,
            shown_info: None,
        }
    }

    /// O mpv, para o que é só dele (desenhar o quadro, as configurações de
    /// vídeo, o último erro).
    pub fn player(&self) -> Option<&P> {
        self.player.as_ref()
    }

    pub fn player_mut(&mut self) -> Option<&mut P> {
        self.player.as_mut()
    }

    /// Fecha o mpv (o app está fechando).
    pub fn close(&mut self) {
        self.player = None;
    }

    /// Para o vídeo (a lixeira vai apagar arquivos).
    pub fn stop(&mut self) {
        if let Some(p) = self.player.as_mut() {
            p.stop();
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
    pub fn sync(&mut self, state: &AppState, purging: bool, now: Instant) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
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
        player.set_speed(state.current_look().speed);
    }

    /// Na troca de vídeo, o anterior, que a tela continua mostrando até o
    /// player abrir o novo: aí contador, nome, dados e imagem mudam juntos (e
    /// não cada um quando o seu dado chega). Com ele, quanto falta para
    /// soltar (até [`MAX_HOLD`]). None: mostrar o atual.
    pub fn held(&mut self, state: &AppState, now: Instant) -> Option<(usize, Duration)> {
        let waited = now.saturating_duration_since(self.load_started);
        let opening = !state.in_gallery()
            && state.current_name().is_some()
            && self.player.as_ref().is_some_and(|p| !p.measures_fresh())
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
    pub fn play_seam(&mut self, now: Instant) -> SeamStart {
        let Some(player) = self.player.as_mut() else {
            return SeamStart::Unknown;
        };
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
    pub fn poll_seam(&mut self, now: Instant) {
        let (Some((seam, since)), Some(player)) = (self.seam.as_mut(), self.player.as_mut()) else {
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
    /// vídeo todo se `progress` (a tecla p) estiver ligado. Na galeria,
    /// nenhuma.
    pub fn progress(&self, state: &AppState, progress: bool) -> Option<view::Progress> {
        if state.in_gallery() {
            return None;
        }
        let player = self.player.as_ref()?;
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

    /// Dados do vídeo atual para a barra. Na galeria o mpv não está tocando
    /// o selecionado: as medidas são as do ffprobe (`gallery_probe`), se já
    /// medidas. Na troca de vídeo, os dados do anterior continuam até o mpv
    /// ter os do novo.
    pub fn info(
        &mut self,
        state: &AppState,
        in_gallery: bool,
        gallery_probe: Option<Probe>,
        alert: BitrateAlert,
    ) -> VideoInfo {
        let player = self.player.as_ref().filter(|_| !in_gallery);
        if player.is_some_and(|p| !p.measures_fresh()) {
            if let Some(info) = self.shown_info {
                return info;
            }
        }
        let path = state.current_path();
        if self.file_size.as_ref().map(|(p, _)| p) != path.as_ref() {
            self.file_size = path.map(|p| {
                let bytes = std::fs::metadata(&p).ok().map(|m| m.len());
                (p, bytes)
            });
        }
        let bytes = self.file_size.as_ref().and_then(|(_, b)| *b);
        let name = state.current_name();
        let probe = match player {
            Some(p) => p.measures(),
            None => gallery_probe.unwrap_or_default(),
        };
        // A tela entra depois, conforme a janela
        let info = VideoInfo {
            loop_cut: name.and_then(|n| state.loop_cut(n).ratio()),
            audio: name.and_then(|n| state.sound(n)),
            ..VideoInfo::measured(probe, bytes, alert)
        };
        if player.is_some() {
            self.shown_info = Some(info);
        }
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        fn measures(&self) -> Probe {
            Probe {
                fps: Some(self.loaded.len() as f64),
                ..Probe::default()
            }
        }
    }

    fn current(t0: Instant) -> Current<Fake> {
        Current::new(Some(Fake::default()), t0)
    }

    /// O player de mentira, para ver o que pediram e mudar o que ele diz.
    fn fake(c: &mut Current<Fake>) -> &mut Fake {
        c.player.as_mut().unwrap()
    }

    fn state() -> AppState {
        let store = Arc::new(Memory::default().folder("pasta", &["a.mp4", "b.mp4"]));
        AppState::open(store, "pasta".into()).unwrap()
    }

    #[test]
    /// Na troca, a tela segura o vídeo anterior até o novo abrir, ou até
    /// 1 s; aí tudo muda junto.
    fn troca_de_uma_vez() {
        let t0 = Instant::now();
        let (mut s, mut c) = (state(), current(t0));
        c.sync(&s, false, t0);
        assert_eq!(fake(&mut c).loaded, [PathBuf::from("pasta/a.mp4")]);
        fake(&mut c).fresh = true;
        assert_eq!(c.held(&s, t0), None);

        s.apply(Action::Next);
        c.sync(&s, false, t0);
        assert_eq!(fake(&mut c).loaded.len(), 2);
        let ms = Duration::from_millis;
        assert_eq!(c.held(&s, t0 + ms(300)), Some((0, ms(700))));
        // O novo abriu: mostra ele
        fake(&mut c).fresh = true;
        assert_eq!(c.held(&s, t0 + ms(400)), None);

        // Um vídeo que não abre: depois de 1 s, mostra o novo assim mesmo
        s.apply(Action::Next);
        c.sync(&s, false, t0 + ms(500));
        assert!(c.held(&s, t0 + ms(900)).is_some());
        assert_eq!(c.held(&s, t0 + ms(1600)), None);
    }

    #[test]
    /// O modo emenda continua no vídeo seguinte: espera a duração dele e
    /// toca a emenda dele.
    fn emenda_segue_para_o_proximo() {
        let t0 = Instant::now();
        let (mut s, mut c) = (state(), current(t0));
        c.sync(&s, false, t0);
        assert_eq!(c.play_seam(t0), SeamStart::Unknown);
        fake(&mut c).duration = Some(3.0);
        assert_eq!(c.play_seam(t0), SeamStart::TooShort);
        assert!(!c.in_seam());
        fake(&mut c).duration = Some(30.0);
        assert_eq!(c.play_seam(t0), SeamStart::Started);
        assert_eq!(fake(&mut c).seeks, [28.0]);

        s.apply(Action::Next);
        fake(&mut c).duration = None;
        c.sync(&s, false, t0);
        c.poll_seam(t0);
        assert_eq!(fake(&mut c).seeks.len(), 1); // ainda sem a duração do novo
        fake(&mut c).duration = Some(20.0);
        c.poll_seam(t0);
        assert_eq!(fake(&mut c).seeks, [28.0, 18.0]);

        // A galeria para o vídeo e desliga o modo
        s.apply(Action::ToggleGallery);
        c.sync(&s, false, t0);
        assert!(fake(&mut c).paused && !c.in_seam());
    }

    #[test]
    /// Com a lixeira rodando, nada abre; depois, abre de novo.
    fn lixeira_segura_o_video() {
        let t0 = Instant::now();
        let (s, mut c) = (state(), current(t0));
        c.sync(&s, true, t0);
        assert!(fake(&mut c).loaded.is_empty());
        c.sync(&s, false, t0);
        assert_eq!(fake(&mut c).loaded.len(), 1);
        c.reload();
        c.sync(&s, false, t0);
        assert_eq!(fake(&mut c).loaded.len(), 2);
    }

    #[test]
    /// Na troca, os dados do vídeo anterior continuam até o mpv ter os do
    /// novo; na galeria, são os do ffprobe.
    fn dados_mudam_junto_com_o_video() {
        let t0 = Instant::now();
        let (mut s, mut c) = (state(), current(t0));
        let alert = BitrateAlert::default();
        c.sync(&s, false, t0);
        fake(&mut c).fresh = true;
        let first = c.info(&s, false, None, alert);
        s.apply(Action::Next);
        c.sync(&s, false, t0); // abrindo o b.mp4: medidas ainda do a.mp4
        assert_eq!(c.info(&s, false, None, alert), first);
        fake(&mut c).fresh = true;
        assert_ne!(c.info(&s, false, None, alert), first);
        let probe = Probe {
            fps: Some(25.0),
            ..Probe::default()
        };
        let gallery = c.info(&s, true, Some(probe), alert);
        assert_eq!(gallery, c.info(&s, true, Some(probe), alert));
        assert_ne!(gallery, first);
    }
}
