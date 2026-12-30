//! Os atalhos: cada tecla do app escrita uma vez só. O teclado pergunta a
//! esta tabela o que uma tecla faz ([`action_for`]); a janela de atalhos
//! (? ou F1), o --help, o rodapé, os botões da barra e o menu t perguntam
//! qual é a tecla de uma ação ([`key_for`]).
//!
//! As teclas próprias de cada janela (a, t, l nos filtros; 1 a 9 nos
//! monitores...) ficam em [`WINDOW_KEYS`]: cada janela as mostra (pedindo
//! a [`key_for`]), e não entram na lista de atalhos.

use super::Win;
use crate::action::Action;
use crate::curation::Status;
use crate::state::{TAG_CONTADOR, TAG_DEVAGAR, TAG_ESCURECER, TAG_LETRA_PRETA};
use eframe::egui::{Key, Modifiers};

/// Onde vale um atalho.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// Só no vídeo (fora da galeria).
    Video,
    /// Só na galeria.
    Gallery,
    /// No vídeo e na galeria (nenhuma janela aberta).
    Main,
    /// Também com uma janela aberta (os atalhos com Ctrl e o ?).
    Everywhere,
    /// Depois do t (o menu de texto).
    TextMenu,
    /// Só com esta janela aberta (as teclas dela).
    Window(Win),
}

/// Onde estão as teclas agora.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Video,
    Gallery,
    /// Com esta janela aberta.
    Window(Win),
    TextMenu,
}

impl Scope {
    fn covers(self, place: Place) -> bool {
        match self {
            Scope::Video => place == Place::Video,
            Scope::Gallery => place == Place::Gallery,
            Scope::Main => matches!(place, Place::Video | Place::Gallery),
            Scope::Everywhere => place != Place::TextMenu,
            Scope::TextMenu => place == Place::TextMenu,
            Scope::Window(win) => place == Place::Window(win),
        }
    }
}

/// Os modificadores de uma tecla. Alt nunca vale; Ctrl, só quando pedido.
/// `shift: None` é "com ou sem Shift": segurar o Shift não muda nada.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mods {
    ctrl: bool,
    shift: Option<bool>,
}

const ANY: Mods = Mods {
    ctrl: false,
    shift: None,
};
const PLAIN: Mods = Mods {
    ctrl: false,
    shift: Some(false),
};
const SHIFT: Mods = Mods {
    ctrl: false,
    shift: Some(true),
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: Some(false),
};
/// Ctrl com ou sem Shift (o + pede Shift em muitos teclados).
const CTRL_ANY: Mods = Mods {
    ctrl: true,
    shift: None,
};

impl Mods {
    fn matches(self, m: Modifiers) -> bool {
        let ctrl = m.ctrl || m.command || m.mac_cmd;
        !m.alt && ctrl == self.ctrl && self.shift.is_none_or(|s| s == m.shift)
    }

    #[cfg(test)]
    fn overlaps(self, other: Mods) -> bool {
        self.ctrl == other.ctrl
            && match (self.shift, other.shift) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }
}

/// Uma tecla ligada a uma ação.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    key: Key,
    mods: Mods,
    action: Action,
    /// Segurada, repete (só as setas e PgUp/PgDn).
    repeats: bool,
    /// Aparece na ajuda e no rodapé; os apelidos (Shift+/ para o ?, = para
    /// o +) valem, mas não aparecem.
    shown: bool,
}

const fn bind(key: Key, mods: Mods, action: Action) -> Binding {
    Binding {
        key,
        mods,
        action,
        repeats: false,
        shown: true,
    }
}

impl Binding {
    const fn repeating(mut self) -> Self {
        self.repeats = true;
        self
    }

    const fn hidden(mut self) -> Self {
        self.shown = false;
        self
    }

    /// A tecla como se aperta: letra minúscula é a tecla sozinha (com Ctrl
    /// ou Shift, maiúscula: Ctrl+O, Shift+C).
    fn label(&self) -> String {
        let shift = self.mods.shift == Some(true);
        let name = match self.key {
            Key::ArrowLeft => "←".to_string(),
            Key::ArrowRight => "→".to_string(),
            Key::ArrowUp => "↑".to_string(),
            Key::ArrowDown => "↓".to_string(),
            Key::Space => "Espaço".to_string(),
            Key::PageDown => "PgDn".to_string(),
            Key::PageUp => "PgUp".to_string(),
            Key::Escape => "Esc".to_string(),
            Key::Minus => "−".to_string(),
            key => {
                let name = key.symbol_or_name();
                if name.chars().count() == 1 && !shift && !self.mods.ctrl {
                    name.to_lowercase()
                } else {
                    name.to_string()
                }
            }
        };
        let ctrl = if self.mods.ctrl { "Ctrl+" } else { "" };
        let shift = if shift { "Shift+" } else { "" };
        format!("{ctrl}{shift}{name}")
    }
}

/// Teclas que mexem nos arquivos: a ajuda as pinta de verde (gravam
/// arquivos novos) ou de vermelho (apagam).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Files {
    #[default]
    None,
    Creates,
    Deletes,
}

/// Uma linha da lista de atalhos.
#[derive(Debug)]
pub struct Shortcut {
    scope: Scope,
    bindings: &'static [Binding],
    /// As teclas como aparecem, quando não são as das ligações ("Setas"),
    /// ou as de uma linha só de ajuda (Shift segurado, Tab, cliques).
    label: Option<&'static [&'static str]>,
    pub description: &'static str,
    pub files: Files,
}

const fn row(scope: Scope, bindings: &'static [Binding], description: &'static str) -> Shortcut {
    Shortcut {
        scope,
        bindings,
        label: None,
        description,
        files: Files::None,
    }
}

/// Linha só de ajuda: não liga tecla nenhuma (o egui cuida do Tab, o Shift
/// segurado é lido na hora, os cliques são do mouse).
const fn note(label: &'static [&'static str], description: &'static str) -> Shortcut {
    Shortcut {
        scope: Scope::Main,
        bindings: &[],
        label: Some(label),
        description,
        files: Files::None,
    }
}

impl Shortcut {
    const fn files(mut self, files: Files) -> Self {
        self.files = files;
        self
    }

    const fn labeled(mut self, label: &'static [&'static str]) -> Self {
        self.label = Some(label);
        self
    }

    /// O que a linha faz (a ação da primeira tecla).
    pub fn action(&self) -> Option<Action> {
        self.bindings.first().map(|b| b.action)
    }

    /// As teclas, como aparecem na ajuda.
    pub fn keys(&self) -> Vec<String> {
        match self.label {
            Some(label) => label.iter().map(|s| s.to_string()).collect(),
            None => self
                .bindings
                .iter()
                .filter(|b| b.shown)
                .map(Binding::label)
                .collect(),
        }
    }
}

/// Uma seção da lista de atalhos.
pub struct Section {
    pub title: &'static str,
    pub shortcuts: &'static [Shortcut],
}

impl Section {
    /// Tem teclas que gravam ou apagam arquivos (a ajuda põe a legenda).
    pub fn touches_files(&self) -> bool {
        self.shortcuts.iter().any(|s| s.files != Files::None)
    }
}

use Scope::*;

/// Todos os atalhos, por assunto: a janela de atalhos (? ou F1) e o --help
/// mostram esta lista.
pub const SECTIONS: &[Section] = &[
    Section {
        title: "Vídeos e marcações",
        shortcuts: &[
            row(
                Video,
                &[
                    bind(Key::ArrowLeft, ANY, Action::Prev).repeating(),
                    bind(Key::ArrowRight, ANY, Action::Next).repeating(),
                ],
                "Trocar de vídeo",
            ),
            row(
                Main,
                &[bind(
                    Key::Space,
                    ANY,
                    Action::ToggleStatus(Status::Selecionado),
                )],
                "Selecionar (favorito)",
            ),
            row(
                Main,
                &[bind(Key::X, PLAIN, Action::ToggleStatus(Status::Excluir))],
                "Marcar para excluir",
            ),
            row(
                Main,
                &[bind(Key::E, ANY, Action::ToggleTagNamed(TAG_ESCURECER))],
                "Tag escurecer",
            ),
            row(
                Main,
                &[bind(Key::D, ANY, Action::ToggleTagNamed(TAG_DEVAGAR))],
                "Tag devagar",
            ),
            row(
                Main,
                &[bind(Key::C, PLAIN, Action::ToggleTagNamed(TAG_CONTADOR))],
                "Tag contador",
            ),
            row(
                Main,
                &[bind(Key::B, ANY, Action::ToggleTagNamed(TAG_LETRA_PRETA))],
                "Tag letra-preta (letra preta neste vídeo)",
            ),
            row(
                Main,
                &[bind(Key::F, PLAIN, Action::ToggleFilterPanel)],
                "Filtros (com a janela aberta, ← → trocam o vídeo e g abre a galeria)",
            ),
            row(
                Main,
                &[bind(Key::Slash, PLAIN, Action::StartSearch)],
                "Buscar pelo nome",
            ),
            row(
                Main,
                &[bind(Key::F, SHIFT, Action::ClearFilters)],
                "Desligar todos os filtros (e a busca)",
            ),
            row(
                Everywhere,
                &[bind(Key::O, CTRL, Action::ChangeFolder)],
                "Trocar a pasta dos vídeos",
            ),
            row(
                Everywhere,
                &[bind(Key::Comma, CTRL, Action::ToggleSettingsPanel)],
                "Configurações",
            ),
        ],
    },
    Section {
        title: "Arquivos",
        shortcuts: &[
            row(
                Main,
                &[bind(Key::C, SHIFT, Action::Compress)],
                "Gravar uma cópia mais leve do vídeo",
            )
            .files(Files::Creates),
            row(
                Main,
                &[bind(Key::S, SHIFT, Action::Mute)],
                "Gravar uma cópia sem som do vídeo",
            )
            .files(Files::Creates),
            row(
                Main,
                &[bind(Key::X, SHIFT, Action::TogglePurgePanel)],
                "Apagar os excluídos (vão para a lixeira)",
            )
            .files(Files::Deletes),
        ],
    },
    Section {
        title: "Letra e slides",
        shortcuts: &[
            row(
                Video,
                &[
                    bind(Key::ArrowUp, ANY, Action::NextLyricsEffect),
                    bind(Key::ArrowDown, ANY, Action::PrevLyricsEffect),
                ],
                "Estilo da letra: normal, sombra, borda",
            ),
            row(
                Main,
                &[bind(Key::L, ANY, Action::ToggleLyrics)],
                "Esconder / mostrar a letra",
            ),
            row(
                Main,
                &[bind(Key::T, PLAIN, Action::OpenTextMenu)],
                "Menu de texto: editar, fonte, slides, temporizador",
            ),
            // Passador de slides sem fio (manda PageDown / PageUp)
            row(
                Video,
                &[
                    bind(Key::PageDown, ANY, Action::NextSlide).repeating(),
                    bind(Key::PageUp, ANY, Action::PrevSlide).repeating(),
                ],
                "Próximo / anterior slide",
            ),
        ],
    },
    Section {
        title: "Tela e projeção",
        shortcuts: &[
            row(
                Main,
                &[bind(Key::H, ANY, Action::CycleDisplayMode)],
                "Modo de exibição: tudo, só indicadores, só vídeo",
            ),
            note(
                &["Shift"],
                "Segurado: espia os indicadores nos modos discretos",
            ),
            row(
                Main,
                &[bind(Key::S, PLAIN, Action::ToggleFill)],
                "Preencher a tela / tamanho original",
            ),
            row(
                Main,
                &[bind(Key::P, ANY, Action::ToggleProgress)],
                "Barra de progresso",
            ),
            row(
                Main,
                &[bind(Key::J, ANY, Action::PlaySeam)],
                "Tocar a emenda do loop",
            ),
            row(
                Main,
                &[bind(Key::M, ANY, Action::ToggleMonitorPanel)],
                "Monitores da projeção",
            ),
            row(
                Main,
                &[bind(Key::F11, ANY, Action::ToggleProjection)],
                "Projetar / parar",
            ),
            row(
                Main,
                &[bind(Key::V, ANY, Action::ToggleSimulation)],
                "Ver como na tela simulada / na tela real",
            ),
            row(
                Main,
                &[bind(Key::R, ANY, Action::ToggleSimulatedSize)],
                "Tela simulada: o maior possível / tamanho real",
            ),
            row(
                Everywhere,
                &[bind(Key::M, CTRL, Action::ToggleIdentify)],
                "Diagnóstico das telas",
            ),
            row(
                Main,
                &[bind(Key::Escape, ANY, Action::Escape)],
                "Voltar um passo (fecha a janela aberta, sai da galeria...)",
            ),
            note(
                &["Tab", "Shift+Tab"],
                "Nas janelas: de um controle a outro (setas trocam a escolha)",
            ),
            // ? é Shift+/ no teclado brasileiro
            row(
                Everywhere,
                &[
                    bind(Key::Questionmark, ANY, Action::ToggleHelpPanel),
                    bind(Key::F1, ANY, Action::ToggleHelpPanel),
                    bind(Key::Slash, SHIFT, Action::ToggleHelpPanel).hidden(),
                ],
                "Esta lista de atalhos",
            ),
        ],
    },
    Section {
        title: "Galeria",
        shortcuts: &[
            row(
                Main,
                &[bind(Key::G, ANY, Action::ToggleGallery)],
                "Abrir / fechar a galeria",
            ),
            row(
                Gallery,
                &[
                    bind(Key::ArrowLeft, ANY, Action::GridMove(-1, 0)).repeating(),
                    bind(Key::ArrowRight, ANY, Action::GridMove(1, 0)).repeating(),
                    bind(Key::ArrowUp, ANY, Action::GridMove(0, -1)).repeating(),
                    bind(Key::ArrowDown, ANY, Action::GridMove(0, 1)).repeating(),
                ],
                "Escolher o vídeo",
            )
            .labeled(&["Setas"]),
            row(
                Gallery,
                &[bind(Key::Enter, ANY, Action::OpenSelected)],
                "Abrir o vídeo escolhido",
            ),
            row(
                Gallery,
                &[
                    bind(Key::PageUp, ANY, Action::GridPage(-1)).repeating(),
                    bind(Key::PageDown, ANY, Action::GridPage(1)).repeating(),
                ],
                "Página anterior / seguinte",
            ),
            row(
                Gallery,
                &[
                    bind(Key::Home, ANY, Action::GridHome),
                    bind(Key::End, ANY, Action::GridEnd),
                ],
                "Primeiro / último vídeo",
            ),
            // Com Ctrl, como o zoom dos navegadores (e repete, segurado)
            row(
                Gallery,
                &[
                    bind(Key::Plus, ANY, Action::GridZoom(1)),
                    bind(Key::Equals, ANY, Action::GridZoom(1)).hidden(),
                    bind(Key::Minus, ANY, Action::GridZoom(-1)),
                    bind(Key::Plus, CTRL_ANY, Action::GridZoom(1))
                        .repeating()
                        .hidden(),
                    bind(Key::Equals, CTRL_ANY, Action::GridZoom(1))
                        .repeating()
                        .hidden(),
                    bind(Key::Minus, CTRL_ANY, Action::GridZoom(-1))
                        .repeating()
                        .hidden(),
                ],
                "Miniaturas maiores / menores (também com Ctrl)",
            ),
        ],
    },
    Section {
        title: "Mouse",
        shortcuts: &[
            note(&["Clique"], "Na galeria, escolhe o vídeo"),
            note(&["Dois cliques"], "Na galeria, abre o vídeo"),
            note(
                &["Ctrl+Clique"],
                "Mostra o vídeo no gerenciador de arquivos",
            ),
            note(
                &["Shift+Clique"],
                "Mostra os vídeos filtrados no gerenciador de arquivos",
            ),
        ],
    },
];

/// Depois do t: fora da lista de atalhos (lá, o t tem uma linha só); o
/// próprio menu mostra as opções.
pub const TEXT_MENU: &[Shortcut] = &[
    row(
        TextMenu,
        &[bind(Key::E, ANY, Action::ToggleTextPanel)],
        "Editar o texto",
    ),
    row(
        TextMenu,
        &[bind(Key::F, ANY, Action::ToggleFontPanel)],
        "Fonte",
    ),
    row(
        TextMenu,
        &[bind(Key::N, ANY, Action::NextSlide)],
        "Próximo slide",
    ),
    row(
        TextMenu,
        &[bind(Key::P, ANY, Action::PrevSlide)],
        "Slide anterior",
    ),
    row(
        TextMenu,
        &[bind(Key::T, ANY, Action::ToggleSlideTimer)],
        "Temporizador",
    ),
    row(
        TextMenu,
        &[bind(Key::I, ANY, Action::StartIntervalInput)],
        "Intervalo dos slides",
    ),
];

/// As teclas próprias das janelas (sem Ctrl nem Alt). A tecla que abre
/// uma janela também a fecha.
pub const WINDOW_KEYS: &[Shortcut] = &[
    row(
        Window(Win::Filters),
        &[bind(Key::F, PLAIN, Action::ToggleFilterPanel)],
        "Fecha os filtros",
    ),
    row(
        Window(Win::Filters),
        &[bind(Key::F, SHIFT, Action::ClearFilters)],
        "Limpa todos os filtros",
    ),
    row(
        Window(Win::Filters),
        &[bind(Key::A, PLAIN, Action::CycleRatingFilter)],
        "Avaliação",
    ),
    row(
        Window(Win::Filters),
        &[bind(Key::T, PLAIN, Action::CycleKindFilter)],
        "Tipo",
    ),
    row(
        Window(Win::Filters),
        &[bind(Key::L, PLAIN, Action::CycleLoopFilter)],
        "Emenda do loop",
    ),
    row(
        Window(Win::Monitors),
        &[bind(Key::M, PLAIN, Action::ToggleMonitorPanel)],
        "Fecha os monitores",
    ),
    row(
        Window(Win::Monitors),
        &[bind(Key::V, PLAIN, Action::ToggleSimulation)],
        "Liga e desliga a tela simulada",
    ),
    row(
        Window(Win::Monitors),
        &[bind(Key::R, PLAIN, Action::ToggleSimulatedSize)],
        "Tela simulada na projeção: o maior possível / tamanho real",
    ),
    row(
        Window(Win::Monitors),
        &[bind(Key::F11, ANY, Action::ToggleProjection)],
        "Projetar / parar a projeção",
    ),
    row(
        Window(Win::Monitors),
        &[
            bind(Key::Num1, PLAIN, Action::ToggleMonitor(1)),
            bind(Key::Num2, PLAIN, Action::ToggleMonitor(2)),
            bind(Key::Num3, PLAIN, Action::ToggleMonitor(3)),
            bind(Key::Num4, PLAIN, Action::ToggleMonitor(4)),
            bind(Key::Num5, PLAIN, Action::ToggleMonitor(5)),
            bind(Key::Num6, PLAIN, Action::ToggleMonitor(6)),
            bind(Key::Num7, PLAIN, Action::ToggleMonitor(7)),
            bind(Key::Num8, PLAIN, Action::ToggleMonitor(8)),
            bind(Key::Num9, PLAIN, Action::ToggleMonitor(9)),
        ],
        "Liga e desliga cada monitor",
    ),
    row(
        Window(Win::Purge),
        &[bind(Key::X, SHIFT, Action::TogglePurgePanel)],
        "Fecha a janela de apagar",
    ),
];

/// As linhas da lista de atalhos (a janela de atalhos, o --help, o README).
fn listed() -> impl Iterator<Item = &'static Shortcut> {
    SECTIONS.iter().flat_map(|s| s.shortcuts).chain(TEXT_MENU)
}

fn all() -> impl Iterator<Item = &'static Shortcut> {
    listed().chain(WINDOW_KEYS)
}

/// O que a tecla faz em `place` (segurada, só as que repetem).
pub fn action_for(place: Place, key: Key, m: Modifiers, repeat: bool) -> Option<Action> {
    all()
        .filter(|s| s.scope.covers(place))
        .flat_map(|s| s.bindings)
        .find(|b| b.key == key && b.mods.matches(m) && (b.repeats || !repeat))
        .map(|b| b.action)
}

/// A tecla da primeira ação que satisfaz `wanted` em `place`, como aparece
/// (e se ela mexe nos arquivos).
fn find_key(place: Place, wanted: impl Fn(&Action) -> bool) -> Option<(String, Files)> {
    all().filter(|s| s.scope.covers(place)).find_map(|s| {
        let b = s.bindings.iter().find(|b| b.shown && wanted(&b.action))?;
        let label = match s.label {
            Some(label) => label.join(" "),
            None => b.label(),
        };
        Some((label, s.files))
    })
}

/// A tecla de `action` em `place`, como aparece.
pub fn key_for(place: Place, action: Action) -> Option<(String, Files)> {
    find_key(place, |a| *a == action)
}

/// A tecla de uma tag. Tags extras (criadas no curadoria.json) não têm
/// tecla: só o botão no rodapé.
pub fn tag_key(tag: &str) -> Option<String> {
    find_key(
        Place::Video,
        |a| matches!(a, Action::ToggleTagNamed(t) if *t == tag),
    )
    .map(|k| k.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACES: [Place; 9] = [
        Place::Video,
        Place::Gallery,
        Place::TextMenu,
        Place::Window(Win::Fonts),
        Place::Window(Win::Filters),
        Place::Window(Win::Monitors),
        Place::Window(Win::Settings),
        Place::Window(Win::Text),
        Place::Window(Win::Purge),
    ];

    #[test]
    /// Nenhuma tecla vale duas coisas no mesmo lugar: uma tecla nova não
    /// rouba a de outro atalho sem querer.
    fn nenhuma_tecla_repetida() {
        let bindings: Vec<(Scope, &Binding)> = all()
            .flat_map(|s| s.bindings.iter().map(move |b| (s.scope, b)))
            .collect();
        for (i, (sa, a)) in bindings.iter().enumerate() {
            for (sb, b) in &bindings[i + 1..] {
                let same_place = PLACES.iter().any(|p| sa.covers(*p) && sb.covers(*p));
                assert!(
                    !(same_place && a.key == b.key && a.mods.overlaps(b.mods)),
                    "{} vale {:?} e {:?}",
                    a.label(),
                    a.action,
                    b.action
                );
            }
        }
    }

    #[test]
    fn rotulos_das_teclas() {
        let keys = |title: &str| -> Vec<String> {
            SECTIONS
                .iter()
                .find(|s| s.title == title)
                .unwrap()
                .shortcuts
                .iter()
                .flat_map(Shortcut::keys)
                .collect()
        };
        assert_eq!(keys("Arquivos"), ["Shift+C", "Shift+S", "Shift+X"]);
        let video = keys("Vídeos e marcações");
        for k in [
            "← →", "Espaço", "x", "e", "/", "Shift+F", "Ctrl+O", "Ctrl+,",
        ] {
            for part in k.split(' ') {
                assert!(video.iter().any(|v| v == part), "{part}: {video:?}");
            }
        }
        assert_eq!(
            key_for(Place::Gallery, Action::GridMove(1, 0)).unwrap().0,
            "Setas"
        );
        assert_eq!(
            key_for(Place::Gallery, Action::GridZoom(-1)).unwrap().0,
            "−"
        );
        assert_eq!(
            key_for(Place::Video, Action::ToggleHelpPanel).unwrap().0,
            "?"
        );
        assert_eq!(key_for(Place::TextMenu, Action::NextSlide).unwrap().0, "n");
        assert_eq!(key_for(Place::Video, Action::NextSlide).unwrap().0, "PgDn");
        assert_eq!(tag_key(TAG_ESCURECER).as_deref(), Some("e"));
        let filters = Place::Window(Win::Filters);
        assert_eq!(key_for(filters, Action::CycleKindFilter).unwrap().0, "t");
        assert_eq!(key_for(filters, Action::ClearFilters).unwrap().0, "Shift+F");
        let monitors = Place::Window(Win::Monitors);
        assert_eq!(key_for(monitors, Action::ToggleMonitor(3)).unwrap().0, "3");
        assert_eq!(tag_key("outra"), None);
    }

    #[test]
    /// Toda tecla da tabela está numa tabela de teclas do README (na
    /// primeira coluna): uma tecla nova não fica esquecida lá.
    fn readme_tem_todas_as_teclas() {
        let readme = include_str!("../../README.md");
        let tokens: Vec<&str> = readme
            .lines()
            .filter_map(|l| l.strip_prefix('|')?.split('|').next())
            .flat_map(str::split_whitespace)
            .map(|t| t.trim_matches(|c| c == '(' || c == ')'))
            .map(|t| {
                if t.ends_with("+,") {
                    t
                } else {
                    t.trim_end_matches(',')
                }
            })
            .collect();
        for s in listed().filter(|s| !s.bindings.is_empty()) {
            for k in s.keys() {
                assert!(
                    tokens.contains(&k.as_str()),
                    "{k} ({}) não está no README",
                    s.description
                );
            }
        }
    }
}
