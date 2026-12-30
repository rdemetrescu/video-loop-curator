//! Integração com o eframe: janela principal, player e janelas de projeção.
//!
//! O vídeo é conduzido por uma única janela (a "condutora"): ela recebe os
//! avisos de quadro novo do mpv e renderiza o quadro na textura compartilhada.
//! Sem projeção é a janela principal; projetando é a (primeira) janela de
//! projeção, que fica sempre visível em tela cheia. Assim a projeção não depende
//! da janela principal, que o eframe deixa de redesenhar quando ela fica coberta
//! (e que, redesenhada junto, dividiria o vsync com a projeção). Durante a
//! projeção a janela principal vira uma prévia redesenhada ~10x por segundo.

mod current;
mod gallery;
mod panels;
mod projection;
mod session;
mod slides;
mod work;

use current::{Current, SeamStart};
use gallery::GalleryRuntime;
use panels::Panels;
use projection::{projection_id, Projection};
use session::{Effect, Env, Session};
use slides::Slides;
use work::{Copied, Done, Purged, Work};

use crate::fonts::LazyCatalog;
use crate::monitors;
use crate::player::Player;
use crate::state::{Action, AppState, DisplayMode};
use crate::style::FontChoice;
use crate::video_info::{size_label, VideoInfo};
use crate::view::{self, Scene, Win};
use eframe::egui;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Intervalo de redesenho da janela principal enquanto projeta.
const PREVIEW_INTERVAL: Duration = Duration::from_millis(100);

/// Tempo que os avisos rápidos (estilo, tamanho, slide…) ficam na tela.
const TOAST_DURATION: Duration = Duration::from_millis(1500);

/// Quantos vídeos que a análise não conseguiu ler aparecem nas
/// configurações (o resto vira "… e mais N").
const LISTED_FAILURES: usize = 5;

/// Estado do app compartilhado entre a janela principal e as de projeção.
struct Core {
    /// O estado que as ações mudam (ver [`Session::handle`]).
    session: Session,
    player: Option<Player>,
    player_error: Option<String>,
    /// O vídeo aberto no mpv, o que a tela mostra na troca e o modo emenda.
    current: Current,
    /// Janela condutora (também lida pela thread do mpv).
    driver: Arc<Mutex<egui::ViewportId>>,
    gallery: GalleryRuntime,
    /// Fontes do sistema, procuradas na primeira vez que a janela abre.
    catalog: Option<LazyCatalog>,
    /// Fonte já carregada no egui (para recarregar só quando muda).
    applied_font: Option<FontChoice>,
    font_error: Option<String>,
    /// Aviso rápido na janela principal e quando apareceu.
    toast: Option<(String, Instant)>,
    /// O aviso atual fica até a próxima tecla, clique ou rolagem (ver
    /// [`Core::toast_until_interaction`]), em vez de sumir sozinho.
    toast_sticky: bool,
    /// Análise, cópias, lixeira e a vigia da pasta, em segundo plano.
    work: Work,
    /// O último erro da análise dos vídeos.
    analysis_error: Option<String>,
    /// Ver se há vídeos sem análise (ao abrir a pasta ou quando a lista
    /// muda) e, conforme as configurações, analisar ou perguntar.
    analysis_check: bool,
    /// Janela de escolher pasta aberta (Ctrl+O): a resposta chega por aqui.
    folder_pick: Option<mpsc::Receiver<Option<PathBuf>>>,
    /// Shift segurado na janela com o foco (e qual é ela): todas as janelas
    /// espiam as informações juntas, não só a que recebe o teclado.
    peek: Option<egui::ViewportId>,
    /// Espiar sempre, como se o Shift estivesse segurado
    /// (`VIDEO_CURATOR_PEEK=1`): para tirar capturas de tela.
    always_peek: bool,
    /// Tamanho do arquivo do vídeo atual (lido uma vez por vídeo).
    file_size: Option<(PathBuf, Option<u64>)>,
    /// Os últimos dados mostrados do vídeo tocando: na troca, continuam até
    /// o mpv ter os do novo, e aí mudam todos juntos (sem piscar nem misturar
    /// os dois vídeos).
    shown_info: Option<VideoInfo>,
}

/// O `Core` guarda recursos OpenGL e do mpv que não são `Send`. As closures das
/// janelas deferred precisam ser `Send + Sync`, mas o eframe (nativo) executa a
/// janela principal e todas as deferred na thread principal do event loop, que
/// é a única que acessa o `Core`.
struct CoreCell(Mutex<Core>);

// SAFETY: ver o comentário de `CoreCell`: só é acessado da thread principal.
unsafe impl Send for CoreCell {}
// SAFETY: idem.
unsafe impl Sync for CoreCell {}

impl CoreCell {
    fn lock(&self) -> MutexGuard<'_, Core> {
        self.0.lock().unwrap()
    }
}

impl Core {
    /// Projetando: a primeira janela de projeção; senão a principal.
    fn driver_id(&self) -> egui::ViewportId {
        self.session
            .projection
            .ids()
            .first()
            .copied()
            .unwrap_or(egui::ViewportId::ROOT)
    }

    /// Aplica uma ação (ver [`Session::handle`]) e depois o que ela pede.
    fn handle(&mut self, ctx: &egui::Context, action: Action) {
        let env = Env {
            in_seam: self.current.in_seam(),
            copying: self.work.copying(),
            picking_folder: self.folder_pick.is_some(),
            has_catalog: self.catalog.is_some(),
            selects_many: matches!(action, Action::RevealFiltered) && crate::reveal::selects_many(),
        };
        let effects = self.session.handle(action, &env);
        self.apply(ctx, effects);
    }

    /// Faz o que a sessão pediu.
    fn apply(&mut self, ctx: &egui::Context, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Toast(text) => self.toast(ctx, text),
                Effect::StickyToast(text) => self.toast_until_interaction(ctx, text),
                Effect::Repaint => ctx.request_repaint(),
                Effect::RepaintAll => self.repaint_all(ctx),
                Effect::SaveSettings => self.save_settings(ctx),
                Effect::Reveal(paths) => crate::reveal::reveal(paths),
                Effect::PickFolder(start) => {
                    let (tx, rx) = mpsc::channel();
                    let ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::folder::pick(start.as_deref()));
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    });
                    self.folder_pick = Some(rx);
                }
                Effect::StartCopy(kind, name) => {
                    self.work
                        .start_copy(kind, self.session.state.video_dir(), &name);
                }
                Effect::StartPurge(plan) => self.start_purge(plan),
                Effect::PlaySeam => self.play_seam(ctx),
                Effect::StopSeam => self.current.stop_seam(),
                Effect::LoadFontCatalog => self.catalog = Some(LazyCatalog::start(ctx)),
            }
        }
    }

    /// Onde as teclas valem agora (ver [`Panels::keys`]).
    fn keys(&self) -> view::Keys {
        let behind = if self.session.state.in_gallery() {
            view::Place::Gallery
        } else {
            view::Place::Video
        };
        self.session.panels.keys(behind)
    }

    /// Janela hospedeira das janelas (fonte, texto, filtros, monitores,
    /// apagar): a principal ou, se ela está minimizada sob a projeção em tela
    /// cheia, a projeção condutora. As outras projeções mostram cópias (ver
    /// `panels_role`); só a hospedeira consome os passos das setas.
    fn panels_host(&self) -> egui::ViewportId {
        if self.session.projection.root_minimized {
            self.driver_id()
        } else {
            egui::ViewportId::ROOT
        }
    }

    /// As janelas aparecem nesta janela? `Some(true)` na hospedeira, que
    /// recebe os passos das setas e o foco do texto; `Some(false)` nas outras
    /// projeções em tela cheia, que mostram uma cópia. A projeção serve para
    /// ver o vídeo na tela de verdade (não para o culto), então as janelas
    /// aparecem em todos os projetores, para quem estiver olhando para eles.
    fn panels_role(&self, id: egui::ViewportId) -> Option<bool> {
        if id == self.panels_host() {
            Some(true)
        } else if self.session.projection.ids().contains(&id) {
            Some(false)
        } else {
            None
        }
    }

    /// O que todas as janelas (principal e projeções) desenham igual: o vídeo
    /// ou a galeria, a barra, as janelas sobre o vídeo (na hospedeira e
    /// cópias nas projeções) e o aviso rápido. Aplica
    /// os cliques. `show_errors`: mostrar na barra os erros do player, da
    /// projeção e da fonte (só na principal).
    fn draw_screen(&mut self, ui: &mut egui::Ui, scene: &view::Scene, show_errors: bool) {
        let ctx = ui.ctx().clone();
        // Na troca de vídeo, a tela toda continua no anterior até o novo abrir
        let held = self.held_index(&ctx).map(|i| self.session.state.showing(i));
        if self.session.panels.identify {
            // Cada janela identifica a própria tela (também a principal
            // durante a projeção) e compara o vídeo com ela
            let mut info = self.video_info(false);
            let (title, screen) = self.session.projection.identify(&ctx);
            let sim = self.session.settings.simulated();
            info.simulated = sim;
            // Com a tela simulada, mostra ela (em amarelo), e o título diz qual
            // é o monitor de verdade
            info.screen = sim.or(screen);
            let title = match (sim, screen) {
                (Some(_), Some((w, h))) => format!("Tela simulada · {title} é {w}×{h}"),
                (Some(_), None) => format!("Tela simulada · {title}"),
                (None, _) => title,
            };
            let file = view::identify_file(held.as_ref().unwrap_or(&self.session.state));
            let file = file.as_ref().map(|(c, n)| (c.as_str(), n.as_str()));
            // Na projeção, dentro do retângulo da tela simulada, como o resto,
            // com o tamanho dele na tela, em pixels: o da tela simulada só no
            // tamanho real (r); ampliada, o de verdade (os selos do vídeo
            // continuam comparando com a simulada)
            let frame = self.simulated_frame(&ctx, ui.max_rect());
            let title = match frame {
                Some((rect, s)) => {
                    let px = rect.size() * ctx.pixels_per_point();
                    let shown = (px.x.round() as i32, px.y.round() as i32);
                    info.screen = Some(shown);
                    if shown == s {
                        title
                    } else {
                        format!("{title} · ampliada de {}×{}", s.0, s.1)
                    }
                }
                None => title,
            };
            in_frame(ui, frame.map(|(rect, _)| rect), |ui| {
                view::draw_identify(ui, &title, &info, sim.is_some(), file)
            });
            return;
        }
        let gallery = self
            .gallery
            .view(&self.session.state, self.session.settings.alerta_bitrate);
        let mut info = self.video_info(gallery.is_some());
        info.screen = self.session.projection.screen_for(&ctx);
        info.simulated = self.session.settings.simulated();
        info.simulated_exact = self
            .session
            .projection
            .active
            .then_some(self.session.simulated_exact);
        let playback_error = self.player.as_ref().and_then(|p| p.last_error());
        let extra_error = if show_errors {
            self.player_error
                .as_deref()
                .or(playback_error.as_deref())
                .or(self.session.projection.error.as_deref())
                .or(self.font_error.as_deref())
        } else {
            None
        };
        let peek = self.always_peek || self.peek.is_some();
        // Na projeção com a tela simulada, tudo (vídeo, letra, barra) cabe
        // num retângulo da tela simulada, com preto em volta: como ficaria
        // na tela do culto
        let frame = self.simulated_frame(&ctx, ui.max_rect());
        if let Some((_, sim)) = frame {
            info.screen = Some(sim);
        }
        let mut clicked = in_frame(ui, frame.map(|(rect, _)| rect), |ui| {
            view::draw_main(
                ui,
                held.as_ref().unwrap_or(&self.session.state),
                scene,
                gallery.as_ref(),
                peek,
                &info,
                extra_error,
            )
        });
        if let Some(primary) = self.panels_role(ctx.viewport_id()) {
            clicked.extend(self.draw_panels(&ctx, primary));
        }
        if self.session.panels.menu != view::Menu::None {
            view::draw_menu(
                &ctx,
                &self.session.panels.menu,
                self.session.slides.timer,
                self.session.state.style().slide_interval_secs,
            );
        }
        if let Some((text, since)) = &self.toast {
            if self.toast_sticky || since.elapsed() < TOAST_DURATION {
                view::draw_toast(&ctx, text);
            }
        }
        if show_errors {
            let status = self.work.status();
            if !status.is_empty() {
                view::draw_status(&ctx, &status.join("\n"));
            }
        }
        if !clicked.is_empty() {
            for a in clicked {
                self.handle(&ctx, a);
            }
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            ctx.request_repaint();
        }
    }

    /// `from_scratch`: todos os vídeos de novo (botão "Analisar tudo de novo").
    fn start_analysis(&mut self, from_scratch: bool) {
        // Sem pasta, o caminho vazio seria a pasta de onde o app foi aberto
        if self.work.analyzing() || !self.session.state.has_folder() {
            return;
        }
        self.session.panels.prompt = false;
        self.analysis_error = None;
        self.work
            .start_analysis(self.session.state.video_dir(), from_scratch);
    }

    /// Ao abrir a pasta ou quando a lista de vídeos muda: se há vídeos sem
    /// análise, analisa ou pergunta, conforme as configurações.
    fn check_analysis(&mut self) {
        if !self.analysis_check || self.work.analyzing() {
            return;
        }
        self.analysis_check = false;
        if self.session.state.unanalyzed_count() == 0 {
            return;
        }
        match self.session.settings.analise_automatica {
            crate::settings::AutoAnalysis::Sempre => self.start_analysis(false),
            crate::settings::AutoAnalysis::Perguntar => self.session.panels.prompt = true,
            crate::settings::AutoAnalysis::Manual => {}
        }
    }

    /// O que terminou em segundo plano (veja [`Work::poll`]).
    fn poll_work(&mut self, ctx: &egui::Context) {
        let idle = self.player.as_ref().is_none_or(|p| p.idle());
        let done = self.work.poll(
            self.session.state.video_dir(),
            self.session.state.video_names(),
            idle,
        );
        for d in done {
            match d {
                Done::Analysis { here, result } => self.analysis_done(ctx, here, result),
                Done::Changed {
                    names,
                    added,
                    removed,
                } => self.folder_changed(ctx, names, added, removed),
                Done::Copy(copied) => self.copy_done(ctx, copied),
                Done::Purge(purged) => self.purge_done(ctx, purged),
            }
        }
    }

    /// Vídeos copiados ou apagados na pasta com o app aberto: atualiza a
    /// lista (e a galeria) e vê se há o que analisar.
    fn folder_changed(
        &mut self,
        ctx: &egui::Context,
        names: Vec<String>,
        added: usize,
        removed: usize,
    ) {
        self.session.state.set_videos(names);
        self.forget_folder_reads();
        let mut parts = Vec::new();
        if added > 0 {
            parts.push(format!("{added} vídeo(s) novo(s)"));
        }
        if removed > 0 {
            parts.push(format!("{removed} vídeo(s) a menos"));
        }
        if !parts.is_empty() {
            self.toast(ctx, format!("Pasta atualizada: {}", parts.join(", ")));
        }
        self.repaint_all(ctx);
    }

    /// Terminada a análise de cores. Se a pasta foi trocada no meio, a
    /// análise já está gravada na pasta antiga e é carregada quando ela for
    /// aberta de novo.
    fn analysis_done(
        &mut self,
        ctx: &egui::Context,
        here: bool,
        result: crate::analysis::AnalysisResult,
    ) {
        match result {
            Ok(_) if !here => {}
            Ok((analysis, failed)) => {
                self.session.state.set_analysis(analysis);
                let groups = self.session.state.color_groups().len();
                let cuts = self
                    .session
                    .state
                    .video_names()
                    .iter()
                    .filter(|n| self.session.state.loop_cut(n).is_cut())
                    .count();
                let mut msg = format!("Vídeos analisados: {} grupos de cor", groups);
                if cuts > 0 {
                    msg += &format!(", {} com corte no loop", cuts);
                }
                if !failed.is_empty() {
                    msg += &format!(" ({} com erro)", failed.len());
                }
                self.toast(ctx, msg);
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
        self.repaint_all(ctx);
    }

    /// Terminada a cópia: ela herda as marcações do original, a pasta é
    /// recarregada e a cópia passa a ser o vídeo atual, para ser comparada na
    /// projeção.
    fn copy_done(&mut self, ctx: &egui::Context, copied: Copied) {
        let Copied {
            here,
            kind,
            dir,
            source,
            output,
            result,
        } = copied;
        let (source, output) = (source.as_str(), output.as_str());
        if let Err(e) = result {
            let what = match kind {
                crate::compress::Kind::Compress => "comprimir",
                crate::compress::Kind::Mute => "tirar o som de",
            };
            self.toast(ctx, format!("Não deu para {what} {source}: {e}"));
            return;
        }
        let size = |name: &str| {
            std::fs::metadata(dir.join(name))
                .map(|m| size_label(m.len()))
                .unwrap_or_default()
        };
        let msg = format!("Pronto: {output} ({} → {})", size(source), size(output));
        // Pasta trocada no meio: a cópia fica lá, sem as marcações
        if !here {
            self.toast(ctx, msg);
            return;
        }
        let saved = self.session.state.copy_mark(source, output);
        // A cópia pode estar escondida pelo filtro de cor (ainda sem
        // análise): aí fica no original
        self.reload_folder(ctx, &[output, source]);
        match saved {
            Ok(()) => self.toast(ctx, msg),
            Err(e) => self.toast(ctx, format!("{msg}; marcações não copiadas: {e}")),
        }
    }

    /// Shift+X confirmado: para o vídeo e os quadrinhos, que seguram os
    /// arquivos abertos; a lixeira começa quando o mpv fechar (veja
    /// [`Work::poll`]).
    fn start_purge(&mut self, plan: crate::curation::PurgePlan) {
        if self.work.purging() {
            return;
        }
        if let Some(player) = self.player.as_mut() {
            player.stop();
        }
        self.gallery.release();
        let current = self.session.state.current_name().map(str::to_string);
        self.work
            .start_purge(self.session.state.video_dir(), plan, current);
    }

    /// Os excluídos foram para a lixeira: tira as marcações deles e
    /// recarrega a pasta no mesmo vídeo.
    fn purge_done(&mut self, ctx: &egui::Context, purged: Purged) {
        let Purged {
            here,
            dir,
            plan,
            current,
            failures,
        } = purged;
        // Aqui, e não na thread: as marcações feitas enquanto ela rodava
        // também valem
        let forgotten = self.session.state.forget_marks(&dir, &plan.gone(&failures));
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
        // O vídeo foi parado: abre de novo, mesmo se a pasta não recarregar
        self.current.reload();
        // Pasta trocada no meio: ela é recarregada quando for aberta de novo
        if here {
            let current: Vec<&str> = current.iter().map(String::as_str).collect();
            self.reload_folder(ctx, &current);
        }
        self.toast(ctx, msg);
    }

    /// Lê de novo a pasta aberta (depois de gravar ou apagar vídeos), com os
    /// mesmos filtros, no primeiro de `prefer` que passar por eles (ver
    /// [`AppState::reopen`]).
    fn reload_folder(&mut self, ctx: &egui::Context, prefer: &[&str]) {
        if let Err(e) = self.session.state.reopen(prefer) {
            self.toast(ctx, e);
            return;
        }
        self.forget_folder_reads();
        self.current.reload();
        self.session.panels.prompt = false;
    }

    /// A pasta foi lida de novo (outra, a mesma depois de gravar ou apagar,
    /// ou mudada por fora): esquece o que foi lido dela para a galeria e para
    /// a janela de apagar, e vê se há o que analisar.
    fn forget_folder_reads(&mut self) {
        self.gallery.forget();
        self.session.panels.purge_plan = None;
        self.analysis_check = true;
    }

    /// Desenha as janelas abertas e devolve as ações clicadas nelas.
    /// `primary`: a janela hospedeira, que consome os passos das setas, o foco
    /// do texto e a rolagem da lista de fontes. As cópias só acompanham.
    fn draw_panels(&mut self, ctx: &egui::Context, primary: bool) -> Vec<Action> {
        let mut clicked = Vec::new();
        if primary {
            view::pass_close_button(ctx);
        }
        // Fica falso se a janela aberta for fechada neste quadro
        let mut open = true;
        if self.session.panels.is_open(Win::Monitors) {
            let simulated = view::SimulatedScreen {
                on: self.session.settings.simular_tela,
                size: self.session.settings.resolucao_simulada,
                exact: self.session.simulated_exact,
            };
            clicked.extend(view::draw_monitor_panel(
                ctx,
                &mut open,
                &self.session.projection.monitors,
                self.session.projection.monitor_error.as_deref(),
                &self.session.projection.selected,
                self.session.projection.active,
                simulated,
            ));
        }
        if self.session.panels.is_open(Win::Text) {
            let (_, index, total) = self.session.slides.current(ctx, self.session.state.style());
            let draft = self
                .session
                .panels
                .text_draft
                .get_or_insert_with(|| self.session.state.style().text.clone());
            let event = view::draw_text_panel(
                ctx,
                &mut open,
                draft,
                primary && std::mem::take(&mut self.session.panels.focus_text),
                (index, total),
                primary,
            );
            match event {
                Some(view::TextPanelEvent::Save) => {
                    let mut style = self.session.state.style().clone();
                    style.text = draft.clone();
                    self.session.state.set_style(style);
                    open = false;
                    self.session.panels.text_draft = None;
                    self.toast(ctx, "Letra salva".to_string());
                    self.repaint_all(ctx);
                }
                Some(view::TextPanelEvent::Discard) => open = false,
                None => {}
            }
        }
        if self.session.panels.is_open(Win::Fonts) {
            let catalog = self.catalog.as_ref().and_then(|c| c.get());
            let scroll = if primary {
                let scroll = self.session.panels.font_scroll && catalog.is_some();
                if scroll {
                    self.session.panels.font_scroll = false;
                }
                scroll
            } else {
                // A cópia rola a lista quando a fonte muda (ou ao aparecer)
                let seen = egui::Id::unique(("fonte_vista", ctx.viewport_id()));
                let font = self
                    .session
                    .state
                    .style()
                    .font
                    .as_ref()
                    .map(|f| f.family.clone());
                let changed = ctx.data_mut(|d| {
                    let last = d.get_temp::<Option<String>>(seen);
                    d.insert_temp(seen, font.clone());
                    last != Some(font)
                });
                changed && catalog.is_some()
            };
            let changed = view::draw_font_panel(
                ctx,
                &mut open,
                catalog,
                &mut self.session.panels.font_ui,
                self.session.state.style(),
                scroll,
            );
            if let Some(style) = changed {
                self.session.state.set_style(style);
                self.repaint_all(ctx);
            }
        }
        if self.session.panels.is_open(Win::Filters) {
            let analyzing = self.work.analysis_progress();
            let event = view::draw_filter_panel(ctx, &mut open, &self.session.state, analyzing);
            clicked.extend(event);
        }
        if self.session.panels.is_open(Win::Purge) {
            let (dir, curation) = (
                self.session.state.video_dir(),
                self.session.state.curation(),
            );
            let plan = self
                .session
                .panels
                .purge_plan
                .get_or_insert_with(|| crate::curation::plan_purge(dir, curation));
            clicked.extend(view::draw_purge_panel(ctx, &mut open, plan));
        }
        if self.session.panels.is_open(Win::Settings) {
            let status = view::AnalysisStatus {
                running: self.work.analysis_progress(),
                pending: self.session.state.unanalyzed_count(),
                total: self.session.state.video_names().len(),
                error: self.analysis_error.as_deref(),
            };
            let event = view::draw_settings_panel(
                ctx,
                &mut open,
                &mut self.session.panels.settings_tab,
                &self.session.settings,
                &status,
            );
            match event {
                Some(view::SettingsEvent::Changed(settings)) => {
                    if let Some(player) = self.player.as_mut() {
                        player.set_decoding(settings.decodificacao);
                        player.set_smooth(settings.suavizacao);
                    }
                    self.session.settings = settings;
                    self.save_settings(ctx);
                    self.repaint_all(ctx);
                }
                Some(view::SettingsEvent::AnalyzeNow) => self.start_analysis(false),
                Some(view::SettingsEvent::AnalyzeAll) => self.start_analysis(true),
                None => {}
            }
        }
        if !open {
            self.session.panels.open = None;
            self.sync_text_draft(ctx);
        }
        if self.session.panels.prompt {
            match view::draw_analysis_prompt(ctx, self.session.state.unanalyzed_count()) {
                Some(true) => {
                    self.session.panels.prompt = false;
                    self.start_analysis(false);
                }
                Some(false) => self.session.panels.prompt = false,
                None => {}
            }
        }
        // Por último, para ficar por cima da janela que estiver aberta
        if self.session.panels.help {
            view::draw_help_panel(ctx, &mut self.session.panels.help);
        }
        if primary {
            view::focus_clicked_control(ctx);
            view::skip_close_button(ctx);
            view::draw_focus_ring(ctx);
        }
        clicked
    }

    /// Recebe a pasta escolhida na janela do sistema, se já houver resposta.
    fn poll_folder_pick(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.folder_pick else {
            return;
        };
        match rx.try_recv() {
            Ok(Some(dir)) => {
                self.folder_pick = None;
                self.open_folder(ctx, dir);
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.folder_pick = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Troca a pasta dos vídeos (ver [`AppState::open_folder`]).
    fn open_folder(&mut self, ctx: &egui::Context, dir: PathBuf) {
        if let Err(e) = self.session.state.open_folder(dir.clone()) {
            self.toast(ctx, e);
            return;
        }
        self.forget_folder_reads();
        self.current.reload();
        self.work.restart_watch();
        self.session.panels.prompt = false;
        crate::folder::remember(&dir);
        let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
        let (_, total) = self.session.state.position();
        self.toast(ctx, format!("Pasta: {} ({} vídeos)", name, total));
    }

    /// Carrega no egui a fonte da letra quando ela muda.
    fn sync_fonts(&mut self, ctx: &egui::Context) {
        let font = &self.session.state.style().font;
        if *font != self.applied_font {
            self.font_error = view::setup_fonts(ctx, font.as_ref()).err();
            self.applied_font = font.clone();
        }
    }

    /// Redesenha todas as janelas (a principal e as de projeção).
    fn repaint_all(&self, ctx: &egui::Context) {
        ctx.request_repaint();
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        for p in self.session.projection.ids() {
            ctx.request_repaint_of(p);
        }
    }

    /// Grava as configurações (uma mudança feita por tecla ou nas janelas);
    /// se não der, avisa e segue com elas na memória.
    fn save_settings(&mut self, ctx: &egui::Context) {
        if let Err(e) = crate::settings::save(&self.session.settings) {
            self.toast(ctx, format!("Não deu para gravar as configurações: {e}"));
        }
    }

    /// Na projeção com a tela simulada ligada: o retângulo dela dentro da
    /// janela (`area`) e a resolução simulada. Na janela principal, nenhum: lá
    /// só os selos comparam com ela.
    fn simulated_frame(
        &self,
        ctx: &egui::Context,
        area: egui::Rect,
    ) -> Option<(egui::Rect, (i32, i32))> {
        let sim = self.session.settings.simulated()?;
        if ctx.viewport_id() == egui::ViewportId::ROOT {
            return None;
        }
        let frame = view::simulated_frame(
            area,
            sim,
            ctx.pixels_per_point(),
            self.session.simulated_exact,
        );
        Some((frame, sim))
    }

    /// A janela de texto foi fechada sem Ctrl+S (Esc, X, outra janela
    /// aberta): descarta o rascunho, avisando se havia alteração.
    fn sync_text_draft(&mut self, ctx: &egui::Context) {
        if self.session.panels.is_open(Win::Text) {
            return;
        }
        if let Some(draft) = self.session.panels.text_draft.take() {
            if draft != self.session.state.style().text {
                self.toast(ctx, "Alteração da letra descartada".to_string());
            }
        }
    }

    /// Mostra um aviso rápido na janela principal.
    fn toast(&mut self, ctx: &egui::Context, text: String) {
        self.toast = Some((text, Instant::now()));
        self.toast_sticky = false;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    /// Aviso que fica até a próxima interação com o app (tecla, clique ou
    /// rolagem), para quando outra janela abre por cima (o gerenciador de
    /// arquivos) e o aviso sumiria antes de a pessoa voltar.
    fn toast_until_interaction(&mut self, ctx: &egui::Context, text: String) {
        self.toast(ctx, text);
        self.toast_sticky = true;
    }

    /// Tira o aviso que espera a próxima interação, se ela chegou neste
    /// quadro. Chamado antes de tratar as teclas e os cliques, para que um
    /// aviso novo, criado por essa mesma interação, continue na tela.
    fn dismiss_sticky_toast(&mut self, ctx: &egui::Context) {
        if !self.toast_sticky {
            return;
        }
        let interacted = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::PointerButton { pressed: true, .. }
                        | egui::Event::MouseWheel { .. }
                        | egui::Event::Text(_)
                )
            })
        });
        if interacted {
            self.toast = None;
            self.toast_sticky = false;
        }
    }

    /// Lê o Shift da janela que tem o foco. Só ela recebe o teclado; as outras
    /// usam o que ela leu. Se ela perde o foco, o Shift deixa de valer (não
    /// dá para saber quando ele foi solto).
    fn sync_peek(&mut self, ctx: &egui::Context) {
        let id = ctx.viewport_id();
        let (focused, shift) =
            ctx.input(|i| (i.viewport().focused.unwrap_or(false), i.modifiers.shift));
        let peek = focused && shift && !ctx.text_edit_focused();
        let before = self.peek;
        if peek {
            self.peek = Some(id);
        } else if self.peek == Some(id) || (focused && self.peek.is_some()) {
            self.peek = None;
        }
        if self.peek != before {
            self.repaint_all(ctx);
        }
    }

    /// Na troca de vídeo, o anterior, que a tela continua mostrando até o
    /// mpv abrir o novo (veja [`Current::held`]). None: mostrar o atual.
    fn held_index(&mut self, ctx: &egui::Context) -> Option<usize> {
        let player = self.player.as_ref().map(|p| p as &dyn current::Playback);
        let (i, left) = self
            .current
            .held(player, &self.session.state, Instant::now())?;
        ctx.request_repaint_after(left);
        Some(i)
    }

    /// Dados do vídeo atual para a barra. Na galeria o mpv não está tocando
    /// o selecionado: só o tamanho do arquivo.
    fn video_info(&mut self, in_gallery: bool) -> VideoInfo {
        if let Some(p) = self.player.as_ref().filter(|_| !in_gallery) {
            if !p.measures_fresh() {
                if let Some(info) = self.shown_info {
                    return info;
                }
            }
        }
        let path = self.session.state.current_path();
        if self.file_size.as_ref().map(|(p, _)| p) != path.as_ref() {
            self.file_size = path.map(|p| {
                let bytes = std::fs::metadata(&p).ok().map(|m| m.len());
                (p, bytes)
            });
        }
        let bytes = self.file_size.as_ref().and_then(|(_, b)| *b);
        let loop_cut = self
            .session
            .state
            .current_name()
            .and_then(|n| self.session.state.loop_cut(n).ratio());
        let audio = self
            .session
            .state
            .current_name()
            .and_then(|n| self.session.state.sound(n));
        let player = self.player.as_ref().filter(|_| !in_gallery);
        let probe = match player {
            Some(p) => p.measures(),
            // Na galeria, as medidas do ffprobe
            None => self
                .session
                .state
                .current_name()
                .and_then(|n| self.gallery.probe(n))
                .map(|(_, probe)| probe)
                .unwrap_or_default(),
        };
        // A tela entra depois, conforme a janela
        let info = VideoInfo {
            loop_cut,
            audio,
            ..VideoInfo::measured(probe, bytes, self.session.settings.alerta_bitrate)
        };
        if player.is_some() {
            self.shown_info = Some(info);
        }
        info
    }

    /// Mantém o mpv tocando o vídeo atual na velocidade certa.
    fn sync_player(&mut self) {
        if let Some(player) = self.player.as_mut() {
            let purging = self.work.purging();
            self.current
                .sync(player, &self.session.state, purging, Instant::now());
        }
    }

    /// j: toca a emenda do loop (o fim e o começo do vídeo) e para. Apertado
    /// de novo, toca outra vez.
    fn play_seam(&mut self, ctx: &egui::Context) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
        if self.current.play_seam(player, Instant::now()) == SeamStart::TooShort {
            self.toast(ctx, "Vídeo curto demais para ver a emenda".to_string());
        }
    }

    /// A barra fina embaixo do vídeo (veja [`Current::progress`]).
    fn progress(&self) -> Option<view::Progress> {
        if self.session.state.in_gallery() {
            return None;
        }
        self.current
            .progress(self.player.as_ref()?, self.session.settings.progresso)
    }

    /// Trabalho de cada quadro de uma janela: aplica as ações, mantém o player
    /// em dia e, se esta for a janela condutora, renderiza o quadro do vídeo.
    /// Devolve a cena a desenhar.
    fn tick(
        &mut self,
        ctx: &egui::Context,
        actions: Vec<Action>,
        mut frame: Option<&mut eframe::Frame>,
    ) -> Scene {
        for a in actions {
            self.handle(ctx, a);
        }
        self.sync_text_draft(ctx);
        self.sync_peek(ctx);
        self.poll_folder_pick(ctx);
        self.poll_work(ctx);
        if !self.session.panels.is_open(Win::Fonts) {
            self.session.panels.font_ui.sample = false;
        } else if self.session.panels.font_ui.only_favorites {
            // Comparando as preferidas: todas no mesmo tamanho
            let mut style = self.session.state.style().clone();
            if style.size_favorites_like_current() {
                self.session.state.set_style(style);
                self.repaint_all(ctx);
            }
        }
        self.check_analysis();
        self.sync_fonts(ctx);
        if let Some(player) = self.player.as_mut() {
            self.current.poll_seam(player, Instant::now());
        }
        self.session.slides.suspend(self.current.in_seam());
        self.sync_player();
        let driver = ctx.viewport_id() == self.driver_id();
        self.gallery
            .sync(ctx, &self.session.state, self.work.purging(), driver);

        let driver = self.driver_id();
        *self.driver.lock().unwrap() = driver;
        let is_driver = ctx.viewport_id() == driver;

        if let (Some(player), Some(frame)) = (self.player.as_mut(), frame.as_deref_mut()) {
            player.prepare(frame);
        }
        let video = match self.player.as_mut() {
            Some(player) if is_driver => {
                // A suavização do mpv precisa da frequência da tela que conduz o
                // vídeo (a do projetor, ao projetar). Sem ela, assume 60 Hz.
                let hz = ctx
                    .input(|i| i.viewport().monitor_refresh_rate)
                    .filter(|hz| *hz > 1.0)
                    .unwrap_or(60.0);
                player.set_display_fps(hz as f64);
                player.render(frame)
            }
            Some(player) => player.video(),
            None => None,
        };

        if is_driver {
            // As outras janelas de projeção mostram o quadro recém-desenhado
            for id in self
                .session
                .projection
                .ids()
                .into_iter()
                .filter(|id| *id != driver)
            {
                ctx.request_repaint_of(id);
            }
        }
        let mut scene = Scene::from_state(&self.session.state, video);
        scene.text = self
            .session
            .slides
            .current(ctx, self.session.state.style())
            .0;
        if self.session.panels.is_open(Win::Fonts) && self.session.panels.font_ui.sample {
            scene.text = view::FONT_SAMPLE.to_string();
            scene.show_lyrics = true;
        }
        scene.progress = self.progress();
        scene
    }
}

pub struct CuratorApp {
    core: Arc<CoreCell>,
}

impl CuratorApp {
    pub fn new(cc: &eframe::CreationContext<'_>, state: AppState) -> Self {
        crate::diag::step("janela aberta (OpenGL pronto)");
        let applied_font = state.style().font.clone();
        let font_error = view::setup_fonts(&cc.egui_ctx, applied_font.as_ref()).err();
        view::setup_visuals(&cc.egui_ctx);
        if let Some(e) = &font_error {
            eprintln!("⚠️  {}", e);
        }

        crate::diag::step("fontes da interface prontas");
        let settings = crate::settings::load();
        crate::diag::step("configurações lidas");
        let mut state = state;
        state.set_grid(settings.galeria);
        // Ctrl++ e Ctrl+− são da grade da galeria, não o zoom da interface
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let driver = Arc::new(Mutex::new(egui::ViewportId::ROOT));
        let (player, player_error) = match (cc.gl.clone(), cc.get_proc_address.clone()) {
            (Some(gl), Some(get_proc)) => {
                match Player::new(
                    gl,
                    get_proc,
                    cc.egui_ctx.clone(),
                    driver.clone(),
                    settings.decodificacao,
                    settings.suavizacao,
                ) {
                    Ok(p) => (Some(p), None),
                    Err(e) => (None, Some(e)),
                }
            }
            _ => (None, Some("Contexto OpenGL indisponível".to_string())),
        };
        match &player_error {
            Some(e) => {
                eprintln!("⚠️  {}", e);
                crate::diag::step(&format!("mpv: {}", e));
            }
            None => crate::diag::step("mpv iniciado"),
        }

        let (monitors, monitor_error) = match monitors::list() {
            Ok(m) => (m, None),
            Err(e) => {
                eprintln!("⚠️  {}", e);
                (Vec::new(), Some(e))
            }
        };
        for m in &monitors {
            println!("🖥️  {}", m.describe());
            crate::diag::step(&m.describe());
        }
        let selected = monitors::default_selection(&monitors);

        let core = Core {
            session: Session {
                state,
                settings,
                panels: Panels::default(),
                slides: Slides::new(),
                projection: Projection {
                    monitors,
                    monitor_error,
                    selected,
                    active: false,
                    error: None,
                    root_minimized: false,
                    refits: Default::default(),
                },
                simulated_exact: false,
            },
            player,
            player_error,
            current: Current::new(Instant::now()),
            driver,
            gallery: GalleryRuntime::default(),
            catalog: None,
            applied_font,
            font_error,
            toast: None,
            toast_sticky: false,
            work: Work::new(
                {
                    let ctx = cc.egui_ctx.clone();
                    Arc::new(move || ctx.request_repaint_of(egui::ViewportId::ROOT))
                },
                |p| trash::delete(p).map_err(|e| e.to_string()),
            ),
            analysis_error: None,
            analysis_check: true,
            folder_pick: None,
            peek: None,
            always_peek: std::env::var("VIDEO_CURATOR_PEEK").is_ok_and(|v| v == "1"),
            file_size: None,
            shown_info: None,
        };
        CuratorApp {
            core: Arc::new(CoreCell(Mutex::new(core))),
        }
    }

    fn show_projections(&self, ctx: &egui::Context, core: &Core) {
        for m in core
            .session
            .projection
            .chosen()
            .filter(|_| core.session.projection.active)
        {
            let id = projection_id(m);
            let builder = egui::ViewportBuilder::default()
                .with_title(format!("Projeção — {}", m.name))
                .with_icon(icon())
                .with_decorations(false)
                .with_fullscreen(true)
                .with_monitor(m.index);
            let cell = self.core.clone();
            ctx.show_viewport_deferred(id, builder, move |ui, _class| {
                projection_ui(ui, &cell);
            });
        }
    }
}

/// O ícone do app (assets/icone.svg, ver scripts/gerar-icones.sh), para a
/// barra de título, a barra de tarefas e o Alt+Tab: o da janela principal e
/// o das projeções. Lido uma vez só.
pub fn icon() -> Arc<egui::IconData> {
    static ICON: std::sync::OnceLock<Arc<egui::IconData>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        let png = include_bytes!("../../assets/icone-256.png");
        Arc::new(eframe::icon_data::from_png_bytes(png).unwrap_or_default())
    })
    .clone()
}

/// Conteúdo de cada janela de projeção: a mesma tela da janela principal
/// (vídeo, letra e, conforme o modo do H, barra ou indicadores).
fn projection_ui(ui: &mut egui::Ui, cell: &CoreCell) {
    let ctx = ui.ctx().clone();
    let (keys, menu) = {
        let core = cell.lock();
        (core.keys(), core.session.panels.menu.clone())
    };
    let actions = view::input_actions(&ctx, keys, &menu);
    if ctx.input(|i| i.viewport().close_requested()) {
        // Alt+F4 fecha o app de qualquer tela, inclusive do projetor (quem só
        // quer parar a projeção usa o Esc ou o F11)
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
    }
    if !actions.is_empty() {
        // A janela principal atualiza a barra (e fecha esta janela, se for o caso)
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    let mut core = cell.lock();
    let core = &mut *core;
    let scene = core.tick(&ctx, actions, None);
    core.session.projection.keep_on_monitor(&ctx);
    if ctx.viewport_id() == core.driver_id() {
        // A janela condutora da projeção redesenha a cada vsync do projetor: é o
        // ritmo que a suavização do mpv (display-resample) espera, e não depende
        // dos avisos entre threads, que o eframe não entrega de forma confiável
        // para janelas deferred.
        ctx.request_repaint();
    }
    // O app serve para escolher os vídeos (não é a projeção do culto): a
    // projeção segue o modo do H, com barra, marcações e borda de excluído.
    // O mouse só some sobre o vídeo: na galeria ele escolhe os quadrinhos, e
    // nas janelas (também a pergunta da análise e as boas-vindas), os botões.
    if core.session.state.display_mode() == DisplayMode::VideoOnly
        && core.session.state.has_folder()
        && core.keys().window.is_none()
        && !core.session.state.in_gallery()
    {
        ctx.set_cursor_icon(egui::CursorIcon::None);
    }
    core.draw_screen(ui, &scene, false);
}

/// Desenha `draw` dentro de `frame` (a tela simulada na projeção), com preto
/// em volta; sem `frame`, na janela toda.
fn in_frame<R>(
    ui: &mut egui::Ui,
    frame: Option<egui::Rect>,
    draw: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let Some(frame) = frame else {
        return draw(ui);
    };
    ui.painter()
        .rect_filled(ui.max_rect(), 0.0, egui::Color32::BLACK);
    ui.scope_builder(egui::UiBuilder::new().max_rect(frame), |ui| {
        ui.set_clip_rect(frame);
        draw(ui)
    })
    .inner
}

impl eframe::App for CuratorApp {
    /// Roda antes de cada `ui` e também quando a janela principal está
    /// escondida (minimizada ou coberta), quando o eframe não chama o `ui`.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut core = self.core.lock();
        if !core.session.projection.active {
            // A próxima projeção recomeça as tentativas de acertar o tamanho
            core.session.projection.refits.clear();
        }
        // Coberta pela projeção, a janela principal não aparece, e o compositor
        // segura a troca de buffers dela (com vsync) por até ~1s, travando a
        // projeção junto (as janelas são desenhadas na mesma thread). Por isso
        // ela é minimizada enquanto a projeção a cobre, e restaurada depois.
        if !core.session.projection.root_minimized && core.session.projection.covers_root(ctx) {
            core.session.projection.root_minimized = true;
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(true),
            );
        } else if core.session.projection.root_minimized && !core.session.projection.active {
            core.session.projection.root_minimized = false;
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let cell = self.core.clone();
        let mut core = cell.lock();

        core.dismiss_sticky_toast(&ctx);
        let actions = view::input_actions(&ctx, core.keys(), &core.session.panels.menu);
        let scene = core.tick(&ctx, actions, Some(frame));

        let core = &mut *core;
        core.draw_screen(ui, &scene, true);
        crate::diag::first_frame();
        // O temporizador dos avisos rápidos corre aqui, na janela principal
        if let Some((_, since)) = core.toast.as_ref().filter(|_| !core.toast_sticky) {
            match TOAST_DURATION.checked_sub(since.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None => core.toast = None,
            }
        }

        if core.session.projection.active {
            // Prévia: a projeção é que conduz o vídeo
            ctx.request_repaint_after(PREVIEW_INTERVAL);
        } else if core.session.state.in_gallery() {
            // Os quadrinhos chegam sem aviso: redesenha a cada vsync
            ctx.request_repaint();
        }
        self.show_projections(&ctx, core);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Libera o mpv e os recursos GL enquanto o contexto ainda está ativo.
        self.core.lock().player = None;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn icone_embutido_e_valido() {
        // O PNG embutido abre e tem o tamanho gerado pelo script
        let icon = super::icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
