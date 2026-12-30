//! O que cada ação faz, sem egui: as teclas e os botões chegam como
//! [`Action`]s, o que as janelas devolvem como um [`WindowEvent`] e o que
//! terminou em segundo plano como um [`Done`]; os três
//! saem como mudanças no estado e uma lista de [`Effect`]s, que o `Core`
//! aplica (avisos, redesenhar, gravar as configurações, abrir o gerenciador
//! de arquivos, começar uma cópia...). O que só o `Core` sabe (o modo emenda,
//! a cópia em andamento, o seletor de pasta aberto) chega num [`Env`].

use super::panels::Panels;
use super::projection::Projection;
use super::slides::{Slides, SLIDE_INTERVAL};
use super::work::{Copied, Done, Purged};
use crate::action::Action;
use crate::analysis::AnalysisResult;
use crate::compress::Kind;
use crate::curation::PurgePlan;
use crate::filters::{cycle, FilterSet, KindFilter, LoopFilter, RatingFilter};
use crate::settings::Settings;
use crate::state::AppState;
use crate::style::LyricsStyle;
use crate::video_info::{fmt_number, size_label};
use crate::view::{self, Win};
use std::path::PathBuf;
use std::time::Instant;

/// Tamanho máximo dos campos do menu: a busca pelo nome e o intervalo
/// dos slides ("600" ou "2,5").
const SEARCH_MAX_CHARS: usize = 60;
const INTERVAL_MAX_CHARS: usize = 5;

/// Quantos vídeos que a análise não conseguiu ler aparecem nas
/// configurações (o resto vira "… e mais N").
const LISTED_FAILURES: usize = 5;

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
    /// Ver se há vídeos sem análise (ao abrir a pasta ou quando a lista
    /// muda) e, conforme as configurações, analisar ou perguntar.
    pub(super) analysis_check: bool,
    /// O último erro da análise dos vídeos (nas configurações).
    pub(super) analysis_error: Option<String>,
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
    /// A análise dos vídeos está rodando.
    pub(super) analyzing: bool,
}

/// O que uma janela devolveu (as que não devolvem [`Action`]s).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum WindowEvent {
    /// A janela aberta foi fechada (no X, ou "Descartar" na de texto).
    Closed,
    /// Ctrl+S na janela de texto: o rascunho vai para a tela.
    SaveText,
    /// A janela de fonte mudou o estilo da letra.
    Style(LyricsStyle),
    /// As configurações mudaram.
    Settings(Settings),
    /// Analisar os vídeos (nas configurações ou na pergunta): só os que
    /// faltam, ou todos de novo (`from_scratch`).
    Analyze { from_scratch: bool },
    /// "Agora não" na pergunta da análise.
    DeclinePrompt,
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
    /// A pasta foi lida de novo: refazer o que foi lido dela (a galeria).
    FolderRead,
    /// Abrir de novo o vídeo atual no mpv.
    ReloadVideo,
    /// Vigiar a pasta aberta (ela foi trocada).
    RestartWatch,
    /// Lembrar a pasta para a próxima vez que o app abrir.
    RememberFolder(PathBuf),
    /// Analisar os vídeos da pasta (todos de novo, com `true`).
    StartAnalysis(bool),
    /// Passar ao mpv a decodificação e a suavização das configurações.
    PlayerSettings,
}

impl Session {
    /// Aplica uma ação. Cada [`Action`] tem um braço só no `match` (o
    /// compilador cobra o de uma ação nova): as do vídeo atual, das
    /// marcações e da exibição viram operações do `AppState` (ver
    /// [`Session::change`]); as das janelas, da projeção e dos slides são
    /// tratadas aqui.
    pub(super) fn handle(&mut self, action: Action, env: &Env) -> Vec<Effect> {
        let mut out = self.act(action, env);
        self.settle(&mut out);
        out
    }

    /// O que uma janela devolveu.
    pub(super) fn window(&mut self, event: WindowEvent, env: &Env) -> Vec<Effect> {
        let mut out = Vec::new();
        match event {
            WindowEvent::Closed => self.panels.open = None,
            WindowEvent::SaveText => {
                if let Some(draft) = self.panels.text_draft.take() {
                    let mut style = self.state.style().clone();
                    style.text = draft;
                    self.state.set_style(style);
                    out.push(Effect::Toast("Letra salva".to_string()));
                    out.push(Effect::RepaintAll);
                }
                self.panels.open = None;
            }
            WindowEvent::Style(style) => {
                self.state.set_style(style);
                out.push(Effect::RepaintAll);
            }
            WindowEvent::Settings(settings) => {
                self.settings = settings;
                out.push(Effect::PlayerSettings);
                out.push(Effect::SaveSettings);
                out.push(Effect::RepaintAll);
            }
            WindowEvent::Analyze { from_scratch } => {
                out.extend(self.start_analysis(from_scratch, env.analyzing))
            }
            WindowEvent::DeclinePrompt => self.panels.prompt = false,
        }
        self.settle(&mut out);
        out
    }

    /// Depois de cada ação ou janela: a janela de texto fechada sem Ctrl+S
    /// (Esc, X, outra janela aberta) descarta o rascunho, avisando se havia
    /// alteração; a janela de fonte fechada desliga a frase de teste; a de
    /// apagar aberta tem o plano em dia (é calculado só aqui, não a cada
    /// quadro: consulta o disco para cada vídeo).
    fn settle(&mut self, out: &mut Vec<Effect>) {
        if !self.panels.is_open(Win::Text) {
            if let Some(draft) = self.panels.text_draft.take() {
                if draft != self.state.style().text {
                    out.push(Effect::Toast("Alteração da letra descartada".to_string()));
                }
            }
        }
        if !self.panels.is_open(Win::Fonts) {
            self.panels.font_ui.sample = false;
        }
        if self.panels.is_open(Win::Purge) && self.panels.purge_plan.is_none() {
            self.panels.purge_plan = Some(self.state.purge_plan());
        }
    }

    /// Começa a análise, se há pasta e ela não está rodando.
    fn start_analysis(&mut self, from_scratch: bool, analyzing: bool) -> Option<Effect> {
        // Sem pasta, o caminho vazio seria a pasta de onde o app foi aberto
        if analyzing || !self.state.has_folder() {
            return None;
        }
        self.panels.prompt = false;
        self.analysis_error = None;
        Some(Effect::StartAnalysis(from_scratch))
    }

    fn act(&mut self, action: Action, env: &Env) -> Vec<Effect> {
        let mut out = Vec::new();
        let toast = |out: &mut Vec<Effect>, text: String| out.push(Effect::Toast(text));
        match action {
            // O vídeo atual, as marcações e a exibição: no AppState
            Action::Next => return self.change(action, out, |s| s.step(1)),
            Action::Prev => return self.change(action, out, |s| s.step(-1)),
            Action::ToggleStatus(status) => {
                return self.change(action, out, |s| s.toggle_status(status))
            }
            Action::ToggleTag(i) => return self.change(action, out, |s| s.toggle_tag(i)),
            Action::ToggleTagNamed(name) => {
                return self.change(action, out, |s| s.toggle_tag_named(name))
            }
            Action::CycleDisplayMode => {
                return self.change(action, out, |s| s.cycle_display_mode())
            }
            Action::ToggleFill => return self.change(action, out, |s| s.toggle_fill()),
            Action::NextLyricsEffect => return self.change(action, out, |s| s.cycle_effect(1)),
            Action::PrevLyricsEffect => return self.change(action, out, |s| s.cycle_effect(-1)),
            Action::ToggleLyrics => return self.change(action, out, |s| s.toggle_lyrics()),
            Action::ToggleGallery => return self.change(action, out, |s| s.toggle_gallery()),
            Action::GridMove(dx, dy) => return self.change(action, out, |s| s.grid_move(dx, dy)),
            Action::GridPage(dir) => return self.change(action, out, |s| s.grid_page(dir)),
            Action::GridHome => return self.change(action, out, |s| s.select_position(0)),
            Action::GridEnd => return self.change(action, out, |s| s.select_position(isize::MAX)),
            Action::GridZoom(dir) => return self.change(action, out, |s| s.grid_zoom(dir)),
            Action::SelectPosition(p) => {
                return self.change(action, out, |s| s.select_position(p as isize))
            }
            Action::OpenSelected => return self.change(action, out, |s| s.open_selected()),
            Action::ClearFilters => {
                return self.change(action, out, |s| {
                    s.change_filters(|f| *f = FilterSet::default())
                })
            }
            Action::CycleRatingFilter => {
                return self.change(action, out, |s| {
                    s.change_filters(|f| f.rating = cycle(&RatingFilter::ALL, f.rating))
                })
            }
            Action::CycleKindFilter => {
                return self.change(action, out, |s| {
                    s.change_filters(|f| f.kind = cycle(&KindFilter::ALL, f.kind))
                })
            }
            Action::CycleLoopFilter => {
                return self.change(action, out, |s| {
                    s.change_filters(|f| f.loop_ = cycle(&LoopFilter::ALL, f.loop_))
                })
            }
            Action::SetRatingFilter(r) => {
                return self.change(action, out, |s| s.change_filters(|f| f.rating = r))
            }
            Action::SetKindFilter(k) => {
                return self.change(action, out, |s| s.change_filters(|f| f.kind = k))
            }
            Action::SetLoopFilter(l) => {
                return self.change(action, out, |s| s.change_filters(|f| f.loop_ = l))
            }
            Action::SetColorFilter(i) => {
                return self.change(action, out, |s| s.set_color_filter(i))
            }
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
            Action::ChangeFolder => {} // o seletor já está aberto
        }
        out
    }

    /// Troca a pasta dos vídeos (ver [`AppState::open_folder`]).
    pub(super) fn open_folder(&mut self, dir: PathBuf) -> Vec<Effect> {
        let mut out = self.open_folder_inner(dir);
        self.settle(&mut out);
        out
    }

    fn open_folder_inner(&mut self, dir: PathBuf) -> Vec<Effect> {
        let mut out = Vec::new();
        if let Err(e) = self.state.open_folder(dir.clone()) {
            out.push(Effect::Toast(e));
            return out;
        }
        self.folder_read(&mut out);
        out.push(Effect::RestartWatch);
        let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
        let (_, total) = self.state.position();
        out.push(Effect::Toast(format!("Pasta: {} ({} vídeos)", name, total)));
        out.push(Effect::RememberFolder(dir));
        out
    }

    /// Lê de novo a pasta aberta (depois de gravar ou apagar vídeos), com os
    /// mesmos filtros, no primeiro de `prefer` que passar por eles (ver
    /// [`AppState::reopen`]).
    fn reload_folder(&mut self, prefer: &[&str], out: &mut Vec<Effect>) {
        match self.state.reopen(prefer) {
            Ok(()) => self.folder_read(out),
            Err(e) => out.push(Effect::Toast(e)),
        }
    }

    /// A pasta foi lida de novo (outra, ou a mesma depois de gravar ou
    /// apagar): o vídeo abre de novo, a janela de apagar e a galeria refazem
    /// o que leram dela, e vê se há o que analisar.
    fn folder_read(&mut self, out: &mut Vec<Effect>) {
        self.panels.purge_plan = None;
        self.panels.prompt = false;
        self.analysis_check = true;
        out.push(Effect::FolderRead);
        out.push(Effect::ReloadVideo);
    }

    /// Ao abrir a pasta ou quando a lista de vídeos muda: se há vídeos sem
    /// análise, analisa ou pergunta, conforme as configurações. `analyzing`:
    /// uma análise já está rodando (a checagem espera ela terminar).
    pub(super) fn check_analysis(&mut self, analyzing: bool) -> Option<Effect> {
        if !self.analysis_check || analyzing {
            return None;
        }
        self.analysis_check = false;
        if self.state.unanalyzed_count() == 0 {
            return None;
        }
        match self.settings.analise_automatica {
            crate::settings::AutoAnalysis::Sempre => return self.start_analysis(false, analyzing),
            crate::settings::AutoAnalysis::Perguntar => self.panels.prompt = true,
            crate::settings::AutoAnalysis::Manual => {}
        }
        None
    }

    /// O que terminou em segundo plano (veja `Work::poll`).
    pub(super) fn done(&mut self, done: Done) -> Vec<Effect> {
        let mut out = Vec::new();
        self.finish(done, &mut out);
        self.settle(&mut out);
        out
    }

    fn finish(&mut self, done: Done, out: &mut Vec<Effect>) {
        match done {
            Done::Analysis { here, result } => self.analysis_done(here, result, out),
            Done::Changed {
                names,
                added,
                removed,
            } => {
                // Vídeos copiados ou apagados por fora: a lista nova (e a
                // galeria), e se há o que analisar
                self.state.set_videos(names);
                self.panels.purge_plan = None;
                self.analysis_check = true;
                out.push(Effect::FolderRead);
                let mut parts = Vec::new();
                if added > 0 {
                    parts.push(format!("{added} vídeo(s) novo(s)"));
                }
                if removed > 0 {
                    parts.push(format!("{removed} vídeo(s) a menos"));
                }
                if !parts.is_empty() {
                    out.push(Effect::Toast(format!(
                        "Pasta atualizada: {}",
                        parts.join(", ")
                    )));
                }
                out.push(Effect::RepaintAll);
            }
            Done::Copy(copied) => self.copy_done(copied, out),
            Done::Purge(purged) => self.purge_done(purged, out),
        }
    }

    /// Terminada a análise de cores. Se a pasta foi trocada no meio, a
    /// análise já está gravada na pasta antiga e é carregada quando ela for
    /// aberta de novo.
    fn analysis_done(&mut self, here: bool, result: AnalysisResult, out: &mut Vec<Effect>) {
        match result {
            Ok(_) if !here => {}
            Ok((analysis, failed)) => {
                self.state.set_analysis(analysis);
                let groups = self.state.color_groups().len();
                let cuts = self
                    .state
                    .video_names()
                    .iter()
                    .filter(|n| self.state.loop_cut(n).is_cut())
                    .count();
                let mut msg = format!("Vídeos analisados: {} grupos de cor", groups);
                if cuts > 0 {
                    msg += &format!(", {} com corte no loop", cuts);
                }
                if !failed.is_empty() {
                    msg += &format!(" ({} com erro)", failed.len());
                }
                out.push(Effect::Toast(msg));
                // Quais falharam fica nas configurações, aba Análise de vídeos
                if !failed.is_empty() {
                    let mut lines: Vec<String> = failed
                        .iter()
                        .take(LISTED_FAILURES)
                        .map(|(name, e)| format!("• {}: {}", name, e))
                        .collect();
                    if failed.len() > LISTED_FAILURES {
                        lines.push(format!("… e mais {}", failed.len() - LISTED_FAILURES));
                    }
                    self.analysis_error =
                        Some(format!("Não deu para analisar:\n{}", lines.join("\n")));
                }
            }
            Err(e) => self.analysis_error = Some(e),
        }
        out.push(Effect::RepaintAll);
    }

    /// Terminada a cópia: ela herda as marcações do original, a pasta é
    /// recarregada e a cópia passa a ser o vídeo atual, para ser comparada na
    /// projeção.
    fn copy_done(&mut self, copied: Copied, out: &mut Vec<Effect>) {
        let Copied {
            here,
            kind,
            source,
            output,
            sizes,
            result,
        } = copied;
        if let Err(e) = result {
            let what = match kind {
                Kind::Compress => "comprimir",
                Kind::Mute => "tirar o som de",
            };
            out.push(Effect::Toast(format!("Não deu para {what} {source}: {e}")));
            return;
        }
        let size = |bytes: Option<u64>| bytes.map(size_label).unwrap_or_default();
        let msg = format!("Pronto: {output} ({} → {})", size(sizes.0), size(sizes.1));
        // Pasta trocada no meio: a cópia fica lá, sem as marcações
        if !here {
            out.push(Effect::Toast(msg));
            return;
        }
        let saved = self.state.copy_mark(&source, &output);
        // A cópia pode estar escondida pelo filtro de cor (ainda sem
        // análise): aí fica no original
        self.reload_folder(&[&output, &source], out);
        out.push(Effect::Toast(match saved {
            Ok(()) => msg,
            Err(e) => format!("{msg}; marcações não copiadas: {e}"),
        }));
    }

    /// Os excluídos foram para a lixeira: tira as marcações deles e
    /// recarrega a pasta no mesmo vídeo.
    fn purge_done(&mut self, purged: Purged, out: &mut Vec<Effect>) {
        let Purged {
            here,
            dir,
            plan,
            current,
            failures,
        } = purged;
        // Aqui, e não na thread: as marcações feitas enquanto ela rodava
        // também valem
        let forgotten = self.state.forget_marks(&dir, &plan.gone(&failures));
        let msg = match (forgotten, failures.first()) {
            (Err(e), _) => e,
            (Ok(()), None) => format!("{} vídeo(s) foram para a lixeira", plan.to_delete.len()),
            (Ok(()), Some((name, e))) => format!(
                "{} vídeo(s) foram para a lixeira; {} falharam (ex.: {}: {})",
                plan.to_delete.len() - failures.len(),
                failures.len(),
                name,
                e
            ),
        };
        // Pasta trocada no meio: ela é recarregada quando for aberta de
        // novo. O vídeo foi parado: abre de novo, mesmo se a pasta não
        // recarregar
        if here {
            let current: Vec<&str> = current.iter().map(String::as_str).collect();
            self.reload_folder(&current, out);
        }
        if !out.contains(&Effect::ReloadVideo) {
            out.push(Effect::ReloadVideo);
        }
        out.push(Effect::Toast(msg));
    }

    /// Abre, troca ou fecha o menu de teclas (aparece em todas as janelas).
    fn set_menu(&mut self, menu: view::Menu, out: &mut Vec<Effect>) {
        self.panels.menu = menu;
        out.push(Effect::RepaintAll);
    }

    /// Aviso rápido depois de uma ação do estado (estilo, tamanho, grade,
    /// filtros...).
    /// Uma ação do vídeo atual, das marcações ou da exibição: `f` muda o
    /// `AppState`, a tela redesenha e, conforme a ação, um aviso, gravar a
    /// grade ou refazer o plano da janela de apagar.
    fn change(
        &mut self,
        action: Action,
        mut out: Vec<Effect>,
        f: impl FnOnce(&mut AppState),
    ) -> Vec<Effect> {
        f(&mut self.state);
        out.push(Effect::Repaint);
        match action {
            // As marcações mudaram
            Action::ToggleStatus(_) | Action::ToggleTag(_) | Action::ToggleTagNamed(_) => {
                self.panels.purge_plan = None
            }
            // A próxima vez a galeria abre nesta grade
            Action::GridZoom(_) if self.settings.galeria != self.state.grid() => {
                self.settings.galeria = self.state.grid();
                out.push(Effect::SaveSettings);
            }
            _ => {}
        }
        self.toast_after(action, &mut out);
        out
    }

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
            analysis_check: false,
            analysis_error: None,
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
        let out = s.handle(
            Action::SetRatingFilter(RatingFilter::Selected),
            &Env::default(),
        );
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

    #[test]
    fn copia_pronta_herda_as_marcacoes_e_vira_o_video_atual() {
        let mut s = session(&["a.mp4", "a_compressed.mp4", "b.mp4"]);
        let env = Env::default();
        s.handle(
            Action::ToggleStatus(crate::curation::Status::Selecionado),
            &env,
        );
        let copied = Copied {
            here: true,
            kind: Kind::Compress,
            source: "a.mp4".into(),
            output: "a_compressed.mp4".into(),
            sizes: (Some(10 << 20), Some(2 << 20)),
            result: Ok(()),
        };
        let out = s.done(Done::Copy(copied));
        assert_eq!(s.state.current_name(), Some("a_compressed.mp4"));
        assert!(s.state.current_mark().status.is_some());
        assert!(out.contains(&Effect::FolderRead) && out.contains(&Effect::ReloadVideo));
        assert_eq!(toasts(&out), ["Pronto: a_compressed.mp4 (10 MB → 2 MB)"]);
    }

    #[test]
    fn lixeira_de_outra_pasta_nao_recarrega_esta() {
        let mut s = session(&["a.mp4", "b.mp4"]);
        let purged = Purged {
            here: false,
            dir: "outra".into(),
            plan: PurgePlan {
                to_delete: vec![("x.mp4".into(), 1), ("y.mp4".into(), 1)],
                orphans: Vec::new(),
            },
            current: None,
            failures: vec![("y.mp4".into(), "em uso".into())],
        };
        let out = s.done(Done::Purge(purged));
        assert!(!out.contains(&Effect::FolderRead));
        assert!(out.contains(&Effect::ReloadVideo)); // o vídeo foi parado
        assert_eq!(
            toasts(&out),
            ["1 vídeo(s) foram para a lixeira; 1 falharam (ex.: y.mp4: em uso)"]
        );
    }

    #[test]
    fn analise_com_falhas_vai_para_as_configuracoes() {
        let mut s = session(&["a.mp4"]);
        let failed: Vec<(String, String)> = (0..7)
            .map(|i| (format!("v{i}.mp4"), "ilegível".into()))
            .collect();
        let out = s.done(Done::Analysis {
            here: true,
            result: Ok((Default::default(), failed)),
        });
        assert_eq!(
            toasts(&out),
            ["Vídeos analisados: 0 grupos de cor (7 com erro)"]
        );
        let error = s.analysis_error.as_deref().unwrap();
        assert!(error.contains("• v4.mp4") && !error.contains("v5.mp4"));
        assert!(error.ends_with("… e mais 2"));
    }

    #[test]
    fn pasta_mudada_por_fora_avisa_e_pede_a_analise() {
        let mut s = session(&["a.mp4"]);
        s.settings.analise_automatica = crate::settings::AutoAnalysis::Sempre;
        let out = s.done(Done::Changed {
            names: vec!["a.mp4".into(), "b.mp4".into()],
            added: 1,
            removed: 0,
        });
        assert_eq!(toasts(&out), ["Pasta atualizada: 1 vídeo(s) novo(s)"]);
        assert_eq!(s.check_analysis(true), None); // espera a que está rodando
        assert_eq!(s.check_analysis(false), Some(Effect::StartAnalysis(false)));
        assert_eq!(s.check_analysis(false), None); // uma vez só
    }

    #[test]
    /// O rascunho da letra só vai para a tela com Ctrl+S; fechar de outro
    /// jeito descarta, avisando se havia alteração.
    fn rascunho_da_letra() {
        let mut s = session(&["a.mp4"]);
        let env = Env::default();
        s.handle(Action::ToggleTextPanel, &env);
        *s.panels.text_draft.as_mut().unwrap() = "Aleluia".into();
        let out = s.window(WindowEvent::SaveText, &env);
        assert_eq!(toasts(&out), ["Letra salva"]);
        assert_eq!(s.state.style().text, "Aleluia");
        assert_eq!(s.panels.top(), None);

        // Sem mudar nada: fecha calado
        s.handle(Action::ToggleTextPanel, &env);
        assert!(toasts(&s.window(WindowEvent::Closed, &env)).is_empty());
        // Mudou e fechou com Esc
        s.handle(Action::ToggleTextPanel, &env);
        *s.panels.text_draft.as_mut().unwrap() = "Glória".into();
        let out = s.handle(Action::Escape, &env);
        assert_eq!(toasts(&out), ["Alteração da letra descartada"]);
        assert_eq!(s.state.style().text, "Aleluia");
        assert_eq!(s.panels.text_draft, None);
    }

    #[test]
    /// As configurações mudadas vão para o mpv e são gravadas.
    fn configuracoes_vao_para_o_mpv() {
        let mut s = session(&["a.mp4"]);
        let settings = Settings {
            simular_tela: true,
            ..Settings::default()
        };
        let out = s.window(WindowEvent::Settings(settings.clone()), &Env::default());
        assert_eq!(
            out,
            [
                Effect::PlayerSettings,
                Effect::SaveSettings,
                Effect::RepaintAll
            ]
        );
        assert!(s.settings.simular_tela);
    }

    #[test]
    /// Analisar (nas configurações ou na pergunta) fecha a pergunta e limpa
    /// o erro de antes; com a análise rodando, ou sem pasta, nada.
    fn analisar_pela_janela() {
        let mut s = session(&["a.mp4"]);
        s.panels.prompt = true;
        s.analysis_error = Some("falhou".into());
        let running = Env {
            analyzing: true,
            ..Env::default()
        };
        let analyze = WindowEvent::Analyze { from_scratch: true };
        assert!(s.window(analyze.clone(), &running).is_empty());
        assert!(s.panels.prompt);
        assert_eq!(
            s.window(analyze, &Env::default()),
            [Effect::StartAnalysis(true)]
        );
        assert!(!s.panels.prompt && s.analysis_error.is_none());

        s.panels.prompt = true;
        s.window(WindowEvent::DeclinePrompt, &Env::default());
        assert!(!s.panels.prompt);
    }

    #[test]
    /// A janela de apagar tem o plano ao abrir, e em dia depois de cada
    /// marcação.
    fn plano_da_limpeza_em_dia() {
        let mut s = session(&["a.mp4", "b.mp4"]);
        let env = Env::default();
        s.handle(Action::TogglePurgePanel, &env);
        assert!(s.panels.purge_plan.as_ref().unwrap().is_empty());
        s.handle(Action::ToggleStatus(crate::curation::Status::Excluir), &env);
        let plan = s.panels.purge_plan.as_ref().unwrap();
        assert_eq!(plan.to_delete, [("a.mp4".to_string(), 1_000_000)]);
        s.handle(Action::TogglePurgePanel, &env);
        assert_eq!(s.panels.purge_plan, None);
    }
}
