//! O que o [`AppState`](crate::state::AppState) lê e grava: a lista de
//! vídeos da pasta, as marcações (curadoria.json) e o estilo da letra. O
//! estado só fala com o disco por aqui: nos testes, um [`Memory`] faz o papel
//! da pasta, sem tocar no disco nem na configuração do usuário.

use crate::curation::{self, Curation};
use crate::style::{self, LyricsStyle};
use std::path::Path;

pub trait Store: Send + Sync {
    /// Os vídeos da pasta, em ordem.
    fn list_videos(&self, dir: &Path) -> Vec<String>;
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
    folders: std::collections::HashMap<std::path::PathBuf, Vec<String>>,
    saved: std::sync::Mutex<Vec<Curation>>,
    fail: bool,
}

#[cfg(test)]
impl Memory {
    /// Uma pasta com estes vídeos.
    pub fn folder(mut self, dir: &str, videos: &[&str]) -> Self {
        let mut names: Vec<String> = videos.iter().map(|s| s.to_string()).collect();
        names.sort();
        self.folders.insert(dir.into(), names);
        self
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

    fn save_curation(&self, _dir: &Path, curation: &Curation) -> Result<(), String> {
        if self.fail {
            return Err("disco cheio".into());
        }
        self.saved.lock().unwrap().push(curation.clone());
        Ok(())
    }

    fn save_style(&self, _style: &LyricsStyle) -> Result<(), String> {
        if self.fail {
            return Err("disco cheio".into());
        }
        Ok(())
    }
}
