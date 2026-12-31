//! A galeria em funcionamento (g): os quadrinhos tocando as prévias da
//! página, a geração das que faltam e as medidas dos vídeos (para a taxa de
//! bits). O [`AppState`] diz qual é a página; aqui ficam os recursos que a
//! desenham.

use crate::ffmpeg::Probe;
use crate::gallery::{Gallery, PreviewJob, Probes};
use crate::jobs::Failures;
use crate::settings::BitrateAlert;
use crate::state::AppState;
use crate::video_info::VideoInfo;
use crate::view;
use eframe::egui;

pub struct GalleryRuntime {
    /// Quadrinhos tocando, enquanto a galeria está aberta.
    cells: Option<Gallery>,
    /// Geração das prévias que faltam e o último erro dela.
    job: Option<PreviewJob>,
    error: Option<String>,
    /// Largura (em pixels) dos quadrinhos na janela condutora.
    cell_px: f32,
    /// Medidas dos vídeos da pasta (para a taxa de bits na galeria).
    probes: Option<Probes>,
}

impl Default for GalleryRuntime {
    fn default() -> Self {
        GalleryRuntime {
            cells: None,
            job: None,
            error: None,
            // Até a janela condutora medir os quadrinhos: o tamanho das prévias
            cell_px: 480.0,
            probes: None,
        }
    }
}

impl GalleryRuntime {
    /// A pasta foi lida de novo: os quadrinhos, as prévias e as medidas são
    /// refeitos quando a galeria precisar.
    pub fn forget(&mut self) {
        self.cells = None;
        self.job = None;
        self.probes = None;
    }

    /// Solta as prévias abertas (a lixeira vai apagar arquivos).
    pub fn release(&mut self) {
        self.cells = None;
    }

    /// (bytes, medidas do ffprobe) do vídeo `name`, se já medido.
    pub fn probe(&self, name: &str) -> Option<(u64, Probe)> {
        self.probes.as_ref()?.get(name)
    }

    /// Abre ou fecha os quadrinhos, gera as prévias que faltam e mantém
    /// tocando os da página atual. `driver`: esta é a janela condutora (a do
    /// projetor, ao projetar), de onde vem o tamanho dos quadrinhos.
    /// `purging`: a lixeira está rodando.
    pub fn sync(&mut self, ctx: &egui::Context, state: &AppState, purging: bool, driver: bool) {
        if !state.has_folder() {
            return;
        }
        let dir = state.video_dir().to_path_buf();
        if let Some(job) = &self.job {
            let ready = job.take_ready();
            if let Some(g) = self.cells.as_mut().filter(|g| g.dir == job.dir) {
                for name in ready {
                    g.mark_ready(name);
                }
            }
            if let Some(failed) = job.finished() {
                self.error = failure_message(&failed);
                self.job = None;
            }
        }
        // Os quadrinhos seguram as prévias abertas enquanto os excluídos vão
        // para a lixeira
        if !state.in_gallery() || purging {
            self.cells = None;
            return;
        }
        if self.cells.as_ref().is_none_or(|g| g.dir != dir) {
            let names = state.video_names();
            self.cells = Some(Gallery::new(&dir, names));
            if self.job.is_none() {
                // Vídeos apagados à mão deixam a prévia para trás
                crate::gallery::remove_orphan_previews(&dir);
                self.error = None;
                self.job = PreviewJob::start_missing(&dir, names);
            }
        }
        if self.probes.as_ref().is_none_or(|d| d.dir != dir) {
            let ctx = ctx.clone();
            self.probes = Some(Probes::start(&dir, state.video_names(), move || {
                ctx.request_repaint_of(egui::ViewportId::ROOT)
            }));
        }
        if driver {
            let (cols, rows) = state.grid();
            let area = view::gallery_area(ctx.content_rect(), state.display_mode());
            if let Some(cell) = view::grid_cells(area, cols, rows).first() {
                self.cell_px = cell.width() * ctx.pixels_per_point();
            }
        }
        let wanted: Vec<(String, bool)> = state
            .gallery_page()
            .items
            .into_iter()
            .map(|(_, name)| {
                let slow = state.video(&name).look.speed < 1.0;
                (name, slow)
            })
            .collect();
        let size = Gallery::decode_size(self.cell_px);
        if let Some(g) = self.cells.as_mut() {
            g.sync(ctx, &wanted, size);
        }
    }

    /// A página atual da galeria, para desenhar (se ela estiver aberta).
    pub fn view(&self, state: &AppState, alert: BitrateAlert) -> Option<view::GalleryView> {
        let g = self.cells.as_ref()?;
        let page = state.gallery_page();
        let generating = self.job.as_ref().map(|j| j.progress());
        let cells = page
            .items
            .into_iter()
            .map(|(pos, name)| {
                let video = state.video(&name);
                view::GalleryCell {
                    pos,
                    heavy: self
                        .probe(&name)
                        .and_then(|(bytes, p)| VideoInfo::measured(p, Some(bytes), alert).heavy()),
                    audio: video.sound() == Some(true),
                    loop_cut: video.loop_cut.is_cut(),
                    texture: g.texture(&name),
                    pending: !g.is_ready(&name) && generating.is_some(),
                    look: video.look,
                    mark: video.mark.clone(),
                    name,
                }
            })
            .collect();
        Some(view::GalleryView {
            cells,
            page: page.page,
            pages: page.pages,
            generating,
            error: self.error.clone(),
        })
    }
}

/// O aviso das prévias que falharam (um nome vazio: a geração toda falhou).
fn failure_message(failed: &Failures) -> Option<String> {
    let (name, e) = failed.first()?;
    Some(if name.is_empty() {
        e.clone()
    } else {
        format!("{} prévia(s) falharam (ex.: {}: {})", failed.len(), name, e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aviso_das_previas_que_falharam() {
        assert_eq!(failure_message(&Vec::new()), None);
        let one = vec![("a.mp4".to_string(), "sem ffmpeg".to_string())];
        assert_eq!(
            failure_message(&one).unwrap(),
            "1 prévia(s) falharam (ex.: a.mp4: sem ffmpeg)"
        );
        let all = vec![(String::new(), "pasta sem permissão".to_string())];
        assert_eq!(failure_message(&all).unwrap(), "pasta sem permissão");
    }
}
