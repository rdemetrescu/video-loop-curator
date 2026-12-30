//! Estado e regras de negócio do curador, sem nenhuma dependência de interface.
//! A camada de UI (egui) só lê este estado e envia [`Action`]s. O disco (a
//! lista de vídeos, as marcações, a análise e o estilo) fica atrás de um
//! [`Store`].

use crate::analysis::{self, Analysis, LoopCut, VideoAnalysis};
use crate::curation::{Curation, Mark, Status};
use crate::filters::{cycle, FilterSet, Video};
use crate::store::Store;
use crate::style::LyricsStyle;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use crate::curation::{TAG_CONTADOR, TAG_DEVAGAR, TAG_ESCURECER, TAG_LETRA_PRETA};
pub use crate::filters::{KindFilter, LoopFilter, RatingFilter};

/// Modos de exibição alternados pela tecla H.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DisplayMode {
    /// Barra completa com todas as informações.
    Full,
    /// Barra escondida; só os indicadores (favorito, escurecer, devagar,
    /// contador) no canto direito.
    Indicators,
    /// Só o vídeo (e a borda vermelha, se marcado para excluir).
    VideoOnly,
}

impl DisplayMode {
    pub fn next(self) -> Self {
        match self {
            DisplayMode::Full => DisplayMode::Indicators,
            DisplayMode::Indicators => DisplayMode::VideoOnly,
            DisplayMode::VideoOnly => DisplayMode::Full,
        }
    }
}

/// Como um vídeo aparece na tela, pelas marcações dele.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// Escurecido (tag "escurecer").
    pub dimmed: bool,
    /// Com a letra por cima: os contadores não levam letra, em nenhum modo,
    /// e ela pode estar escondida (L).
    pub lyrics: bool,
    /// Letra branca (sem a tag "letra-preta").
    pub lyrics_white: bool,
    /// Marcado para excluir: a borda vermelha.
    pub excluded: bool,
    /// Velocidade de reprodução (tag "devagar" = 0.5x).
    pub speed: f64,
}

impl Look {
    fn of(mark: &Mark, lyrics_hidden: bool) -> Self {
        Look {
            dimmed: mark.has_tag(TAG_ESCURECER),
            lyrics: !lyrics_hidden && !mark.has_tag(TAG_CONTADOR),
            lyrics_white: !mark.has_tag(TAG_LETRA_PRETA),
            excluded: mark.status == Some(Status::Excluir),
            speed: if mark.has_tag(TAG_DEVAGAR) { 0.5 } else { 1.0 },
        }
    }
}

/// Ações disparadas por teclado ou botões (em qualquer janela).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Next,
    Prev,
    ToggleStatus(Status),
    /// Índice na lista de tags (botões do rodapé).
    ToggleTag(usize),
    /// Tag pelo nome (teclas E, D, C, B).
    ToggleTagNamed(&'static str),
    CycleDisplayMode,
    /// S: vídeo preenchendo a tela ↔ no tamanho original.
    ToggleFill,
    /// Liga/desliga a projeção nos monitores selecionados (F11).
    ToggleProjection,
    /// Fecha a projeção em todos os monitores.
    StopProjection,
    /// v: liga e desliga a tela simulada (a da janela de monitores).
    ToggleSimulation,
    /// r: na projeção com a tela simulada, troca entre o tamanho real dela
    /// (em pixels) e a mesma proporção, o maior possível.
    ToggleSimulatedSize,
    /// Esc: fecha a janela aberta, sai da galeria ou para a projeção (nunca
    /// fecha o app).
    Escape,
    /// Mostra/esconde a janela de escolha de monitores (M).
    ToggleMonitorPanel,
    /// Ctrl+M: liga/desliga o diagnóstico das telas (cada janela mostra o
    /// monitor dela, a resolução e a proporção no lugar do vídeo).
    ToggleIdentify,
    /// Teclas 1 a 9 com a janela de monitores aberta: liga/desliga o monitor
    /// de número n (contando de 1, como na janela).
    ToggleMonitor(usize),
    /// Resolução da tela simulada (largura, altura), na janela de monitores.
    SetSimulatedSize(i32, i32),
    /// ↑ / ↓: próxima / anterior combinação de borda e sombra da letra.
    NextLyricsEffect,
    PrevLyricsEffect,
    /// Mostra/esconde a janela de escolha da fonte da letra (t f).
    ToggleFontPanel,
    /// Mostra/esconde a janela de edição do texto da letra (t e).
    ToggleTextPanel,
    /// Próximo / anterior bloco (slide) do texto (t n / t p, PageDown /
    /// PageUp). Passar à mão desliga o temporizador.
    NextSlide,
    PrevSlide,
    /// Liga/desliga a troca automática dos slides (t t).
    ToggleSlideTimer,
    /// t: abre o menu de texto (estilo which-key: a próxima tecla escolhe).
    OpenTextMenu,
    /// Fecha o menu de teclas (escolhida a opção, Esc ou tecla de fora).
    CloseMenu,
    /// t i: digitar o intervalo dos slides no menu (números e vírgula,
    /// Backspace apaga, Enter confirma e liga o temporizador).
    StartIntervalInput,
    IntervalConfirm,
    /// Digitando num campo (intervalo ou busca): uma letra, apagar antes e
    /// depois do cursor, mover o cursor.
    FieldChar(char),
    FieldBackspace,
    FieldDelete,
    FieldCursor(CursorMove),
    /// f: abre/fecha a janela de filtros (avaliação, tipo e cor).
    ToggleFilterPanel,
    /// Shift+F: desliga todos os filtros (avaliação, tipo, emenda, cor e a
    /// busca pelo nome).
    ClearFilters,
    /// /: abre o campo da busca pelo nome.
    StartSearch,
    /// Digitando a busca: Enter (mantém) e Esc (volta à busca de antes).
    SearchConfirm,
    SearchCancel,
    /// a (com a janela de filtros aberta): próximo filtro de avaliação (todos → favoritos → excluídos → não
    /// avaliados).
    CycleRatingFilter,
    /// t (com a janela de filtros aberta): próximo filtro de tipo (todos →
    /// fundos → contadores).
    CycleKindFilter,
    /// l (com a janela de filtros aberta): próximo filtro de emenda (todos →
    /// com corte → sem corte).
    CycleLoopFilter,
    /// Cliques na janela de filtros.
    SetRatingFilter(RatingFilter),
    SetKindFilter(KindFilter),
    SetLoopFilter(LoopFilter),
    /// Filtrar pela opção de cor `i` de [`AppState::color_options`].
    SetColorFilter(usize),
    /// Ctrl+O: escolher outra pasta de vídeos.
    ChangeFolder,
    /// Shift+X: janela para apagar os vídeos marcados para excluir.
    TogglePurgePanel,
    /// Mandar os excluídos para a lixeira (confirmado na janela).
    ConfirmPurge,
    /// Ctrl+,: abre/fecha a janela de configurações.
    ToggleSettingsPanel,
    /// ? ou F1: abre/fecha a janela de atalhos.
    ToggleHelpPanel,
    /// p: liga/desliga a barra de progresso embaixo do vídeo.
    ToggleProgress,
    /// j: toca a emenda do loop (o fim e o começo do vídeo) e para.
    PlaySeam,
    /// Ctrl+Clique: abre o gerenciador de arquivos com o vídeo atual
    /// selecionado.
    RevealCurrent,
    /// Shift+Clique: abre o gerenciador de arquivos com os vídeos que passam
    /// pelos filtros selecionados.
    RevealFiltered,
    /// Shift+C: grava uma cópia mais leve do vídeo atual
    /// (`fogo_compressed.mp4`).
    Compress,
    /// Shift+S: grava uma cópia sem som do vídeo atual (`fogo_muted.mp4`).
    Mute,
    /// G: abre/fecha a galeria (grade com vários vídeos).
    ToggleGallery,
    /// Setas na galeria: anda (colunas, linhas) na grade.
    GridMove(isize, isize),
    /// PageUp / PageDown na galeria.
    GridPage(isize),
    /// Home / End na galeria: primeiro / último vídeo.
    GridHome,
    GridEnd,
    /// + / − na galeria: quadrinhos maiores (menos vídeos) / menores.
    GridZoom(isize),
    /// Clique num quadrinho: seleciona o vídeo (posição entre os filtrados).
    SelectPosition(usize),
    /// Enter na galeria: abre o vídeo selecionado em tamanho real.
    OpenSelected,
    /// L: esconde/mostra a letra (em todo o app).
    ToggleLyrics,
}

/// Tamanhos da grade da galeria (colunas, linhas), do maior quadrinho para o
/// menor.
pub const GRIDS: &[(usize, usize)] = &[(2, 2), (3, 2), (4, 3), (5, 4), (6, 4), (8, 6), (10, 8)];
const DEFAULT_GRID: usize = 2;

/// Uma página da galeria.
pub struct GalleryPage {
    /// (posição entre os filtrados, nome do vídeo) de cada quadrinho.
    pub items: Vec<(usize, String)>,
    pub page: usize,
    pub pages: usize,
}

/// Para onde vai o cursor de um campo (setas, Home, End).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorMove {
    Left,
    Right,
    Home,
    End,
}

#[derive(Clone)]
pub struct AppState {
    store: Arc<dyn Store>,
    video_dir: PathBuf,
    curation: Curation,
    videos: Vec<String>,
    idx: usize,
    display_mode: DisplayMode,
    /// Vídeo preenchendo a tela (cortando o que sobra, padrão) ou no tamanho
    /// original (tecla S): ver `view::video_rect`.
    fill: bool,
    /// A última gravação que falhou (marcações ou estilo).
    error: Option<String>,
    /// Fonte, borda e sombra da letra (gravados pelo [`Store`]).
    style: LyricsStyle,
    /// Cores dos vídeos (`--analisar`), se já analisadas.
    analysis: Option<Analysis>,
    /// Os filtros ligados: ← → só passam pelos vídeos que passam neles.
    filters: FilterSet,
    /// Galeria aberta (G).
    gallery: bool,
    /// O vídeo foi aberto pela galeria (Enter): Esc volta para ela.
    from_gallery: bool,
    /// Índice em [`GRIDS`].
    grid: usize,
    /// Letra escondida (L).
    lyrics_hidden: bool,
    /// Nenhum vídeo atual: um filtro trocado não deixou passar nenhum (a tela
    /// fica preta, sem os dados do vídeo de antes). Escolher um vídeo desfaz.
    no_current: bool,
}

impl AppState {
    /// Sem pasta aberta (a primeira vez, antes de escolher uma): nada é
    /// lido nem gravado em disco até abrir uma pasta (Ctrl+O).
    pub fn without_folder(store: Arc<dyn Store>) -> Self {
        AppState {
            store,
            video_dir: PathBuf::new(),
            curation: Curation::default(),
            videos: Vec::new(),
            idx: 0,
            display_mode: DisplayMode::Full,
            fill: true,
            error: None,
            style: LyricsStyle::default(),
            analysis: None,
            filters: FilterSet::default(),
            gallery: false,
            from_gallery: false,
            grid: DEFAULT_GRID,
            lyrics_hidden: false,
            no_current: false,
        }
    }

    /// Com a pasta `dir` aberta (ver [`AppState::open_folder`]).
    pub fn open(store: Arc<dyn Store>, dir: PathBuf) -> Result<Self, String> {
        let mut state = Self::without_folder(store);
        state.open_folder(dir)?;
        Ok(state)
    }

    /// Se há uma pasta aberta (veja `without_folder`).
    pub fn has_folder(&self) -> bool {
        !self.video_dir.as_os_str().is_empty()
    }

    pub fn display_mode(&self) -> DisplayMode {
        self.display_mode
    }

    pub fn fill(&self) -> bool {
        self.fill
    }

    /// A última gravação que falhou, se a seguinte ainda não deu certo.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn in_gallery(&self) -> bool {
        self.gallery
    }

    pub fn lyrics_hidden(&self) -> bool {
        self.lyrics_hidden
    }

    /// O Esc tem para onde voltar na galeria: sair dela ou, com o vídeo
    /// aberto por ela, voltar a ela.
    pub fn gallery_back_pending(&self) -> bool {
        self.gallery || self.from_gallery
    }

    /// Esc: da galeria volta ao vídeo; do vídeo aberto pela galeria, volta
    /// a ela.
    pub fn gallery_back(&mut self) {
        if self.gallery {
            self.gallery = false;
        } else if self.from_gallery {
            self.gallery = true;
            self.from_gallery = false;
        }
    }

    pub fn video_names(&self) -> &[String] {
        &self.videos
    }

    /// (colunas, linhas) da grade da galeria.
    pub fn grid(&self) -> (usize, usize) {
        GRIDS[self.grid]
    }

    /// A grade gravada nas configurações, se for uma das de [`GRIDS`].
    pub fn set_grid(&mut self, grid: (usize, usize)) {
        if let Some(i) = GRIDS.iter().position(|g| *g == grid) {
            self.grid = i;
        }
    }

    /// Abre outra pasta: os vídeos, as marcações e a análise dela, pelo
    /// [`Store`]. A letra, o modo de exibição e a grade continuam; os
    /// filtros e a busca são desligados. Se as marcações não dão para ler,
    /// nada muda.
    pub fn open_folder(&mut self, dir: PathBuf) -> Result<(), String> {
        let curation = self.store.load_curation(&dir)?;
        self.analysis = self.store.load_analysis(&dir);
        self.videos = self.store.list_videos(&dir);
        self.video_dir = dir;
        self.curation = curation;
        self.filters = FilterSet::default();
        self.idx = 0;
        self.error = None;
        self.from_gallery = false;
        self.after_filter_change();
        Ok(())
    }

    /// Lê de novo a pasta aberta (depois de gravar ou apagar vídeos), com os
    /// mesmos filtros (o de cor, se o grupo ainda existe), e vai para o
    /// primeiro de `prefer` que estiver na lista e passar pelos filtros.
    pub fn reopen(&mut self, prefer: &[&str]) -> Result<(), String> {
        let filters = self.filters.clone();
        self.open_folder(self.video_dir.clone())?;
        self.restore_filters(filters);
        for name in prefer {
            self.select_name(name);
            if self.current_name() == Some(*name) {
                break;
            }
        }
        Ok(())
    }

    /// Índices dos vídeos que passam pelo filtro, em ordem.
    fn visible_list(&self) -> Vec<usize> {
        (0..self.videos.len())
            .filter(|i| self.visible(*i))
            .collect()
    }

    /// A página da galeria que tem o vídeo atual.
    pub fn gallery_page(&self) -> GalleryPage {
        let visible = self.visible_list();
        let (cols, rows) = self.grid();
        let per = cols * rows;
        let (pos, total) = self.position();
        let page = pos / per;
        let items = visible
            .iter()
            .enumerate()
            .skip(page * per)
            .take(per)
            .map(|(p, i)| (p, self.videos[*i].clone()))
            .collect();
        GalleryPage {
            items,
            page,
            pages: total.div_ceil(per).max(1),
        }
    }

    /// Vai para o vídeo na posição `pos` entre os filtrados (limitada à lista).
    fn select_position(&mut self, pos: isize) {
        let visible = self.visible_list();
        if visible.is_empty() {
            return;
        }
        let p = pos.clamp(0, visible.len() as isize - 1) as usize;
        self.idx = visible[p];
        self.no_current = false;
    }

    fn grid_move(&mut self, dx: isize, dy: isize) {
        let (pos, total) = self.position();
        let cols = self.grid().0 as isize;
        let target = pos as isize + dx + dy * cols;
        // ↑ ↓ fora da lista não andam (← → param na ponta)
        if dy != 0 && (target < 0 || target >= total as isize) {
            return;
        }
        self.select_position(target);
    }

    pub fn video_dir(&self) -> &std::path::Path {
        &self.video_dir
    }

    #[cfg(test)]
    pub fn curation(&self) -> &Curation {
        &self.curation
    }

    /// O que a janela de apagar apagaria agora: os vídeos marcados para
    /// excluir que ainda estão na pasta, e as marcações sem vídeo.
    pub fn purge_plan(&self) -> crate::curation::PurgePlan {
        crate::curation::plan_purge_with(&self.curation, |name| {
            self.store.file_size(&self.video_dir, name)
        })
    }

    /// Troca a análise de cores (ex.: terminou de analisar pela janela de
    /// cores). Um filtro que não existe mais é desligado.
    pub fn set_analysis(&mut self, analysis: Analysis) {
        self.analysis = Some(analysis);
        // O filtro de cor continua se o grupo ainda existe (fica no vídeo
        // atual); se não, sai
        let groups = self.color_groups();
        if self.filters.drop_missing_color(&groups) {
            self.after_filter_change();
        }
    }

    /// Troca a lista de vídeos (vídeos copiados ou apagados por fora, com o
    /// app aberto), ficando no vídeo atual. Se ele saiu, fica no que tomou o
    /// lugar dele.
    pub fn set_videos(&mut self, videos: Vec<String>) {
        let current = self.current_name().map(str::to_string);
        let old_idx = self.idx;
        self.videos = videos;
        self.idx = current
            .and_then(|name| self.videos.iter().position(|v| *v == name))
            .unwrap_or(old_idx.min(self.videos.len().saturating_sub(1)));
        self.snap_to_visible();
        // Sem vídeo atual, um vídeo novo que passa pelos filtros vira o atual
        if self.no_current {
            self.after_filter_change();
        }
    }

    /// Vai para o vídeo `name`, se existir (e o filtro deixar).
    pub fn select_name(&mut self, name: &str) {
        if let Some(i) = self.videos.iter().position(|v| v == name) {
            if self.visible(i) {
                self.idx = i;
                self.no_current = false;
            }
        }
    }

    /// Vídeos da pasta que ainda não foram analisados.
    pub fn unanalyzed_count(&self) -> usize {
        match &self.analysis {
            Some(a) => self
                .videos
                .iter()
                .filter(|v| !a.videos.get(*v).is_some_and(|c| c.complete()))
                .count(),
            None => self.videos.len(),
        }
    }

    pub fn has_analysis(&self) -> bool {
        self.analysis.is_some()
    }

    /// Cores do vídeo atual, se analisadas.
    pub fn current_colors(&self) -> Option<&VideoAnalysis> {
        self.video_analysis(self.current_name()?)
    }

    /// A análise do vídeo `name`, se já analisado.
    fn video_analysis(&self, name: &str) -> Option<&VideoAnalysis> {
        self.analysis.as_ref()?.videos.get(name)
    }

    fn family_of(&self, i: usize) -> Option<&str> {
        self.analysis.as_ref()?.family(self.videos.get(i)?)
    }

    /// A volta do loop do vídeo `name`. Os contadores ficam sem corte: o
    /// corte na volta é do jeito deles.
    pub fn loop_cut(&self, name: &str) -> LoopCut {
        let measured = LoopCut::of(self.video_analysis(name).and_then(|v| v.emenda));
        match measured {
            LoopCut::Cut(_) if self.curation.mark_ref(name).has_tag(TAG_CONTADOR) => {
                LoopCut::Smooth
            }
            other => other,
        }
    }

    /// Se o vídeo `name` tem som que se ouve, pela análise (`None`: ainda não
    /// medido). Uma trilha de som muda não conta.
    pub fn sound(&self, name: &str) -> Option<bool> {
        self.video_analysis(name)?.som
    }

    /// O vídeo `i` passa por todos os filtros.
    fn visible(&self, i: usize) -> bool {
        self.passes(i, &self.filters)
    }

    /// Os filtros ligados.
    pub fn filters(&self) -> &FilterSet {
        &self.filters
    }

    /// Troca os filtros e vai para o primeiro vídeo que passa.
    pub fn change_filters(&mut self, change: impl FnOnce(&mut FilterSet)) {
        change(&mut self.filters);
        self.after_filter_change();
    }

    /// Volta a estes filtros (a pasta foi lida de novo): o de cor só se o
    /// grupo dele ainda existe.
    fn restore_filters(&mut self, mut filters: FilterSet) {
        filters.drop_missing_color(&self.color_groups());
        self.change_filters(|f| *f = filters);
    }

    /// Quantos vídeos passariam com os filtros mudados por `change` (para
    /// mostrar ao lado de cada opção da janela de filtros).
    pub fn count_with(&self, change: impl FnOnce(&mut FilterSet)) -> usize {
        let mut probe = self.filters.clone();
        change(&mut probe);
        (0..self.videos.len())
            .filter(|i| self.passes(*i, &probe))
            .count()
    }

    /// O que os filtros olham no vídeo `i`.
    fn video(&self, i: usize) -> Video<'_> {
        let name = &self.videos[i];
        Video {
            name,
            mark: self.curation.mark_ref(name),
            loop_cut: self.loop_cut(name),
            family: self.family_of(i),
        }
    }

    /// O vídeo `i` passa pelos filtros `f`.
    fn passes(&self, i: usize, f: &FilterSet) -> bool {
        f.passes(&self.video(i))
    }

    /// Filtro trocado: vai para o primeiro vídeo que passa. Se nenhum passa,
    /// fica sem vídeo atual (o de antes não continua tocando).
    fn after_filter_change(&mut self) {
        self.no_current = self.visible_list().is_empty();
        self.select_position(0);
    }

    /// O vídeo atual passa pelos filtros (se não, ele continua na tela até
    /// trocar, ex.: acabou de ser marcado e saiu do filtro "não avaliados").
    pub fn current_visible(&self) -> bool {
        !self.videos.is_empty() && self.visible(self.idx)
    }

    /// Grupos de cor dos vídeos da pasta, do maior para o menor.
    pub fn color_groups(&self) -> Vec<(String, usize)> {
        analysis::group_counts((0..self.videos.len()).filter_map(|i| self.family_of(i)))
    }

    /// Opções de cor da janela de filtros: todas (None) e depois os grupos, do maior
    /// para o menor, com quantos vídeos cada uma mostraria (com os filtros de
    /// avaliação, tipo e emenda como estão).
    pub fn color_options(&self) -> Vec<(Option<String>, usize)> {
        let mut options = vec![(None, self.count_with(|f| f.color = None))];
        options.extend(self.color_groups().into_iter().map(|(g, _)| {
            let n = self.count_with(|f| f.color = Some(g.clone()));
            (Some(g), n)
        }));
        options
    }

    /// (posição do vídeo atual, total) entre os vídeos que passam pelo filtro.
    /// Se o atual não passa, a posição é a de onde ele estaria (a do próximo).
    pub fn position(&self) -> (usize, usize) {
        let visible = self.visible_list();
        let pos = visible.iter().filter(|i| **i < self.idx).count();
        (pos.min(visible.len().saturating_sub(1)), visible.len())
    }

    /// Na galeria a seleção é sempre um quadrinho: se o vídeo atual saiu do
    /// filtro (ex.: marcado), seleciona o que ficou no lugar dele.
    fn snap_to_visible(&mut self) {
        if self.gallery && !self.current_visible() {
            let pos = self.position().0;
            self.select_position(pos as isize);
        }
    }

    /// Anda `dir` (+1/-1) até o próximo vídeo que passa pelo filtro.
    fn step(&mut self, dir: isize) {
        let n = self.videos.len() as isize;
        for k in 1..=n {
            let i = (self.idx as isize + dir * k).rem_euclid(n) as usize;
            if self.visible(i) {
                self.idx = i;
                self.no_current = false;
                return;
            }
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.videos.len()
    }

    pub fn index(&self) -> usize {
        self.idx
    }

    pub fn tags(&self) -> &[String] {
        &self.curation.tags
    }

    pub fn current_name(&self) -> Option<&str> {
        if self.no_current {
            return None;
        }
        self.videos.get(self.idx).map(|s| s.as_str())
    }

    /// Caminho dos vídeos que passam pelos filtros, na ordem da lista.
    pub fn visible_paths(&self) -> Vec<PathBuf> {
        self.visible_list()
            .into_iter()
            .map(|i| self.video_dir.join(&self.videos[i]))
            .collect()
    }

    /// A pasta aberta já tem um arquivo com este nome (vídeo ou não).
    pub fn has_file(&self, name: &str) -> bool {
        self.has_folder() && self.store.exists(&self.video_dir, name)
    }

    pub fn current_path(&self) -> Option<PathBuf> {
        self.current_name().map(|n| self.video_dir.join(n))
    }

    pub fn current_mark(&self) -> Mark {
        self.current_name()
            .map(|n| self.curation.mark(n))
            .unwrap_or_default()
    }

    /// Como o vídeo `name` aparece, pelas marcações dele (o atual na tela,
    /// os outros nos quadrinhos da galeria).
    pub fn look_of(&self, name: &str) -> Look {
        Look::of(self.curation.mark_ref(name), self.lyrics_hidden)
    }

    /// Como o vídeo atual aparece (sem vídeo atual, como um sem marcações).
    pub fn current_look(&self) -> Look {
        Look::of(&self.current_mark(), self.lyrics_hidden)
    }

    /// Marcação de qualquer vídeo da pasta (para os quadrinhos da galeria).
    pub fn mark_of(&self, name: &str) -> Mark {
        self.curation.mark(name)
    }

    /// (selecionados, marcados para excluir) entre os vídeos da pasta.
    pub fn counts(&self) -> (usize, usize) {
        self.videos
            .iter()
            .fold((0, 0), |(s, d), n| match self.curation.mark(n).status {
                Some(Status::Selecionado) => (s + 1, d),
                Some(Status::Excluir) => (s, d + 1),
                None => (s, d),
            })
    }

    /// F / X: liga a marcação; se já estava nela, limpa. Selecionado e excluir
    /// são mutuamente exclusivos.
    pub fn toggle_status(&mut self, status: Status) {
        let mut mark = self.current_mark();
        mark.status = if mark.status == Some(status) {
            None
        } else {
            Some(status)
        };
        self.save_mark(mark);
    }

    pub fn toggle_tag(&mut self, tag_index: usize) {
        let Some(tag) = self.curation.tags.get(tag_index).cloned() else {
            return;
        };
        let mut mark = self.current_mark();
        if mark.has_tag(&tag) {
            mark.tags.retain(|t| t != &tag);
        } else {
            mark.tags.push(tag);
        }
        self.save_mark(mark);
    }

    pub fn style(&self) -> &LyricsStyle {
        &self.style
    }

    /// Define o estilo sem gravar (ex.: o carregado na inicialização).
    pub fn with_style(mut self, style: LyricsStyle) -> Self {
        self.style = style;
        self
    }

    /// Troca o estilo da letra e grava a preferência. O estilo vale mesmo se a
    /// gravação falhar (só não é lembrado na próxima execução).
    pub fn set_style(&mut self, style: LyricsStyle) {
        if style == self.style {
            return;
        }
        self.style = style;
        if let Err(e) = self.store.save_style(&self.style) {
            self.error = Some(format!("Erro ao salvar o estilo da letra: {}", e));
        }
    }

    fn cycle_effect(&mut self, step: isize) {
        let mut s = self.style.clone();
        s.cycle_effect(step);
        self.set_style(s);
    }

    /// Marca o vídeo atual.
    fn save_mark(&mut self, mark: Mark) {
        let Some(name) = self.current_name().map(str::to_string) else {
            return;
        };
        if !self.has_folder() {
            return;
        }
        match self.set_mark(&name, mark) {
            Ok(()) => self.error = None,
            Err(e) => self.error = Some(format!("Erro ao salvar: {}", e)),
        }
    }

    /// Grava a marcação de `name`. Só altera o estado em memória se
    /// conseguiu gravar: é o único lugar que grava o curadoria.json.
    fn set_mark(&mut self, name: &str, mark: Mark) -> Result<(), String> {
        if !self.has_folder() {
            return Ok(());
        }
        let mut updated = self.curation.clone();
        updated.set_mark(name, mark)?;
        self.store.save_curation(&self.video_dir, &updated)?;
        self.curation = updated;
        Ok(())
    }

    /// Tira das marcações da pasta `dir` os vídeos que não existem mais (os
    /// que foram para a lixeira e as entradas órfãs). Na pasta aberta, pelas
    /// marcações daqui (as feitas enquanto a lixeira rodava também valem);
    /// numa que foi trocada no meio, pelas gravadas nela.
    pub fn forget_marks(&mut self, dir: &Path, names: &[String]) -> Result<(), String> {
        let here = self.has_folder() && dir == self.video_dir;
        let mut updated = if here {
            self.curation.clone()
        } else {
            self.store.load_curation(dir)?
        };
        for n in names {
            updated.videos.remove(n);
        }
        self.store
            .save_curation(dir, &updated)
            .map_err(|e| format!("Falha ao salvar {}: {e}", crate::curation::CURATION_FILE))?;
        if here {
            self.curation = updated;
        }
        Ok(())
    }

    /// A cópia (Shift+C, Shift+S) herda as marcações do original.
    pub fn copy_mark(&mut self, from: &str, to: &str) -> Result<(), String> {
        let mark = self.curation.mark(from);
        self.set_mark(to, mark)
    }

    /// Aplica as ações de negócio. Retorna `false` para as que não são
    /// tratadas aqui (janelas, projeção, slides), que ficam com a sessão
    /// (`app::session`). A lista delas é explícita, para o compilador cobrar
    /// um dono de cada ação nova.
    pub fn apply(&mut self, action: Action) -> bool {
        match action {
            Action::Next => self.step(1),
            Action::Prev => self.step(-1),
            Action::ToggleStatus(s) => {
                self.toggle_status(s);
                self.snap_to_visible();
            }
            Action::ToggleTag(i) => {
                self.toggle_tag(i);
                self.snap_to_visible();
            }
            Action::ToggleTagNamed(name) => {
                if let Some(i) = self.curation.tags.iter().position(|t| t == name) {
                    self.toggle_tag(i);
                    self.snap_to_visible();
                }
            }
            Action::CycleDisplayMode => self.display_mode = self.display_mode.next(),
            Action::ToggleFill => self.fill = !self.fill,
            Action::NextLyricsEffect => self.cycle_effect(1),
            Action::PrevLyricsEffect => self.cycle_effect(-1),
            Action::ToggleProjection
            | Action::ToggleSimulatedSize
            | Action::ToggleSimulation
            | Action::StopProjection
            | Action::Escape
            | Action::ToggleMonitorPanel
            | Action::ToggleIdentify
            | Action::ToggleMonitor(_)
            | Action::SetSimulatedSize(..)
            | Action::ToggleFontPanel
            | Action::ToggleTextPanel
            | Action::NextSlide
            | Action::PrevSlide
            | Action::ToggleSlideTimer
            | Action::OpenTextMenu
            | Action::CloseMenu
            | Action::StartIntervalInput
            | Action::IntervalConfirm
            | Action::FieldChar(_)
            | Action::FieldBackspace
            | Action::FieldDelete
            | Action::FieldCursor(_)
            | Action::StartSearch
            | Action::SearchConfirm
            | Action::SearchCancel
            | Action::ToggleFilterPanel
            | Action::ChangeFolder
            | Action::TogglePurgePanel
            | Action::ConfirmPurge
            | Action::ToggleSettingsPanel
            | Action::ToggleHelpPanel
            | Action::ToggleProgress
            | Action::PlaySeam
            | Action::RevealCurrent
            | Action::RevealFiltered
            | Action::Compress
            | Action::Mute => return false,
            Action::ToggleGallery => {
                self.gallery = !self.gallery;
                self.from_gallery = false;
            }
            Action::GridMove(dx, dy) => self.grid_move(dx, dy),
            Action::GridPage(dir) => {
                let (cols, rows) = self.grid();
                let pos = self.position().0 as isize;
                self.select_position(pos + dir * (cols * rows) as isize);
            }
            Action::GridHome => self.select_position(0),
            Action::GridEnd => self.select_position(isize::MAX),
            Action::GridZoom(dir) => {
                self.grid = (self.grid as isize - dir).clamp(0, GRIDS.len() as isize - 1) as usize;
            }
            Action::SelectPosition(p) => self.select_position(p as isize),
            Action::OpenSelected => {
                if self.gallery {
                    self.gallery = false;
                    self.from_gallery = true;
                }
            }
            Action::ToggleLyrics => self.lyrics_hidden = !self.lyrics_hidden,
            Action::ClearFilters => self.change_filters(|f| *f = FilterSet::default()),
            Action::CycleRatingFilter => {
                self.change_filters(|f| f.rating = cycle(&RatingFilter::ALL, f.rating))
            }
            Action::CycleKindFilter => {
                self.change_filters(|f| f.kind = cycle(&KindFilter::ALL, f.kind))
            }
            Action::CycleLoopFilter => {
                self.change_filters(|f| f.loop_ = cycle(&LoopFilter::ALL, f.loop_))
            }
            Action::SetRatingFilter(r) => self.change_filters(|f| f.rating = r),
            Action::SetKindFilter(k) => self.change_filters(|f| f.kind = k),
            Action::SetLoopFilter(l) => self.change_filters(|f| f.loop_ = l),
            Action::SetColorFilter(i) => {
                if let Some((color, _)) = self.color_options().get(i).cloned() {
                    self.change_filters(|f| f.color = color);
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Memory;

    const ABC: &[&str] = &["a.mp4", "b.mov", "c.webm"];

    /// Uma pasta com `videos`, sem disco: o que for gravado fica no store.
    fn with(videos: &[&str]) -> (AppState, Arc<Memory>) {
        let store = Arc::new(Memory::default().folder("pasta", videos));
        let s = AppState::open(store.clone(), "pasta".into()).unwrap();
        (s, store)
    }

    fn abc() -> AppState {
        with(ABC).0
    }

    /// Os vídeos a, b e c, já analisados.
    fn analyzed(analysis: crate::analysis::Analysis) -> AppState {
        let store = Memory::default()
            .folder("pasta", ABC)
            .analysis("pasta", analysis);
        AppState::open(Arc::new(store), "pasta".into()).unwrap()
    }

    #[test]
    fn busca_pelo_nome() {
        let (mut s, _) = with(&["a.mp4", "b.mov", "c.webm", "Céu Estrelado.mp4"]);
        s.change_filters(|f| f.set_name(Some("CEU".into())));
        assert_eq!(s.current_name(), Some("Céu Estrelado.mp4"));
        assert_eq!(s.position(), (0, 1));
        assert!(s.filters().is_active());
        s.change_filters(|f| f.set_name(Some("MP4".into()))); // a.mp4 e o do céu
        assert_eq!(s.position().1, 2);
        s.change_filters(|f| f.set_name(Some("  ".into()))); // só espaços: desliga
        assert_eq!(s.filters().name(), None);
        s.change_filters(|f| f.set_name(Some("ceu".into())));
        s.apply(Action::ClearFilters);
        assert_eq!(s.filters().name(), None);
        assert_eq!(s.position().1, 4);
    }

    #[test]
    fn filtro_de_emenda_e_contadores() {
        use crate::analysis::{Analysis, VideoAnalysis};
        let measured = |emenda: Option<f32>| VideoAnalysis {
            familia: "Azul".into(),
            brilho: 0.1,
            saturacao: 0.05,
            paleta: Vec::new(),
            bytes: 0,
            emenda,
            som: Some(false),
        };
        let mut analysis = Analysis::default();
        analysis.videos.insert("a.mp4".into(), measured(Some(2.0)));
        analysis.videos.insert("b.mov".into(), measured(Some(15.0)));
        analysis.videos.insert("c.webm".into(), measured(None)); // arquivo antigo
        let mut s = analyzed(analysis);
        assert_eq!(s.unanalyzed_count(), 1);
        assert_eq!(s.loop_cut("b.mov"), LoopCut::Cut(15.0));
        assert_eq!(s.loop_cut("a.mp4"), LoopCut::Smooth);
        assert_eq!(s.loop_cut("c.webm"), LoopCut::Unmeasured);
        assert_eq!(s.count_with(|f| f.loop_ = LoopFilter::Cut), 1);
        assert_eq!(s.count_with(|f| f.loop_ = LoopFilter::Smooth), 1);

        s.apply(Action::CycleLoopFilter); // com corte
        assert_eq!(s.current_name(), Some("b.mov"));
        assert_eq!(s.position(), (0, 1));

        // Contador: o corte na volta é esperado
        s.apply(Action::ToggleTagNamed(TAG_CONTADOR));
        assert_eq!(s.loop_cut("b.mov"), LoopCut::Smooth);
        assert_eq!(s.count_with(|f| f.loop_ = LoopFilter::Cut), 0);
        assert_eq!(s.count_with(|f| f.loop_ = LoopFilter::Smooth), 2);

        s.apply(Action::ClearFilters);
        assert_eq!(s.filters().loop_, LoopFilter::All);
    }

    #[test]
    fn filtro_de_cor_limita_a_navegacao() {
        use crate::analysis::{Analysis, VideoAnalysis};
        let color = |f: &str| VideoAnalysis {
            familia: f.into(),
            brilho: 0.1,
            saturacao: 0.05,
            paleta: Vec::new(),
            bytes: 0,
            emenda: None,
            som: None,
        };
        let mut analysis = Analysis::default();
        analysis.videos.insert("a.mp4".into(), color("Azul"));
        analysis.videos.insert("b.mov".into(), color("Laranja"));
        analysis.videos.insert("c.webm".into(), color("Azul"));
        let mut s = analyzed(analysis);
        assert_eq!(s.color_groups()[0], ("Azul".to_string(), 2));

        s.apply(Action::Next);
        s.apply(Action::Next); // c (Azul)
        s.change_filters(|f| f.color = Some("Azul".into()));
        assert_eq!(s.filters().color.as_deref(), Some("Azul"));
        assert_eq!(s.current_name(), Some("a.mp4"));
        assert_eq!(s.position(), (0, 2));
        s.apply(Action::Next); // pula o b
        assert_eq!(s.current_name(), Some("c.webm"));

        s.change_filters(|f| f.color = Some("Laranja".into()));
        assert_eq!(s.current_name(), Some("b.mov"));

        s.change_filters(|f| f.color = None); // todas
        assert_eq!(s.position(), (0, 3));

        s.change_filters(|f| f.color = Some("Laranja".into()));
        assert_eq!(s.current_name(), Some("b.mov"));

        // Análise refeita com o mesmo filtro: fica no vídeo atual
        s.change_filters(|f| f.color = Some("Azul".into()));
        s.apply(Action::Next); // c
        let mut again = Analysis::default();
        again.videos.insert("a.mp4".into(), color("Azul"));
        again.videos.insert("b.mov".into(), color("Laranja"));
        again.videos.insert("c.webm".into(), color("Azul"));
        s.set_analysis(again);
        assert_eq!(s.current_name(), Some("c.webm"));
    }

    #[test]
    fn trocar_de_pasta_mantem_a_exibicao_e_limpa_os_filtros() {
        let store = Arc::new(Memory::default().folder("um", ABC).folder("dois", ABC));
        let mut s = AppState::open(store, "um".into()).unwrap();
        s.apply(Action::ToggleFill);
        s.apply(Action::ToggleLyrics);
        s.apply(Action::GridZoom(1));
        s.change_filters(|f| f.set_name(Some("b".into())));
        s.apply(Action::SetRatingFilter(RatingFilter::Unrated));
        let grid = s.grid();
        s.open_folder("dois".into()).unwrap();
        assert_eq!(s.video_dir(), PathBuf::from("dois"));
        assert!(!s.fill() && s.lyrics_hidden());
        assert_eq!(s.grid(), grid);
        assert!(!s.filters().is_active());
        assert_eq!(s.current_name(), Some("a.mp4"));
    }

    #[test]
    fn recarregar_a_pasta_mantem_os_filtros() {
        let (mut s, _) = with(&["a.mp4", "b.mov", "b-leve.mov", "c.webm"]);
        s.change_filters(|f| f.set_name(Some("b".into())));
        s.change_filters(|f| f.color = Some("Azul".into())); // sem análise: o grupo não existe
        s.reopen(&["sumiu.mp4", "b-leve.mov"]).unwrap();
        assert_eq!(s.filters().name(), Some("b"));
        assert_eq!(s.filters().color, None);
        assert_eq!(s.current_name(), Some("b-leve.mov"));
    }

    #[test]
    fn pasta_com_marcacoes_e_lixeira_em_outra_pasta() {
        let mut marks = Curation::default();
        marks.videos.insert("b.mov".into(), Mark::default());
        marks.videos.insert("velho.mp4".into(), Mark::default());
        let store = Arc::new(
            Memory::default()
                .folder("um", ABC)
                .folder("dois", ABC)
                .curation("dois", marks),
        );
        let mut s = AppState::open(store.clone(), "um".into()).unwrap();
        s.apply(Action::ToggleStatus(Status::Selecionado)); // a.mp4, no "um"
                                                            // A lixeira do "dois" terminou com o "um" aberto
        s.forget_marks(Path::new("dois"), &["velho.mp4".into()])
            .unwrap();
        let dois = store.curation_of("dois");
        assert!(dois.videos.contains_key("b.mov") && !dois.videos.contains_key("velho.mp4"));
        assert_eq!(s.current_mark().status, Some(Status::Selecionado));
        s.open_folder("dois".into()).unwrap();
        assert!(s.video_dir() == Path::new("dois") && s.current_mark().status.is_none());
    }

    #[test]
    fn navegacao_da_a_volta() {
        let mut s = abc();
        assert_eq!(s.len(), 3);
        s.apply(Action::Prev);
        assert_eq!(s.current_name(), Some("c.webm"));
        s.apply(Action::Next);
        assert_eq!(s.current_name(), Some("a.mp4"));
    }

    #[test]
    fn lista_nova_fica_no_video_atual() {
        let mut s = abc();
        s.apply(Action::Next);
        assert_eq!(s.current_name(), Some("b.mov"));
        // Copiaram um vídeo que vem antes na ordem: continua no b.mov
        let names = |v: &[&str]| v.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        s.set_videos(names(&["0.mp4", "a.mp4", "b.mov", "c.webm"]));
        assert_eq!(s.current_name(), Some("b.mov"));
        // Apagaram o atual: fica no que tomou o lugar dele
        s.set_videos(names(&["0.mp4", "a.mp4", "c.webm"]));
        assert_eq!(s.current_name(), Some("c.webm"));
        s.set_videos(Vec::new());
        assert_eq!(s.current_name(), None);
    }

    #[test]
    fn status_mutuamente_exclusivo_e_grava_json() {
        let (mut s, store) = with(ABC);
        s.toggle_status(Status::Selecionado);
        assert_eq!(s.current_mark().status, Some(Status::Selecionado));
        s.toggle_status(Status::Excluir);
        assert_eq!(s.current_mark().status, Some(Status::Excluir));
        assert_eq!(s.counts(), (0, 1));
        s.toggle_status(Status::Excluir);
        assert_eq!(s.current_mark().status, None);

        s.toggle_tag(0); // escurecer
        s.toggle_tag(1); // devagar
        s.toggle_tag(2); // contador
        let look = s.current_look();
        assert!(look.dimmed && !look.lyrics && look.speed == 0.5);
        assert_eq!(s.look_of("a.mp4"), look);

        let saved = store.last_saved().unwrap();
        assert_eq!(
            saved.mark("a.mp4").tags,
            vec!["escurecer", "devagar", "contador"]
        );

        s.apply(Action::Next);
        assert!(!s.current_look().dimmed && s.current_look().lyrics);
        assert!(s.look_of("a.mp4").dimmed); // na galeria, cada um com o seu
        s.apply(Action::ToggleLyrics);
        assert!(!s.look_of("b.mov").lyrics);
    }

    #[test]
    fn galeria_navega_pela_grade() {
        let names: Vec<String> = (0..10).map(|i| format!("v{:02}.mp4", i)).collect();
        let mut videos: Vec<&str> = names.iter().map(String::as_str).collect();
        videos.extend(ABC);
        let (mut s, _) = with(&videos);
        s.apply(Action::ToggleGallery);
        s.apply(Action::GridZoom(1)); // 3x2: 6 por página
        assert_eq!(s.grid(), (3, 2));
        assert_eq!(s.len(), 13);
        let page = s.gallery_page();
        assert_eq!((page.page, page.pages, page.items.len()), (0, 3, 6));

        s.apply(Action::GridMove(0, 1)); // desce uma linha
        assert_eq!(s.position().0, 3);
        s.apply(Action::GridMove(1, 0));
        s.apply(Action::GridMove(1, 0));
        s.apply(Action::GridMove(1, 0)); // passa da borda: próxima página
        assert_eq!(s.position().0, 6);
        assert_eq!(s.gallery_page().page, 1);
        s.apply(Action::GridMove(0, -1));
        s.apply(Action::GridMove(0, -1));
        s.apply(Action::GridMove(0, -1)); // acima da primeira linha: fica
        assert_eq!(s.position().0, 0);
        s.apply(Action::GridEnd);
        assert_eq!(s.position().0, 12);
        assert_eq!(s.gallery_page().items.len(), 1);
        s.apply(Action::GridPage(-1));
        assert_eq!(s.position().0, 6);
        s.apply(Action::SelectPosition(2));
        s.apply(Action::OpenSelected);
        assert!(!s.in_gallery() && s.gallery_back_pending());
        assert_eq!(s.position().0, 2);
    }

    #[test]
    fn filtros_de_avaliacao_e_tipo() {
        let mut s = abc();
        // a: favorito; b: excluído e contador; c: sem avaliação
        s.toggle_status(Status::Selecionado);
        s.apply(Action::Next);
        s.toggle_status(Status::Excluir);
        s.apply(Action::ToggleTagNamed(TAG_CONTADOR));
        s.apply(Action::Next);
        assert_eq!(s.current_name(), Some("c.webm"));

        s.apply(Action::CycleRatingFilter); // favoritos: vai para o a
        assert_eq!(s.filters().rating, RatingFilter::Selected);
        assert_eq!(s.current_name(), Some("a.mp4"));
        assert_eq!(s.position(), (0, 1));
        assert_eq!(s.count_with(|f| f.rating = RatingFilter::Unrated), 1);

        s.apply(Action::SetRatingFilter(RatingFilter::Unrated));
        assert_eq!(s.current_name(), Some("c.webm"));
        // Marcado, sai do filtro mas continua na tela (fora da galeria)
        s.toggle_status(Status::Selecionado);
        assert_eq!(s.current_name(), Some("c.webm"));
        assert!(!s.current_visible());
        assert_eq!(s.position().1, 0);
        // Mas trocar para um filtro sem nenhum vídeo deixa a tela sem vídeo
        s.apply(Action::SetRatingFilter(RatingFilter::Selected));
        s.apply(Action::SetRatingFilter(RatingFilter::Unrated));
        assert_eq!(s.current_name(), None);
        s.apply(Action::Next); // sem vídeos no filtro, continua sem
        assert_eq!(s.current_name(), None);
        s.apply(Action::SetRatingFilter(RatingFilter::All));
        assert_eq!(s.current_name(), Some("a.mp4"));

        s.apply(Action::ClearFilters);
        s.apply(Action::CycleKindFilter); // fundos
        s.apply(Action::CycleKindFilter); // contadores
        assert_eq!(s.filters().kind, KindFilter::Counters);
        assert_eq!(s.current_name(), Some("b.mov"));
        assert_eq!(s.count_with(|f| f.kind = KindFilter::Backgrounds), 2);
        s.apply(Action::CycleKindFilter); // volta a todos
        assert_eq!(s.filters().kind, KindFilter::All);
        assert!(!s.filters().is_active());
    }

    #[test]
    fn galeria_pula_o_marcado_que_sai_do_filtro() {
        let mut s = abc();
        s.apply(Action::ToggleGallery);
        s.apply(Action::SetRatingFilter(RatingFilter::Unrated));
        s.apply(Action::ToggleStatus(Status::Excluir)); // a sai
        assert_eq!(s.current_name(), Some("b.mov"));
        assert_eq!(s.position(), (0, 2));
    }

    #[test]
    fn letra_preta_vale_so_para_o_video_e_grava() {
        let (mut s, store) = with(ABC);
        assert!(s.current_look().lyrics_white);
        s.apply(Action::ToggleTagNamed(TAG_LETRA_PRETA));
        assert!(!s.current_look().lyrics_white);
        s.apply(Action::Next);
        assert!(s.current_look().lyrics_white); // os outros continuam com letra branca
        let saved = store.last_saved().unwrap();
        assert_eq!(saved.mark("a.mp4").tags, vec![TAG_LETRA_PRETA]);
    }

    #[test]
    /// A cópia (Shift+C, Shift+S) herda as marcações do original, gravadas
    /// pelo mesmo caminho das outras.
    fn copia_herda_as_marcacoes() {
        let (mut s, store) = with(ABC);
        s.apply(Action::ToggleStatus(Status::Selecionado));
        s.apply(Action::ToggleTagNamed(TAG_ESCURECER));
        s.copy_mark("a.mp4", "a-leve.mp4").unwrap();
        let saved = store.last_saved().unwrap();
        assert_eq!(saved.mark("a-leve.mp4"), saved.mark("a.mp4"));
        assert_eq!(
            s.curation().mark("a-leve.mp4").status,
            Some(Status::Selecionado)
        );
    }

    #[test]
    /// Sem conseguir gravar, a marcação não muda e o erro aparece; a
    /// próxima gravação que der certo apaga o erro.
    fn gravacao_que_falha_nao_marca() {
        let store = Arc::new(Memory::default().folder("pasta", ABC).failing());
        let mut s = AppState::open(store, "pasta".into()).unwrap();
        s.apply(Action::ToggleStatus(Status::Selecionado));
        assert_eq!(s.current_mark().status, None);
        assert!(s.error().unwrap().contains("disco cheio"));
        assert!(s.copy_mark("a.mp4", "a-leve.mp4").is_err());
        s.apply(Action::NextLyricsEffect);
        assert!(s.error().unwrap().contains("estilo"));
    }

    #[test]
    /// Esc na galeria: volta ao vídeo; no vídeo aberto pela galeria, volta
    /// a ela.
    fn esc_volta_pela_galeria() {
        let mut s = abc();
        assert!(!s.gallery_back_pending());
        s.apply(Action::ToggleGallery);
        assert!(s.gallery_back_pending());
        s.gallery_back();
        assert!(!s.in_gallery() && !s.gallery_back_pending());
        s.apply(Action::ToggleGallery);
        s.apply(Action::OpenSelected);
        assert!(!s.in_gallery() && s.gallery_back_pending());
        s.gallery_back();
        assert!(s.in_gallery());
    }

    #[test]
    fn modo_de_exibicao_cicla() {
        let mut m = DisplayMode::Full;
        m = m.next();
        assert_eq!(m, DisplayMode::Indicators);
        m = m.next();
        assert_eq!(m, DisplayMode::VideoOnly);
        assert_eq!(m.next(), DisplayMode::Full);
    }
}
