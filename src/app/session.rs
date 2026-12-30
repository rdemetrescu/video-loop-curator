//! O que cada ação faz, sem egui: as teclas e os botões chegam como
//! [`Action`]s e saem como mudanças no estado e uma lista de [`Effect`]s,
//! que o `Core` aplica (avisos, redesenhar, gravar as configurações, abrir o
//! gerenciador de arquivos, começar uma cópia...). O que só o `Core` sabe (o
//! modo emenda, a lixeira rodando, o seletor de pasta aberto) chega num
//! [`Env`].

use super::panels::Panels;
use super::projection::Projection;
use super::slides::{Slides, SLIDE_INTERVAL};
use crate::compress::Kind;
use crate::curation::PurgePlan;
use crate::settings::Settings;
use crate::state::{Action, AppState};
use crate::video_info::fmt_number;
use crate::view::{self, Win};
use std::path::PathBuf;
use std::time::Instant;

/// Tamanho máximo dos campos do menu: a busca pelo nome e o intervalo
/// dos slides ("600" ou "2,5").
const SEARCH_MAX_CHARS: usize = 60;
const INTERVAL_MAX_CHARS: usize = 5;

/// O estado do app que as ações mudam.
pub(super) struct Session {
    pub(super) state: AppState,
    /// Configurações do app (Ctrl+,), gravadas na pasta de configuração.
    pub(super) settings: Settings,
    pub(super) panels: Panels,
    pub(super) slides: Slides,
    pub(super) projection: Projection,
    /// Na projeção com a tela simulada: ela no tamanho real, em pixels (r),
    /// em vez de na mesma proporção, o maior possível.
    pub(super) simulated_exact: bool,
}

/// O que o `Core` sabe e a sessão precisa para decidir.
#[derive(Default)]
pub(super) struct Env {
    /// Tocando a emenda do loop (j): o Esc volta ao loop normal.
    pub(super) in_seam: bool,
    /// A cópia em andamento ("Comprimindo a.mp4"), se há uma.
    pub(super) copying: Option<String>,
    /// O seletor de pasta (Ctrl+O) está aberto.
    pub(super) picking_folder: bool,
    /// As fontes do sistema já foram procuradas.
    pub(super) has_catalog: bool,
    /// O gerenciador de arquivos seleciona vários arquivos de uma vez.
    pub(super) selects_many: bool,
}

/// O que o `Core` faz depois de uma ação.
#[derive(Debug, PartialEq)]
pub(super) enum Effect {
    /// Aviso rápido na janela principal.
    Toast(String),
    /// Aviso que fica até a próxima tecla, clique ou rolagem (outra janela
    /// abre por cima e ele sumiria antes de a pessoa voltar).
    StickyToast(String),
    /// Redesenhar a janela onde a ação aconteceu.
    Repaint,
    /// Redesenhar todas as janelas (a principal e as de projeção).
    RepaintAll,
    /// Gravar as configurações (se não der, avisar).
    SaveSettings,
    /// Mostrar estes arquivos no gerenciador de arquivos.
    Reveal(Vec<PathBuf>),
    /// Abrir o seletor de pasta, começando nesta.
    PickFolder(Option<PathBuf>),
    /// Começar a cópia do vídeo `name` da pasta aberta.
    StartCopy(Kind, String),
    /// Mandar para a lixeira o que o plano diz.
    StartPurge(PurgePlan),
    /// Tocar a emenda do loop (j).
    PlaySeam,
    /// Sair do modo emenda.
    StopSeam,
    /// Procurar as fontes do sistema (a janela de fonte abriu).
    LoadFontCatalog,
}

impl Session {
    /// Aplica uma ação: as de negócio vão para o `AppState` (seguidas do
    /// aviso rápido, se houver); as de interface (janelas, projeção, slides)
    /// são tratadas aqui.
    pub(super) fn handle(&mut self, action: Action, env: &Env) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.state.apply(action) {
            self.panels.purge_plan = None; // as marcações podem ter mudado
                                           // A próxima vez a galeria abre nesta grade
            if matches!(action, Action::GridZoom(_)) && self.settings.galeria != self.state.grid() {
                self.settings.galeria = self.state.grid();
                out.push(Effect::SaveSettings);
            }
            out.push(Effect::Repaint);
            self.toast_after(action, &mut out);
            return out;
        }
        let toast = |out: &mut Vec<Effect>, text: String| out.push(Effect::Toast(text));
        match action {
            Action::ToggleProjection => {
                if self.projection.active {
                    self.projection.active = false;
                } else if self.projection.selected.iter().any(|s| *s) {
                    self.projection.active = true;
                    self.projection.error = None;
                } else {
                    self.projection.error =
                        Some("Nenhum monitor selecionado para projeção (tecla m)".into());
                }
            }
            Action::StopProjection => self.projection.active = false,
            Action::ToggleSimulation => {
                self.settings.simular_tela = !self.settings.simular_tela;
                out.push(Effect::SaveSettings);
                let (w, h) = self.settings.resolucao_simulada;
                let msg = if self.settings.simular_tela {
                    format!("Vendo como na tela simulada, {w}×{h} (v volta à tela real)")
                } else {
                    "Vendo na tela real (v simula a outra tela)".to_string()
                };
                toast(&mut out, msg);
                out.push(Effect::RepaintAll);
            }
            Action::ToggleSimulatedSize => {
                // Como na janela de monitores: dá para escolher antes de
                // projetar; só vale na projeção
                let msg = match self.settings.simulated() {
                    None => "r: só com a tela simulada ligada (v)".to_string(),
                    Some((w, h)) => {
                        self.simulated_exact = !self.simulated_exact;
                        let size = if self.simulated_exact {
                            format!("no tamanho real ({w}×{h} pixels)")
                        } else {
                            format!("{w}×{h}, o maior possível")
                        };
                        let later = if self.projection.active {
                            ""
                        } else {
                            " (vale na projeção, F11)"
                        };
                        format!("Tela simulada {size}{later}")
                    }
                };
                toast(&mut out, msg);
                out.push(Effect::RepaintAll);
            }
            // Esc fecha primeiro o que está por cima (ver Panels::escape);
            // depois sai do modo emenda; depois sai da galeria (ou volta a
            // ela, se o vídeo foi aberto por lá); depois para a projeção.
            // Nunca fecha o app (isso é com Alt+F4, de qualquer tela)
            Action::Escape => {
                if self.panels.escape() {
                } else if env.in_seam {
                    out.push(Effect::StopSeam);
                } else if self.state.gallery_back_pending() {
                    self.state.gallery_back();
                } else {
                    self.projection.active = false;
                }
            }
            Action::ToggleIdentify => {
                self.panels.identify = !self.panels.identify;
                out.push(Effect::RepaintAll);
            }
            Action::ToggleMonitorPanel => {
                self.panels.toggle(Win::Monitors);
            }
            // Só com a janela de monitores aberta; número sem monitor não faz nada
            Action::ToggleMonitor(n) if self.panels.is_open(Win::Monitors) => {
                if let Some(sel) = n
                    .checked_sub(1)
                    .and_then(|i| self.projection.selected.get_mut(i))
                {
                    *sel = !*sel;
                }
            }
            Action::ToggleMonitor(_) => {}
            Action::SetSimulatedSize(w, h) => {
                self.settings.resolucao_simulada = (w, h);
                out.push(Effect::SaveSettings);
                out.push(Effect::RepaintAll);
            }
            Action::ConfirmPurge => {
                if let Some(plan) = self.panels.purge_plan.take() {
                    self.panels.open = None;
                    out.push(Effect::StartPurge(plan));
                }
            }
            Action::NextSlide | Action::PrevSlide => {
                let delta = if action == Action::NextSlide { 1 } else { -1 };
                let timer_was_on = self.slides.timer;
                if let Some((slide, total)) = self.slides.step(self.state.style(), delta) {
                    let note = if timer_was_on {
                        " · temporizador desligado"
                    } else {
                        ""
                    };
                    toast(&mut out, format!("Slide {} de {}{}", slide, total, note));
                }
            }
            Action::ToggleSlideTimer => {
                self.slides.toggle_timer();
                let msg = if self.slides.timer {
                    format!(
                        "Temporizador dos slides ligado ({})",
                        secs_label(self.state.style().slide_interval_secs)
                    )
                } else {
                    "Temporizador dos slides desligado".to_string()
                };
                toast(&mut out, msg);
            }
            // O menu é mais uma janela: abrir fecha a que estiver aberta
            Action::OpenTextMenu => {
                self.panels.close_all();
                self.set_menu(view::Menu::Text, &mut out);
            }
            Action::CloseMenu => self.set_menu(view::Menu::None, &mut out),
            Action::StartIntervalInput => {
                // Começa com o valor atual, selecionado: Enter o confirma, e o
                // primeiro número digitado o substitui
                let now = fmt_number(self.state.style().slide_interval_secs);
                self.set_menu(view::Menu::Interval(view::TextField::with(now)), &mut out);
            }
            Action::StartSearch => {
                // A busca de antes fica guardada para o Esc voltar a ela
                self.panels.close_all();
                self.panels.search_before = self.state.filters().name().map(str::to_string);
                // Uma busca já ligada vem selecionada, como no intervalo
                let now = self.panels.search_before.clone().unwrap_or_default();
                self.set_menu(view::Menu::Search(view::TextField::with(now)), &mut out);
            }
            Action::FieldChar(_)
            | Action::FieldBackspace
            | Action::FieldDelete
            | Action::FieldCursor(_) => {
                let (field, search) = match &mut self.panels.menu {
                    view::Menu::Search(f) => (f, true),
                    view::Menu::Interval(f) => (f, false),
                    _ => return out,
                };
                match action {
                    Action::FieldChar(c) if search => field.insert(c, SEARCH_MAX_CHARS),
                    // O intervalo: com uma vírgula só
                    Action::FieldChar(c) => {
                        let c = if c == '.' { ',' } else { c };
                        if !(c == ',' && !field.selected && field.text.contains(',')) {
                            field.insert(c, INTERVAL_MAX_CHARS);
                        }
                    }
                    Action::FieldBackspace => field.backspace(),
                    Action::FieldDelete => field.delete(),
                    Action::FieldCursor(m) => field.move_cursor(m),
                    _ => {}
                }
                if search && !matches!(action, Action::FieldCursor(_)) {
                    let text = field.text.clone();
                    self.state.change_filters(|f| f.set_name(Some(text)));
                }
                out.push(Effect::RepaintAll);
            }
            Action::SearchConfirm => self.set_menu(view::Menu::None, &mut out),
            Action::SearchCancel => {
                let before = self.panels.search_before.take();
                self.state.change_filters(|f| f.set_name(before));
                self.set_menu(view::Menu::None, &mut out);
            }
            Action::IntervalConfirm => {
                let typed = match &self.panels.menu {
                    view::Menu::Interval(f) => f.text.replace(',', "."),
                    _ => String::new(),
                };
                self.set_menu(view::Menu::None, &mut out);
                match typed.parse::<f64>() {
                    Ok(secs) if SLIDE_INTERVAL.contains(&secs) => {
                        let mut style = self.state.style().clone();
                        style.slide_interval_secs = secs;
                        self.state.set_style(style);
                        self.slides.timer = true;
                        self.slides.since = Instant::now();
                        toast(
                            &mut out,
                            format!("Slides a cada {} · temporizador ligado", secs_label(secs)),
                        );
                    }
                    _ if typed.is_empty() => {}
                    _ => toast(
                        &mut out,
                        format!(
                            "Intervalo inválido (de {} a {})",
                            fmt_number(*SLIDE_INTERVAL.start()),
                            secs_label(*SLIDE_INTERVAL.end())
                        ),
                    ),
                }
            }
            Action::ToggleTextPanel => {
                let open = self.panels.toggle(Win::Text);
                self.panels.focus_text = open;
                if open {
                    self.panels.text_draft = Some(self.state.style().text.clone());
                }
            }
            Action::Compress => self.start_copy(Kind::Compress, env, &mut out),
            Action::Mute => self.start_copy(Kind::Mute, env, &mut out),
            Action::RevealCurrent => {
                if let Some(path) = self.state.current_path() {
                    out.push(Effect::Reveal(vec![path]));
                }
            }
            Action::RevealFiltered => {
                let paths = self.state.visible_paths();
                let msg = match paths.len() {
                    0 => "Nenhum vídeo passa pelos filtros".to_string(),
                    1 => "Abrindo a pasta com 1 vídeo selecionado".to_string(),
                    n if env.selects_many => {
                        format!("Abrindo a pasta com {n} vídeos selecionados")
                    }
                    n => format!(
                        "Abrindo a pasta ({n} vídeos passam pelos filtros; o \
                         gerenciador de arquivos não seleciona vários de uma vez)"
                    ),
                };
                // O gerenciador de arquivos abre por cima: o aviso espera a volta
                out.push(Effect::StickyToast(msg));
                out.push(Effect::Reveal(paths));
            }
            // A lista de atalhos abre por cima da janela aberta, sem fechá-la:
            // é uma consulta no meio de outra coisa (ver `Panels::help`)
            Action::ToggleHelpPanel => self.panels.help = !self.panels.help,
            Action::ToggleSettingsPanel => {
                self.panels.toggle(Win::Settings);
            }
            Action::ToggleProgress => {
                self.settings.progresso = !self.settings.progresso;
                out.push(Effect::SaveSettings);
                let on = if self.settings.progresso {
                    "ligada"
                } else {
                    "desligada"
                };
                toast(&mut out, format!("Barra de progresso {on}"));
            }
            Action::PlaySeam if !self.state.in_gallery() => out.push(Effect::PlaySeam),
            Action::PlaySeam => {}
            Action::TogglePurgePanel if !self.state.has_folder() => {
                toast(
                    &mut out,
                    "Abra uma pasta de vídeos primeiro (Ctrl+O)".to_string(),
                );
            }
            Action::TogglePurgePanel => {
                self.panels.toggle(Win::Purge);
                self.panels.purge_plan = None;
            }
            // A janela do sistema bloqueia até ser fechada: o Core a abre em
            // outra thread, para o vídeo continuar
            Action::ChangeFolder if !env.picking_folder => {
                let start = self
                    .state
                    .has_folder()
                    .then(|| self.state.video_dir().to_path_buf());
                out.push(Effect::PickFolder(start));
            }
            Action::ToggleFilterPanel => {
                self.panels.toggle(Win::Filters);
            }
            Action::ToggleFontPanel => {
                self.panels.toggle(Win::Fonts);
                self.panels.font_scroll = self.panels.is_open(Win::Fonts);
                if self.panels.is_open(Win::Fonts) && !env.has_catalog {
                    out.push(Effect::LoadFontCatalog);
                }
            }
            _ => {}
        }
        out
    }

    /// Abre, troca ou fecha o menu de teclas (aparece em todas as janelas).
    fn set_menu(&mut self, menu: view::Menu, out: &mut Vec<Effect>) {
        self.panels.menu = menu;
        out.push(Effect::RepaintAll);
    }

    /// Aviso rápido depois de uma ação do estado (estilo, tamanho, grade,
    /// filtros...).
    fn toast_after(&self, action: Action, out: &mut Vec<Effect>) {
        let msg = match action {
            Action::NextLyricsEffect | Action::PrevLyricsEffect => {
                format!("Letra: {}", self.state.style().effect_label())
            }
            Action::GridZoom(_) => {
                let (cols, rows) = self.state.grid();
                format!("Grade {}x{}", cols, rows)
            }
            Action::ToggleFill if self.state.fill() => {
                "Vídeo preenchendo a tela (cortando o que sobra)".to_string()
            }
            Action::ToggleFill => "Vídeo no tamanho original (s preenche a tela)".to_string(),
            Action::ToggleLyrics if self.state.lyrics_hidden() => {
                "Letra escondida (l mostra)".to_string()
            }
            Action::ToggleLyrics => "Letra visível".to_string(),
            Action::ClearFilters
            | Action::CycleRatingFilter
            | Action::CycleKindFilter
            | Action::SetRatingFilter(_)
            | Action::SetKindFilter(_)
            | Action::CycleLoopFilter
            | Action::SetLoopFilter(_)
            | Action::SetColorFilter(_) => {
                out.push(Effect::RepaintAll);
                self.state.filters().summary(self.state.position().1)
            }
            _ => return,
        };
        out.push(Effect::Toast(msg));
    }

    /// Shift+C: começa a gravar a cópia mais leve do vídeo atual; Shift+S, a
    /// cópia sem som.
    fn start_copy(&self, kind: Kind, env: &Env, out: &mut Vec<Effect>) {
        let Some(name) = self.state.current_name() else {
            return;
        };
        let output = crate::compress::output_name(kind, name);
        let msg = if let Some(doing) = &env.copying {
            format!("Espere terminar: {doing}")
        } else if crate::compress::is_output(kind, name) {
            match kind {
                Kind::Compress => "Este vídeo já é uma cópia comprimida",
                Kind::Mute => "Este vídeo já é uma cópia sem som",
            }
            .to_string()
        } else if kind == Kind::Mute && self.state.sound(name) == Some(false) {
            "Este vídeo não tem som (ou só uma trilha muda)".to_string()
        } else if self.state.has_file(&output) {
            format!("Já existe {}", output)
        } else {
            out.push(Effect::StartCopy(kind, name.to_string()));
            format!("{} → {}", kind.doing(name), output)
        };
        out.push(Effect::Toast(msg));
    }
}

/// Segundos para os avisos: "5 s", "2,5 s".
pub(super) fn secs_label(secs: f64) -> String {
    format!("{} s", fmt_number(secs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::RatingFilter;
    use crate::store::Memory;
    use std::sync::Arc;

    fn session(videos: &[&str]) -> Session {
        let store = Arc::new(Memory::default().folder("pasta", videos));
        Session {
            state: AppState::open(store, "pasta".into()).unwrap(),
            settings: Settings::default(),
            panels: Panels::default(),
            slides: Slides::new(),
            projection: Projection {
                monitors: Vec::new(),
                monitor_error: None,
                selected: vec![false, false],
                active: false,
                error: None,
                root_minimized: false,
                refits: Default::default(),
            },
            simulated_exact: false,
        }
    }

    fn toasts(effects: &[Effect]) -> Vec<&str> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Toast(t) | Effect::StickyToast(t) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn esc_fecha_a_janela_depois_a_emenda_depois_a_galeria() {
        let mut s = session(&["a.mp4", "b.mp4"]);
        let seam = Env {
            in_seam: true,
            ..Env::default()
        };
        s.handle(Action::ToggleGallery, &Env::default());
        s.handle(Action::ToggleFilterPanel, &Env::default());
        s.projection.active = true;
        assert!(s.handle(Action::Escape, &seam).is_empty());
        assert_eq!(s.panels.top(), None);
        assert_eq!(s.handle(Action::Escape, &seam), [Effect::StopSeam]);
        s.handle(Action::Escape, &Env::default());
        assert!(!s.state.in_gallery() && s.projection.active);
        s.handle(Action::Escape, &Env::default());
        assert!(!s.projection.active);
    }

    #[test]
    fn filtro_trocado_avisa_com_o_resumo() {
        let mut s = session(&["a.mp4", "b.mp4"]);
        let out = s.handle(Action::SetRatingFilter(RatingFilter::Selected), &Env::default());
        assert_eq!(toasts(&out), ["Favoritos: nenhum vídeo"]);
        assert!(out.contains(&Effect::RepaintAll));
    }

    #[test]
    fn grade_nova_fica_gravada() {
        let mut s = session(&["a.mp4"]);
        let out = s.handle(Action::GridZoom(1), &Env::default());
        assert_eq!(s.settings.galeria, s.state.grid());
        assert!(out.contains(&Effect::SaveSettings));
        assert!(toasts(&out)[0].starts_with("Grade "));
    }

    #[test]
    fn busca_digitada_filtra_e_esc_volta_a_de_antes() {
        let mut s = session(&["agua.mp4", "ceu.mp4", "mar.mp4"]);
        let env = Env::default();
        s.handle(Action::StartSearch, &env);
        for c in "ceu".chars() {
            s.handle(Action::FieldChar(c), &env);
        }
        assert_eq!(s.state.current_name(), Some("ceu.mp4"));
        s.handle(Action::SearchConfirm, &env);
        s.handle(Action::StartSearch, &env);
        s.handle(Action::FieldChar('r'), &env); // substitui o "ceu" selecionado
        assert_eq!(s.state.current_name(), Some("mar.mp4"));
        s.handle(Action::SearchCancel, &env);
        assert_eq!(s.state.filters().name(), Some("ceu"));
        assert_eq!(s.panels.menu, view::Menu::None);
    }

    #[test]
    fn intervalo_dos_slides_valido_e_invalido() {
        let mut s = session(&["a.mp4"]);
        let env = Env::default();
        let typed = |s: &mut Session, text: &str| {
            s.handle(Action::StartIntervalInput, &env);
            for c in text.chars() {
                s.handle(Action::FieldChar(c), &env);
            }
            s.handle(Action::IntervalConfirm, &env)
        };
        let out = typed(&mut s, "2.5");
        assert_eq!(toasts(&out), ["Slides a cada 2,5 s · temporizador ligado"]);
        assert_eq!(s.state.style().slide_interval_secs, 2.5);
        let out = typed(&mut s, "900");
        assert_eq!(toasts(&out), ["Intervalo inválido (de 0,5 a 600 s)"]);
        assert_eq!(s.state.style().slide_interval_secs, 2.5);
    }

    #[test]
    fn copia_so_quando_da() {
        let mut s = session(&["a.mp4", "a_compressed.mp4", "b.mp4"]);
        let env = Env::default();
        let out = s.handle(Action::Compress, &env);
        assert_eq!(toasts(&out), ["Já existe a_compressed.mp4"]);
        let busy = Env {
            copying: Some("Comprimindo x.mp4".into()),
            ..Env::default()
        };
        s.handle(Action::Next, &env);
        s.handle(Action::Next, &env);
        assert_eq!(s.state.current_name(), Some("b.mp4"));
        let out = s.handle(Action::Compress, &busy);
        assert_eq!(toasts(&out), ["Espere terminar: Comprimindo x.mp4"]);
        let out = s.handle(Action::Compress, &env);
        assert_eq!(out[0], Effect::StartCopy(Kind::Compress, "b.mp4".into()));
    }

    #[test]
    fn projecao_sem_monitor_explica() {
        let mut s = session(&["a.mp4"]);
        s.handle(Action::ToggleProjection, &Env::default());
        assert!(!s.projection.active && s.projection.error.is_some());
        s.handle(Action::ToggleMonitorPanel, &Env::default());
        s.handle(Action::ToggleMonitor(2), &Env::default());
        s.handle(Action::ToggleProjection, &Env::default());
        assert!(s.projection.active && s.projection.error.is_none());
    }

    #[test]
    fn seletor_de_pasta_abre_uma_vez_so() {
        let mut s = session(&["a.mp4"]);
        let out = s.handle(Action::ChangeFolder, &Env::default());
        assert_eq!(out, [Effect::PickFolder(Some("pasta".into()))]);
        let picking = Env {
            picking_folder: true,
            ..Env::default()
        };
        assert!(s.handle(Action::ChangeFolder, &picking).is_empty());
    }
}
