//! Análise dos vídeos (`--analisar`, ou sozinha ao abrir a pasta): as cores
//! ([`colors`]), a emenda do loop ([`loopcut`]) e o som de cada vídeo,
//! gravados em `analise.json` na pasta dos vídeos.

pub mod colors;
pub mod loopcut;

use colors::analyze_colors;
pub use colors::{group_counts, Swatch};

use crate::ffmpeg::tool;
use crate::jobs::{for_each_parallel, half_cores, Failures, Job};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub const ANALYSIS_FILE: &str = "analise.json";
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct VideoAnalysis {
    /// Família de cor dominante ("Azul", "Laranja", ..., "Sem cor").
    pub familia: String,
    /// Brilho médio (OKLab L, 0 = preto, 1 = branco).
    pub brilho: f32,
    /// Croma médio (quanto o vídeo é colorido).
    pub saturacao: f32,
    /// Fundo (se houver) e depois as cores que aparecem, da mais presente
    /// para a menos.
    pub paleta: Vec<Swatch>,
    /// Tamanho do arquivo analisado: se mudar, o vídeo é analisado de novo.
    pub bytes: u64,
    /// Emenda do loop: razão entre a diferença do último quadro para o
    /// primeiro e o movimento normal do vídeo (ver `loopcut.rs`). Ausente nos
    /// arquivos de antes dessa medida: só ela é medida de novo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emenda: Option<f32>,
    /// Tem som que se ouve (uma trilha muda não conta; ver
    /// `ffmpeg::audible`). Ausente nos arquivos de antes dessa medida: só ela
    /// é medida de novo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub som: Option<bool>,
}

impl VideoAnalysis {
    /// Tudo medido, inclusive a emenda e o som.
    pub fn complete(&self) -> bool {
        self.emenda.is_some() && self.som.is_some()
    }
}

/// A volta do loop de um vídeo: a resposta que o filtro de emenda, o selo
/// "corte no loop", os dados do vídeo e o aviso da análise usam.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LoopCut {
    /// A emenda ainda não foi medida.
    Unmeasured,
    /// Medida e sem pulo (ou um contador, que tem o corte do jeito dele).
    Smooth,
    /// Um pulo visível a cada volta, com a razão medida (ver [`loopcut`]).
    Cut(f32),
}

impl LoopCut {
    /// Pela medida da emenda (`None`: não medida).
    pub fn of(ratio: Option<f32>) -> Self {
        match ratio {
            None => LoopCut::Unmeasured,
            Some(r) if loopcut::is_cut(r) => LoopCut::Cut(r),
            Some(_) => LoopCut::Smooth,
        }
    }

    pub fn is_cut(self) -> bool {
        matches!(self, LoopCut::Cut(_))
    }

    /// A razão, se é um corte.
    pub fn ratio(self) -> Option<f32> {
        match self {
            LoopCut::Cut(r) => Some(r),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub struct Analysis {
    pub videos: BTreeMap<String, VideoAnalysis>,
}

impl Analysis {
    pub fn load(video_dir: &Path) -> Option<Analysis> {
        let text = std::fs::read_to_string(video_dir.join(ANALYSIS_FILE)).ok()?;
        match serde_json::from_str(&text) {
            Ok(a) => Some(a),
            Err(e) => {
                eprintln!("⚠️  {} inválido: {}", ANALYSIS_FILE, e);
                None
            }
        }
    }

    pub fn family(&self, video: &str) -> Option<&str> {
        self.videos.get(video).map(|v| v.familia.as_str())
    }
}

/// Duração da imagem: a da trilha de vídeo, que pode ser menor que a do
/// arquivo (ex.: áudio mais longo; pedir um quadro depois do fim da imagem
/// não devolve nada). Sem ela, a do arquivo.
fn duration_secs(path: &Path) -> Result<f64, String> {
    let out = tool("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=duration:format=duration",
            "-of",
            "default=nw=1:nk=1",
        ])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("ffprobe: {}", e))?;
    // Uma linha para a trilha de vídeo e outra para o arquivo ("N/A" quando
    // não se sabe): vale a menor conhecida
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse::<f64>().ok())
        .filter(|d| *d > 0.0)
        .reduce(f64::min)
        .ok_or_else(|| "duração desconhecida".to_string())
}

/// Cores (se `previous` não as tem já), emenda e som de um vídeo, só o que
/// falta. Se só a emenda ou o som falhar, o resto volta junto com o erro, para
/// não medir tudo de novo.
fn analyze_video(
    path: &Path,
    bytes: u64,
    previous: Option<&VideoAnalysis>,
) -> Result<VideoAnalysis, (Option<VideoAnalysis>, String)> {
    let duration = duration_secs(path).map_err(|e| (None, e))?;
    let mut colors = match previous {
        Some(v) => v.clone(),
        None => analyze_colors(path, duration, bytes).map_err(|e| (None, e))?,
    };
    if colors.emenda.is_none() {
        match loopcut::measure(path, duration) {
            Ok(ratio) => colors.emenda = Some(ratio),
            Err(e) => return Err((Some(colors), format!("emenda do loop: {e}"))),
        }
    }
    if colors.som.is_none() {
        match crate::ffmpeg::audible(path) {
            Ok(som) => colors.som = Some(som),
            Err(e) => return Err((Some(colors), format!("som: {e}"))),
        }
    }
    Ok(colors)
}

/// Andamento da análise.
pub enum Progress<'a> {
    /// `todo` vídeos a analisar; `skipped` já estavam analisados.
    Start { todo: usize, skipped: usize },
    /// Um vídeo terminou (`done` de `todo`).
    Video {
        done: usize,
        todo: usize,
        name: &'a str,
        result: Result<&'a VideoAnalysis, &'a str>,
    },
}

/// A análise e os vídeos que falharam (nome e erro), ou o erro que impediu
/// tudo (sem ffmpeg, não gravou o arquivo).
pub type AnalysisResult = Result<(Analysis, Failures), String>;

/// Analisa os vídeos novos ou alterados (em paralelo), tira os que não
/// existem mais e grava `analise.json`. Devolve a análise e os que falharam
/// (nome e erro).
pub fn analyze_folder(
    video_dir: &Path,
    videos: &[String],
    from_scratch: bool,
    on_progress: &(dyn Fn(Progress) + Sync),
) -> AnalysisResult {
    if !crate::ffmpeg::available() {
        return Err(format!(
            "Preciso do ffmpeg para analisar os vídeos. {}",
            crate::ffmpeg::missing_hint()
        ));
    }
    // Do zero: ignora o que já foi medido (o arquivo antigo só é trocado no
    // fim, então parar no meio o mantém)
    let mut analysis = if from_scratch {
        Analysis::default()
    } else {
        Analysis::load(video_dir).unwrap_or_default()
    };
    let stored = analysis.videos.len();
    analysis.videos.retain(|name, _| videos.contains(name));
    let removed = analysis.videos.len() != stored;

    let size = |name: &str| {
        std::fs::metadata(video_dir.join(name))
            .map(|m| m.len())
            .unwrap_or(0)
    };
    // Novos ou alterados: tudo; já analisados mas sem a emenda ou o som: só
    // o que falta
    let todo: Vec<(String, u64, Option<VideoAnalysis>)> = videos
        .iter()
        .filter_map(|n| {
            let bytes = size(n);
            match analysis.videos.get(n) {
                Some(v) if v.bytes == bytes && v.complete() => None,
                Some(v) if v.bytes == bytes => Some((n.clone(), bytes, Some(v.clone()))),
                _ => Some((n.clone(), bytes, None)),
            }
        })
        .collect();
    on_progress(Progress::Start {
        todo: todo.len(),
        skipped: videos.len() - todo.len(),
    });

    let done = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    // Metade dos núcleos: a análise roda sozinha em segundo plano e não pode
    // disputar com o vídeo que está tocando
    for_each_parallel(
        &todo,
        half_cores(),
        || false,
        |(name, bytes, previous)| {
            let result = analyze_video(&video_dir.join(name), *bytes, previous.as_ref());
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            on_progress(Progress::Video {
                done: n,
                todo: todo.len(),
                name,
                result: result.as_ref().map_err(|(_, e)| e.as_str()),
            });
            results.lock().unwrap().push((name.clone(), result));
        },
    );

    let mut failed = Vec::new();
    for (name, result) in results.into_inner().unwrap() {
        match result {
            Ok(v) => {
                analysis.videos.insert(name, v);
            }
            Err((colors, e)) => {
                if let Some(v) = colors {
                    analysis.videos.insert(name.clone(), v);
                }
                failed.push((name, e));
            }
        }
    }
    failed.sort();
    // Numa pasta só de leitura (pendrive protegido, rede), a análise vale
    // enquanto o app estiver aberto: o erro vai junto com os que falharam
    if !todo.is_empty() || removed {
        if let Err(e) = crate::config::write_json(video_dir, ANALYSIS_FILE, &analysis) {
            failed.push((
                ANALYSIS_FILE.to_string(),
                format!("não deu para gravar: {e}"),
            ));
        }
    }
    Ok((analysis, failed))
}

/// `--analisar` no terminal. Devolve o código de saída.
pub fn run_analysis(video_dir: &Path, videos: &[String]) -> i32 {
    let print = |p: Progress| match p {
        Progress::Start { todo, skipped } => println!(
            "🎨 Analisando cores: {} vídeo(s) novo(s) ou alterado(s), {} já analisado(s)",
            todo, skipped
        ),
        Progress::Video {
            done,
            todo,
            name,
            result,
        } => match result {
            Ok(v) => println!(
                "  [{}/{}] {} → {}{}{}",
                done,
                todo,
                name,
                v.familia,
                match LoopCut::of(v.emenda) {
                    LoopCut::Cut(r) => format!(" · corte no loop ({r})"),
                    _ => String::new(),
                },
                if v.som == Some(true) {
                    " · com som"
                } else {
                    ""
                }
            ),
            Err(e) => eprintln!("  [{}/{}] ⚠️  {}: {}", done, todo, name, e),
        },
    };
    let (analysis, failed) = match analyze_folder(video_dir, videos, false, &print) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("❌ {}", e);
            return 1;
        }
    };
    println!("\n📊 Grupos de cor:");
    for (family, count) in group_counts(analysis.videos.values().map(|v| v.familia.as_str())) {
        println!("  {:<10} {}", family, count);
    }
    println!("\n📝 Gravado em {:?}", video_dir.join(ANALYSIS_FILE));
    if !failed.is_empty() {
        eprintln!("⚠️  {} vídeo(s) não puderam ser analisados", failed.len());
        return 1;
    }
    0
}

/// Análise rodando em segundo plano (sozinha, ao abrir a pasta ou com vídeos
/// novos, ou pelo botão das configurações).
pub struct AnalysisJob {
    pub dir: PathBuf,
    job: Job<JobState>,
}

#[derive(Default)]
struct JobState {
    done: usize,
    todo: usize,
    result: Option<AnalysisResult>,
}

impl AnalysisJob {
    /// Começa a analisar `dir`; `wake` é chamado a cada vídeo (para a tela
    /// redesenhar).
    /// `from_scratch`: analisa todos de novo, como se não houvesse análise.
    pub fn start(
        dir: PathBuf,
        from_scratch: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let thread_dir = dir.clone();
        let job = Job::spawn(JobState::default(), move |worker| {
            let videos = crate::curation::list_video_names(&thread_dir);
            let progress = |p: Progress| {
                worker.with(|st| match p {
                    Progress::Start { todo, .. } => st.todo = todo,
                    Progress::Video { done, .. } => st.done = done,
                });
                wake();
            };
            let result = analyze_folder(&thread_dir, &videos, from_scratch, &progress);
            worker.with(|st| st.result = Some(result));
            wake();
        });
        AnalysisJob { dir, job }
    }

    /// (feitos, total) até agora.
    pub fn progress(&self) -> (usize, usize) {
        self.job.with(|st| (st.done, st.todo))
    }

    /// O resultado, quando terminar.
    pub fn take_result(&self) -> Option<AnalysisResult> {
        self.job.with(|st| st.result.take())
    }
}
