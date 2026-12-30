//! O que o [`AppState`](crate::state::AppState) lê e grava: a lista de
//! vídeos da pasta, as marcações (curadoria.json), a análise e o estilo da
//! letra. O estado só fala com o disco por aqui: nos testes, um [`Memory`]
//! faz o papel da pasta, sem tocar no disco nem na configuração do usuário.

use crate::analysis::Analysis;
use crate::curation::{self, Curation};
use crate::style::{self, LyricsStyle};
use std::path::Path;

pub trait Store: Send + Sync {
    /// Os vídeos da pasta, em ordem.
    fn list_videos(&self, dir: &Path) -> Vec<String>;
    /// A pasta já tem um arquivo com este nome.
    fn exists(&self, dir: &Path, name: &str) -> bool;
    /// Tamanho do arquivo (None: não existe, ou não é um arquivo).
    fn file_size(&self, dir: &Path, name: &str) -> Option<u64>;
    /// Lê as marcações da pasta (nenhuma, se ela ainda não tem o arquivo).
    fn load_curation(&self, dir: &Path) -> Result<Curation, String>;
    /// Lê a análise da pasta, se ela já foi analisada.
    fn load_analysis(&self, dir: &Path) -> Option<Analysis>;
    /// Grava as marcações da pasta.
    fn save_curation(&self, dir: &Path, curation: &Curation) -> Result<(), String>;
    /// Grava o estilo da letra (vale para todas as pastas).
    fn save_style(&self, style: &LyricsStyle) -> Result<(), String>;
}

/// O disco de verdade.
pub struct Disk;

impl Store for Disk {
    fn list_videos(&self, dir: &Path) -> Vec<String> {
        curation::list_video_names(dir)
    }

    fn exists(&self, dir: &Path, name: &str) -> bool {
        dir.join(name).exists()
    }

    fn file_size(&self, dir: &Path, name: &str) -> Option<u64> {
        curation::file_size(dir, name)
    }

    fn load_curation(&self, dir: &Path) -> Result<Curation, String> {
        curation::load_curation(dir)
    }

    fn load_analysis(&self, dir: &Path) -> Option<Analysis> {
        Analysis::load(dir)
    }

    fn save_curation(&self, dir: &Path, curation: &Curation) -> Result<(), String> {
        curation::save_curation(dir, curation).map_err(|e| e.to_string())
    }

    fn save_style(&self, style: &LyricsStyle) -> Result<(), String> {
        style::save(style)
    }
}

/// Para os testes: as pastas com os vídeos dados e o que foi gravado.
#[cfg(test)]
#[derive(Default)]
pub struct Memory {
    folders: HashMap<PathBuf, Vec<String>>,
    analyses: HashMap<PathBuf, Analysis>,
    /// As marcações de cada pasta, como ficaram na última gravação.
    curations: Mutex<HashMap<PathBuf, Curation>>,
    saved: Mutex<Vec<Curation>>,
    fail: bool,
}

#[cfg(test)]
use std::{collections::HashMap, path::PathBuf, sync::Mutex};

#[cfg(test)]
impl Memory {
    /// Uma pasta com estes vídeos.
    pub fn folder(mut self, dir: &str, videos: &[&str]) -> Self {
        let mut names: Vec<String> = videos.iter().map(|s| s.to_string()).collect();
        names.sort();
        self.folders.insert(dir.into(), names);
        self
    }

    /// A análise já feita da pasta.
    pub fn analysis(mut self, dir: &str, analysis: Analysis) -> Self {
        self.analyses.insert(dir.into(), analysis);
        self
    }

    /// As marcações já gravadas na pasta.
    pub fn curation(self, dir: &str, curation: Curation) -> Self {
        self.curations.lock().unwrap().insert(dir.into(), curation);
        self
    }

    /// As marcações da pasta como estão gravadas.
    pub fn curation_of(&self, dir: &str) -> Curation {
        self.load_curation(Path::new(dir)).unwrap()
    }

    /// Toda gravação falha (como um disco cheio).
    pub fn failing(mut self) -> Self {
        self.fail = true;
        self
    }

    /// As marcações gravadas por último.
    pub fn last_saved(&self) -> Option<Curation> {
        self.saved.lock().unwrap().last().cloned()
    }
}

#[cfg(test)]
impl Store for Memory {
    fn list_videos(&self, dir: &Path) -> Vec<String> {
        self.folders.get(dir).cloned().unwrap_or_default()
    }

    fn exists(&self, dir: &Path, name: &str) -> bool {
        self.folders
            .get(dir)
            .is_some_and(|v| v.iter().any(|n| n == name))
    }

    /// Os vídeos da pasta têm 1 MB cada.
    fn file_size(&self, dir: &Path, name: &str) -> Option<u64> {
        self.exists(dir, name).then_some(1_000_000)
    }

    fn load_curation(&self, dir: &Path) -> Result<Curation, String> {
        Ok(self
            .curations
            .lock()
            .unwrap()
            .get(dir)
            .cloned()
            .unwrap_or_default())
    }

    fn load_analysis(&self, dir: &Path) -> Option<Analysis> {
        self.analyses.get(dir).cloned()
    }

    fn save_curation(&self, dir: &Path, curation: &Curation) -> Result<(), String> {
        if self.fail {
            return Err("disco cheio".into());
        }
        self.saved.lock().unwrap().push(curation.clone());
        self.curations
            .lock()
            .unwrap()
            .insert(dir.into(), curation.clone());
        Ok(())
    }

    fn save_style(&self, _style: &LyricsStyle) -> Result<(), String> {
        if self.fail {
            return Err("disco cheio".into());
        }
        Ok(())
    }
}
