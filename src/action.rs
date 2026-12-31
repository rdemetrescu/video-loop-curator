//! As ações que a interface manda (teclas, botões, cliques), em qualquer
//! janela. Quem as trata é a `app::session::Session`: as do vídeo atual e
//! das marcações viram operações do [`crate::state::AppState`]; as das
//! janelas, da projeção e dos slides ficam com ela. O que as janelas
//! devolvem além delas (salvar o texto, o estilo novo…) é um [`WindowEvent`],
//! que também vai para a sessão.

use crate::curation::Status;
use crate::filters::{KindFilter, LoopFilter, RatingFilter};
use crate::settings::Settings;
use crate::style::LyricsStyle;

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
    /// Filtrar pela opção de cor `i` de [`crate::state::AppState::color_options`].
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

/// Para onde vai o cursor de um campo (setas, Home, End).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorMove {
    Left,
    Right,
    Home,
    End,
}

/// O que uma janela devolveu (as que não devolvem [`Action`]s).
#[derive(Debug, Clone, PartialEq)]
pub enum WindowEvent {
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
