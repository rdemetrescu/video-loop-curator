//! Qual janela está aberta sobre o vídeo, e o que cada uma guarda.

use crate::view::{self, Win};

/// As janelas sobre o vídeo: qual está aberta e o estado de cada uma.
#[derive(Default)]
pub(super) struct Panels {
    /// A janela aberta: só uma por vez, para as teclas (↑ ↓, números, texto)
    /// terem um dono só. A de atalhos (`help`) e a pergunta da análise
    /// (`Core::analysis_prompt`) ficam fora desta regra.
    pub(super) open: Option<Win>,
    /// A aba escolhida nas configurações.
    pub(super) settings_tab: view::SettingsTab,
    /// Janela de atalhos (? ou F1). Abre por cima da que estiver aberta, e o
    /// Esc a fecha primeiro. Abrir outra janela a fecha (`close_all`).
    pub(super) help: bool,
    /// Busca e frase de teste da janela de fonte.
    pub(super) font_ui: view::FontPanelUi,
    /// Rolar a lista até a fonte atual (ao abrir, assim que houver catálogo).
    pub(super) font_scroll: bool,
    /// Pôr o cursor no editor de texto no próximo quadro (ao abrir com t e).
    pub(super) focus_text: bool,
    /// Texto em edição na janela de texto: só vai para a tela com Ctrl+S;
    /// fechar de outro jeito descarta.
    pub(super) text_draft: Option<String>,
    /// O que a janela de apagar vai apagar: calculado ao abrir e de novo
    /// depois de cada marcação, não a cada quadro (consulta o disco para cada
    /// vídeo).
    pub(super) purge_plan: Option<crate::curation::PurgePlan>,
}

impl Panels {
    pub(super) fn is_open(&self, win: Win) -> bool {
        self.open == Some(win)
    }

    /// Abre ou fecha a janela `win`. Abrir fecha a outra. Devolve se ela
    /// ficou aberta.
    pub(super) fn toggle(&mut self, win: Win) -> bool {
        let open = !self.is_open(win);
        self.close_all();
        self.open = open.then_some(win);
        open
    }

    pub(super) fn close_all(&mut self) {
        self.open = None;
        self.help = false;
    }
}
