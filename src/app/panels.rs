//! O que está aberto sobre o vídeo (o diagnóstico das telas, a lista de
//! atalhos, uma janela, a pergunta da análise e o menu de baixo), em que
//! ordem o Esc fecha, quem fica com as teclas, e o que cada janela guarda.

use crate::view::{self, Keys, Place, Win};

/// O que está aberto sobre o vídeo e o estado de cada janela.
#[derive(Default)]
pub(super) struct Panels {
    /// Diagnóstico das telas (Ctrl+M liga, Ctrl+M ou Esc desliga): todas as
    /// janelas mostram a identificação da própria tela no lugar do vídeo, e
    /// o Esc o fecha primeiro. As teclas continuam com o que está embaixo.
    pub(super) identify: bool,
    /// A janela aberta: só uma por vez, para as teclas (↑ ↓, números, texto)
    /// terem um dono só. A de atalhos (`help`) e a pergunta da análise
    /// (`prompt`) ficam fora desta regra.
    pub(super) open: Option<Win>,
    /// A pergunta "Analisar os vídeos?" (modo "perguntar antes"), por baixo
    /// das janelas.
    pub(super) prompt: bool,
    /// O menu de baixo (t, a busca, o intervalo), mostrado em todas as
    /// janelas: a próxima tecla é dele, antes das janelas, também o Esc.
    pub(super) menu: view::Menu,
    /// A busca de antes de abrir a busca (/), para o Esc voltar a ela.
    pub(super) search_before: Option<String>,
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

    /// Pôr o cursor no editor de texto neste quadro? Só uma vez (ver
    /// `focus_text`).
    pub(super) fn take_focus_text(&mut self) -> bool {
        std::mem::take(&mut self.focus_text)
    }

    /// Rolar a lista de fontes até a atual neste quadro? Só uma vez, e só
    /// quando já há a lista (`catalog_ready`): antes disso, a marcação fica.
    pub(super) fn take_font_scroll(&mut self, catalog_ready: bool) -> bool {
        let scroll = self.font_scroll && catalog_ready;
        if scroll {
            self.font_scroll = false;
        }
        scroll
    }

    pub(super) fn close_all(&mut self) {
        self.open = None;
        self.help = false;
    }

    /// A janela de cima, que fica com as teclas: a lista de atalhos (abre
    /// por cima das outras), a janela aberta ou a pergunta da análise.
    pub(super) fn top(&self) -> Option<Win> {
        if self.help {
            Some(Win::Help)
        } else {
            self.open.or(self.prompt.then_some(Win::Prompt))
        }
    }

    /// Onde valem as teclas, com `behind` (o vídeo ou a galeria) embaixo.
    /// O menu de baixo vem antes (ver `view::input_actions`).
    pub(super) fn keys(&self, behind: Place) -> Keys {
        Keys {
            window: self.top(),
            behind,
        }
    }

    /// Esc: fecha o de cima (o diagnóstico, a lista de atalhos, a janela
    /// aberta, a pergunta). Devolve se havia o que fechar; se não, o Esc é do
    /// que está embaixo (o modo emenda, a galeria, a projeção).
    pub(super) fn escape(&mut self) -> bool {
        if self.identify {
            self.identify = false;
        } else if self.help {
            self.help = false;
        } else if self.open.is_some() {
            self.open = None;
        } else if self.prompt {
            self.prompt = false;
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_fecha_de_cima_para_baixo() {
        let mut p = Panels {
            identify: true,
            prompt: true,
            ..Default::default()
        };
        p.toggle(Win::Filters);
        p.help = true;
        assert_eq!(p.top(), Some(Win::Help));
        assert!(p.escape()); // o diagnóstico, que não fica com as teclas
        assert!(!p.identify && p.top() == Some(Win::Help));
        assert!(p.escape());
        assert_eq!(p.top(), Some(Win::Filters));
        assert!(p.escape());
        assert_eq!(p.top(), Some(Win::Prompt));
        assert!(p.escape());
        assert_eq!(p.keys(Place::Gallery), Keys::on(Place::Gallery));
        assert!(!p.escape()); // nada aberto: o Esc é do que está embaixo
    }

    #[test]
    fn abrir_uma_janela_fecha_a_outra_e_os_atalhos() {
        let mut p = Panels {
            help: true,
            ..Default::default()
        };
        assert!(p.toggle(Win::Fonts));
        assert_eq!(p.keys(Place::Video), Keys::window(Win::Fonts, Place::Video));
        assert!(p.toggle(Win::Text));
        assert!(!p.toggle(Win::Text));
        assert_eq!(p.top(), None);
    }
}
