//! O trabalho em segundo plano: a análise dos vídeos, as cópias (Shift+C,
//! Shift+S), a lixeira (Shift+X) e a vigia da pasta. Cada trabalho guarda a
//! pasta em que começou e termina nela, mesmo se outra pasta for aberta no
//! meio; [`Work::poll`] entrega o que terminou como um [`Done`], já dizendo
//! se foi na pasta aberta agora.

use crate::analysis::{AnalysisJob, AnalysisResult};
use crate::compress::{CompressJob, Kind};
use crate::curation::PurgePlan;
use crate::jobs::{Failures, Job};
use crate::watch::FolderWatch;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Chamada quando um trabalho avança ou termina (para a tela redesenhar).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Manda um arquivo para a lixeira.
pub type Trash = fn(&Path) -> Result<(), String>;

/// Um trabalho que terminou (ou, na vigia, a pasta que mudou).
pub enum Done {
    /// A análise terminou. Numa pasta que não é mais a aberta, ela já está
    /// gravada lá e é carregada quando a pasta for aberta de novo.
    Analysis { here: bool, result: AnalysisResult },
    /// A cópia terminou (ou falhou).
    Copy(Copied),
    /// Os excluídos foram para a lixeira (menos os que falharam).
    Purge(Purged),
    /// Vídeos copiados ou apagados por fora na pasta aberta: a lista nova.
    Changed {
        names: Vec<String>,
        added: usize,
        removed: usize,
    },
}

/// Uma cópia (Shift+C, Shift+S) que terminou.
pub struct Copied {
    /// Na pasta aberta agora.
    pub here: bool,
    pub kind: Kind,
    /// O vídeo original e o nome da cópia.
    pub source: String,
    pub output: String,
    /// O tamanho do original e o da cópia, em bytes (se deu para ler).
    pub sizes: (Option<u64>, Option<u64>),
    pub result: Result<(), String>,
}

/// A lixeira (Shift+X) que terminou.
pub struct Purged {
    /// Na pasta aberta agora.
    pub here: bool,
    pub dir: PathBuf,
    pub plan: PurgePlan,
    /// O vídeo atual de quando começou, para continuar nele.
    pub current: Option<String>,
    pub failures: Failures,
}

/// Os excluídos indo para a lixeira. Primeiro o mpv fecha o vídeo atual (no
/// Windows, um arquivo aberto não vai para a lixeira); depois a lixeira roda
/// numa thread, para a tela não parar.
struct Purging {
    dir: PathBuf,
    plan: PurgePlan,
    current: Option<String>,
    /// A thread da lixeira, depois que o mpv fechou o arquivo. Entrega as
    /// falhas (vídeo, erro).
    job: Option<Job<Option<Failures>>>,
}

pub struct Work {
    wake: Wake,
    trash: Trash,
    analysis: Option<AnalysisJob>,
    copy: Option<CompressJob>,
    purging: Option<Purging>,
    watch: Option<FolderWatch>,
}

impl Work {
    pub fn new(wake: Wake, trash: Trash) -> Self {
        Work {
            wake,
            trash,
            analysis: None,
            copy: None,
            purging: None,
            watch: None,
        }
    }

    fn waker(&self) -> impl Fn() + Send + Sync + 'static {
        let wake = self.wake.clone();
        move || wake()
    }

    pub fn analyzing(&self) -> bool {
        self.analysis.is_some()
    }

    /// (feitos, total) da análise rodando.
    pub fn analysis_progress(&self) -> Option<(usize, usize)> {
        self.analysis.as_ref().map(AnalysisJob::progress)
    }

    /// Começa a analisar `dir` (se nenhuma análise está rodando).
    /// `from_scratch`: todos os vídeos de novo.
    pub fn start_analysis(&mut self, dir: &Path, from_scratch: bool) {
        if self.analysis.is_none() {
            let job = AnalysisJob::start(dir.to_path_buf(), from_scratch, self.waker());
            self.analysis = Some(job);
        }
    }

    /// A cópia sendo gravada: "Comprimindo x.mp4", para pedir que espere.
    pub fn copying(&self) -> Option<String> {
        self.copy.as_ref().map(|j| j.kind.doing(&j.source))
    }

    /// Começa a gravar a cópia de `name` (o chamador vê antes se pode).
    pub fn start_copy(&mut self, kind: Kind, dir: &Path, name: &str) {
        self.copy = Some(CompressJob::start(kind, dir, name, self.waker()));
    }

    /// Mandando os excluídos para a lixeira: o vídeo e a galeria ficam
    /// parados, para não segurar os arquivos abertos.
    pub fn purging(&self) -> bool {
        self.purging.is_some()
    }

    /// Shift+X confirmado. A lixeira começa quando o mpv fechar o vídeo
    /// (veja `player_idle` em [`Work::poll`]).
    pub fn start_purge(&mut self, dir: &Path, plan: PurgePlan, current: Option<String>) {
        if self.purging.is_none() {
            self.purging = Some(Purging {
                dir: dir.to_path_buf(),
                plan,
                current,
                job: None,
            });
        }
    }

    /// Para de vigiar a pasta (ela foi trocada ou recarregada): a vigia
    /// começa de novo no próximo [`Work::poll`].
    pub fn restart_watch(&mut self) {
        self.watch = None;
    }

    /// O andamento de cada trabalho, uma linha por trabalho.
    pub fn status(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(job) = &self.copy {
            lines.push(format!(
                "{} … {:.0}%",
                job.kind.doing(&job.source),
                job.progress() * 100.0
            ));
        }
        if let Some(p) = &self.purging {
            lines.push(format!(
                "Mandando {} vídeo(s) para a lixeira…",
                p.plan.to_delete.len()
            ));
        }
        if let Some((done, total)) = self.analysis_progress() {
            lines.push(format!("Analisando os vídeos… {done} de {total}"));
        }
        lines
    }

    /// O que terminou desde a última vez. `dir` e `videos`: a pasta aberta
    /// e os vídeos dela (vazio sem pasta); `player_idle`: o mpv não está com
    /// nenhum arquivo aberto.
    pub fn poll(&mut self, dir: &Path, videos: &[String], player_idle: bool) -> Vec<Done> {
        let mut done = Vec::new();
        if let Some(result) = self.analysis.as_ref().and_then(AnalysisJob::take_result) {
            let job = self.analysis.take().unwrap();
            done.push(Done::Analysis {
                here: job.dir == dir,
                result,
            });
        }
        if !dir.as_os_str().is_empty() {
            done.extend(self.poll_watch(dir, videos));
        }
        if let Some(result) = self.copy.as_ref().and_then(CompressJob::take_result) {
            let job = self.copy.take().unwrap();
            let size = |name: &str| std::fs::metadata(job.dir.join(name)).ok().map(|m| m.len());
            done.push(Done::Copy(Copied {
                sizes: (size(&job.source), size(&job.output)),
                here: job.dir == dir,
                kind: job.kind,
                source: job.source.clone(),
                output: job.output.clone(),
                result,
            }));
        }
        done.extend(self.poll_purge(dir, player_idle));
        done
    }

    fn poll_watch(&mut self, dir: &Path, videos: &[String]) -> Option<Done> {
        if self.watch.as_ref().is_none_or(|w| w.dir != dir) {
            self.watch = Some(FolderWatch::start(dir, videos, self.waker()));
            return None;
        }
        let names = self.watch.as_ref()?.take_changed()?;
        let (added, removed) = differences(videos, &names);
        Some(Done::Changed {
            names,
            added,
            removed,
        })
    }

    fn poll_purge(&mut self, dir: &Path, player_idle: bool) -> Option<Done> {
        let (trash, wake) = (self.trash, self.waker());
        let purging = self.purging.as_mut()?;
        let Some(job) = &purging.job else {
            // O mpv avisa quando fechou (e a tela redesenha)
            if player_idle {
                let (dir, plan) = (purging.dir.clone(), purging.plan.clone());
                purging.job = Some(Job::spawn(None, move |worker| {
                    let failures = crate::curation::delete_videos(&dir, &plan, trash);
                    worker.with(|r| *r = Some(failures));
                    wake();
                }));
            }
            return None;
        };
        let failures = job.with(Option::take)?;
        let p = self.purging.take()?;
        Some(Done::Purge(Purged {
            here: p.dir == dir,
            dir: p.dir,
            plan: p.plan,
            current: p.current,
            failures,
        }))
    }
}

/// Quantos vídeos entraram e quantos saíram de `before` para `after`.
fn differences(before: &[String], after: &[String]) -> (usize, usize) {
    let added = after.iter().filter(|n| !before.contains(n)).count();
    let removed = before.iter().filter(|n| !after.contains(n)).count();
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn diferencas_da_pasta() {
        let before = names(&["a.mp4", "b.mp4", "c.mp4"]);
        assert_eq!(differences(&before, &names(&["a.mp4", "d.mp4"])), (1, 2));
        assert_eq!(differences(&before, &before), (0, 0));
        assert_eq!(differences(&[], &before), (3, 0));
    }

    /// Os poll até um [`Done::Purge`] (a lixeira roda numa thread).
    fn wait_purge(work: &mut Work, dir: &Path) -> Purged {
        let start = Instant::now();
        loop {
            if let Some(d) = work
                .poll(dir, &[], true)
                .into_iter()
                .find(|d| matches!(d, Done::Purge(_)))
            {
                let Done::Purge(p) = d else { unreachable!() };
                return p;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "a lixeira não terminou"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    /// A lixeira só começa com o vídeo fechado, e entrega o que falhou,
    /// dizendo se a pasta ainda é a aberta.
    fn lixeira_espera_o_video_fechar() {
        fn trash(p: &Path) -> Result<(), String> {
            if p.ends_with("b.mp4") {
                Err("em uso".into())
            } else {
                Ok(())
            }
        }
        let dir = std::env::temp_dir().join(format!("vlc-work-{}", std::process::id()));
        let plan = PurgePlan {
            to_delete: vec![("a.mp4".into(), 1), ("b.mp4".into(), 1)],
            orphans: vec![],
        };
        let mut work = Work::new(Arc::new(|| {}), trash);
        work.start_purge(&dir, plan.clone(), Some("a.mp4".into()));
        assert!(work.purging());
        assert_eq!(work.status(), ["Mandando 2 vídeo(s) para a lixeira…"]);
        // O mpv ainda com o arquivo aberto: nada acontece
        for _ in 0..3 {
            assert!(work.poll(&dir, &[], false).is_empty());
        }
        assert!(work.purging.as_ref().unwrap().job.is_none());

        let Purged {
            here,
            current,
            failures,
            ..
        } = wait_purge(&mut work, &dir);
        assert!(here);
        assert_eq!(current.as_deref(), Some("a.mp4"));
        assert_eq!(failures, [("b.mp4".to_string(), "em uso".to_string())]);
        assert!(!work.purging());

        // Outra pasta aberta no meio: termina, mas não é "aqui"
        work.start_purge(&dir, plan, None);
        work.poll(&dir, &[], true);
        assert!(!wait_purge(&mut work, Path::new("outra")).here);
    }
}
