//! Filtros da lista de vídeos: avaliação (a) e tipo (t), pelas marcações;
//! emenda do loop (l) e cor, pela análise; e a busca pelo nome (/). Todos se
//! combinam (E) num [`FilterSet`]: um vídeo aparece se passa em todos.

use crate::analysis::LoopCut;
use crate::curation::{Mark, Status, TAG_CONTADOR};

/// Os filtros ligados. Um vídeo aparece se passa em todos.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct FilterSet {
    pub rating: RatingFilter,
    pub kind: KindFilter,
    pub loop_: LoopFilter,
    /// Grupo de cor (ver `analysis::colors`).
    pub color: Option<String>,
    /// Busca pelo nome: o texto digitado, sem ligar para maiúsculas e
    /// acentos. Nunca vazio (ver [`FilterSet::set_name`]).
    name: Option<String>,
}

/// O que os filtros olham num vídeo.
pub struct Video<'a> {
    pub name: &'a str,
    pub mark: &'a Mark,
    pub loop_cut: LoopCut,
    /// Grupo de cor, se o vídeo já foi analisado.
    pub family: Option<&'a str>,
}

impl FilterSet {
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Liga a busca pelo nome; só espaços (ou nada) desliga.
    pub fn set_name(&mut self, text: Option<String>) {
        self.name = text.filter(|t| !t.trim().is_empty());
    }

    pub fn passes(&self, video: &Video) -> bool {
        self.name
            .as_ref()
            .is_none_or(|n| fold(video.name).contains(&fold(n)))
            && self.rating.passes(video.mark)
            && self.kind.passes(video.mark)
            && self.loop_.passes(video.loop_cut)
            && self
                .color
                .as_deref()
                .is_none_or(|c| video.family == Some(c))
    }

    /// Algum filtro ligado.
    pub fn is_active(&self) -> bool {
        *self != FilterSet::default()
    }

    /// Os filtros ligados, para mostrar: (rótulo, valor). Só a cor e a busca
    /// têm rótulo; os outros valores se explicam sozinhos.
    pub fn active(&self) -> Vec<(Option<&'static str>, String)> {
        let mut active = Vec::new();
        if self.rating != RatingFilter::All {
            active.push((None, self.rating.label().to_string()));
        }
        if self.kind != KindFilter::All {
            active.push((None, self.kind.label().to_string()));
        }
        if self.loop_ != LoopFilter::All {
            active.push((None, self.loop_.label().to_string()));
        }
        if let Some(group) = &self.color {
            active.push((Some("Cor:"), group.clone()));
        }
        if let Some(name) = &self.name {
            active.push((Some("Nome:"), name.clone()));
        }
        active
    }

    /// O aviso de um filtro trocado, com `total` vídeos passando:
    /// "Favoritos · Fundos · Cor: Azul (12 vídeos)" ou "Todos os vídeos (78)".
    pub fn summary(&self, total: usize) -> String {
        if !self.is_active() {
            return format!("Todos os vídeos ({})", total);
        }
        let parts: Vec<String> = self
            .active()
            .into_iter()
            .map(|(label, value)| match label {
                Some(label) => format!("{label} {value}"),
                None => value,
            })
            .collect();
        match total {
            0 => format!("{}: nenhum vídeo", parts.join(" · ")),
            1 => format!("{} (1 vídeo)", parts.join(" · ")),
            n => format!("{} ({} vídeos)", parts.join(" · "), n),
        }
    }

    /// Tira o filtro de cor se o grupo dele não está em `groups` (a pasta foi
    /// recarregada ou analisada de novo). Diz se tirou.
    pub fn drop_missing_color(&mut self, groups: &[(String, usize)]) -> bool {
        let missing = self
            .color
            .as_ref()
            .is_some_and(|c| !groups.iter().any(|(g, _)| g == c));
        if missing {
            self.color = None;
        }
        missing
    }
}

/// Texto para comparar nomes sem ligar para maiúsculas e acentos: "Música"
/// e "musica" ficam iguais.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Filtro pela avaliação (favoritado ou marcado para excluir).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RatingFilter {
    #[default]
    All,
    Selected,
    Excluded,
    /// Nem favoritado nem marcado para excluir.
    Unrated,
}

impl RatingFilter {
    pub const ALL: [RatingFilter; 4] = [
        RatingFilter::All,
        RatingFilter::Selected,
        RatingFilter::Excluded,
        RatingFilter::Unrated,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RatingFilter::All => "Todos",
            RatingFilter::Selected => "Favoritos",
            RatingFilter::Excluded => "Excluídos",
            RatingFilter::Unrated => "Não avaliados",
        }
    }

    pub fn passes(self, mark: &Mark) -> bool {
        match self {
            RatingFilter::All => true,
            RatingFilter::Selected => mark.status == Some(Status::Selecionado),
            RatingFilter::Excluded => mark.status == Some(Status::Excluir),
            RatingFilter::Unrated => mark.status.is_none(),
        }
    }
}

/// Filtro pelo tipo: fundos (a maioria) ou contadores (tag "contador").
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum KindFilter {
    #[default]
    All,
    Backgrounds,
    Counters,
}

impl KindFilter {
    pub const ALL: [KindFilter; 3] = [
        KindFilter::All,
        KindFilter::Backgrounds,
        KindFilter::Counters,
    ];

    pub fn label(self) -> &'static str {
        match self {
            KindFilter::All => "Todos",
            KindFilter::Backgrounds => "Fundos",
            KindFilter::Counters => "Contadores",
        }
    }

    pub fn passes(self, mark: &Mark) -> bool {
        match self {
            KindFilter::All => true,
            KindFilter::Backgrounds => !mark.has_tag(TAG_CONTADOR),
            KindFilter::Counters => mark.has_tag(TAG_CONTADOR),
        }
    }
}

/// Filtro pela emenda do loop (medida na análise; ver `loopcut.rs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LoopFilter {
    #[default]
    All,
    /// Pulo visível na volta do loop.
    Cut,
    /// Emenda medida e sem pulo.
    Smooth,
}

impl LoopFilter {
    pub const ALL: [LoopFilter; 3] = [LoopFilter::All, LoopFilter::Cut, LoopFilter::Smooth];

    pub fn label(self) -> &'static str {
        match self {
            LoopFilter::All => "Todos",
            LoopFilter::Cut => "Loop com corte",
            LoopFilter::Smooth => "Loop sem corte",
        }
    }

    /// Um vídeo com esta volta do loop passa pelo filtro (sem medida, só
    /// em "Todos").
    pub fn passes(self, cut: LoopCut) -> bool {
        match self {
            LoopFilter::All => true,
            LoopFilter::Cut => cut.is_cut(),
            LoopFilter::Smooth => cut == LoopCut::Smooth,
        }
    }
}

/// O próximo da lista, dando a volta.
pub fn cycle<T: Copy + PartialEq>(list: &[T], current: T) -> T {
    let i = list.iter().position(|x| *x == current).unwrap_or(0);
    list[(i + 1) % list.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(status: Option<Status>, tags: &[&str]) -> Mark {
        Mark {
            status,
            tags: tags.iter().map(|t| t.to_string()).collect(),
        }
    }

    #[test]
    fn avaliacao() {
        let fav = mark(Some(Status::Selecionado), &[]);
        let exc = mark(Some(Status::Excluir), &[]);
        let none = mark(None, &[]);
        assert!(RatingFilter::Selected.passes(&fav) && !RatingFilter::Selected.passes(&exc));
        assert!(RatingFilter::Excluded.passes(&exc) && !RatingFilter::Excluded.passes(&none));
        assert!(RatingFilter::Unrated.passes(&none) && !RatingFilter::Unrated.passes(&fav));
        assert!([&fav, &exc, &none]
            .iter()
            .all(|m| RatingFilter::All.passes(m)));
    }

    #[test]
    fn tipo() {
        let counter = mark(None, &[TAG_CONTADOR]);
        let background = mark(None, &["escurecer"]);
        assert!(KindFilter::Counters.passes(&counter) && !KindFilter::Counters.passes(&background));
        assert!(
            KindFilter::Backgrounds.passes(&background)
                && !KindFilter::Backgrounds.passes(&counter)
        );
    }

    #[test]
    fn busca_sem_maiusculas_nem_acentos() {
        assert_eq!(fold("Música ÁGUA"), "musica agua");
        let mut f = FilterSet::default();
        f.set_name(Some("  ".into()));
        assert_eq!(f.name(), None);
        f.set_name(Some("CEU".into()));
        let m = mark(None, &[]);
        let video = |name| Video {
            name,
            mark: &m,
            loop_cut: LoopCut::Smooth,
            family: None,
        };
        assert!(f.passes(&video("Céu Estrelado.mp4")) && !f.passes(&video("mar.mp4")));
    }

    #[test]
    fn resumo_dos_filtros() {
        let mut f = FilterSet::default();
        assert_eq!(f.summary(78), "Todos os vídeos (78)");
        f.rating = RatingFilter::Selected;
        f.kind = KindFilter::Backgrounds;
        f.color = Some("Azul".into());
        assert_eq!(f.summary(12), "Favoritos · Fundos · Cor: Azul (12 vídeos)");
        assert_eq!(f.summary(1), "Favoritos · Fundos · Cor: Azul (1 vídeo)");
        assert_eq!(f.summary(0), "Favoritos · Fundos · Cor: Azul: nenhum vídeo");
    }

    #[test]
    fn cor_que_sumiu_sai_do_filtro() {
        let mut f = FilterSet {
            color: Some("Azul".into()),
            ..Default::default()
        };
        assert!(!f.drop_missing_color(&[("Azul".into(), 3)]));
        assert_eq!(f.color.as_deref(), Some("Azul"));
        assert!(f.drop_missing_color(&[("Verde".into(), 2)]));
        assert_eq!(f.color, None);
    }

    #[test]
    fn ciclo_da_volta() {
        assert_eq!(
            cycle(&RatingFilter::ALL, RatingFilter::Unrated),
            RatingFilter::All
        );
        assert_eq!(
            cycle(&KindFilter::ALL, KindFilter::All),
            KindFilter::Backgrounds
        );
    }
}
