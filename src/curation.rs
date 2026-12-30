//! Arquivo `curadoria.json`: marcações (selecionado/excluir) e tags de cada vídeo,
//! a lista de vídeos da pasta e o apagar dos excluídos (pela interface, para a
//! lixeira; pelo `--purge`, de vez). Não depende de nada de interface gráfica.

use crate::jobs::Failures;
use crate::video_info::size_label;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};

pub const CURATION_FILE: &str = "curadoria.json";
const LEGACY_FAV_DIR: &str = "selecionados";
/// Tags padrão (sempre presentes no arquivo; tags extras do usuário também
/// valem, mas só como botão no rodapé).
pub const TAG_ESCURECER: &str = "escurecer";
pub const TAG_DEVAGAR: &str = "devagar";
pub const TAG_CONTADOR: &str = "contador";
/// Letra preta (com borda e sombra brancas) neste vídeo: para fundos claros.
pub const TAG_LETRA_PRETA: &str = "letra-preta";
pub const DEFAULT_TAGS: &[&str] = &[TAG_ESCURECER, TAG_DEVAGAR, TAG_CONTADOR, TAG_LETRA_PRETA];
const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mov", "mkv", "avi"];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Selecionado,
    Excluir,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq, Eq)]
pub struct Mark {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

impl Mark {
    pub fn is_empty(&self) -> bool {
        self.status.is_none() && self.tags.is_empty()
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Curation {
    #[serde(default = "default_tags")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub videos: BTreeMap<String, Mark>,
}

fn default_tags() -> Vec<String> {
    DEFAULT_TAGS.iter().map(|s| s.to_string()).collect()
}

impl Default for Curation {
    fn default() -> Self {
        Curation {
            tags: default_tags(),
            videos: BTreeMap::new(),
        }
    }
}

/// Marcação de um vídeo sem nenhuma marca.
static EMPTY_MARK: Mark = Mark {
    status: None,
    tags: Vec::new(),
};

impl Curation {
    /// Esquece as marcações destes vídeos (apagados).
    pub fn forget(&mut self, names: &[String]) {
        for n in names {
            self.videos.remove(n);
        }
    }

    pub fn mark(&self, name: &str) -> Mark {
        self.mark_ref(name).clone()
    }

    /// Como `mark`, sem copiar (para consultas repetidas, como os filtros).
    pub fn mark_ref(&self, name: &str) -> &Mark {
        self.videos.get(name).unwrap_or(&EMPTY_MARK)
    }

    /// Grava a marcação de um vídeo, normalizando as tags (sem repetidas, na ordem
    /// da lista de tags). Marcações vazias são removidas do arquivo.
    pub fn set_mark(&mut self, name: &str, mut mark: Mark) -> Result<(), String> {
        let mut tags: Vec<String> = Vec::new();
        for t in mark.tags.drain(..) {
            if !self.tags.contains(&t) {
                return Err(format!("tag desconhecida: {}", t));
            }
            if !tags.contains(&t) {
                tags.push(t);
            }
        }
        tags.sort_by_key(|t| self.tags.iter().position(|x| x == t));
        mark.tags = tags;

        if mark.is_empty() {
            self.videos.remove(name);
        } else {
            self.videos.insert(name.to_string(), mark);
        }
        Ok(())
    }
}

pub fn is_video(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| VIDEO_EXTS.contains(&e.to_lowercase().as_str()))
            .unwrap_or(false)
}

pub fn list_video_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| is_video(&e.path()))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

pub fn load_curation(video_dir: &Path) -> Result<Curation, String> {
    let path = video_dir.join(CURATION_FILE);
    if path.exists() {
        // display (e não {:?}): a mensagem também aparece na janela de erro
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("Não consegui ler {}: {}", path.display(), e))?;
        let mut c: Curation = serde_json::from_str(&text)
            .map_err(|e| format!("{} inválido: {}", path.display(), e))?;
        // Garante que as tags padrão sempre existam (tags extras do arquivo são mantidas)
        for t in DEFAULT_TAGS {
            if !c.tags.iter().any(|x| x == t) {
                c.tags.push(t.to_string());
            }
        }
        return Ok(c);
    }

    // Primeira execução: importa favoritos antigos da pasta "selecionados"
    let mut c = Curation::default();
    let legacy = video_dir.join(LEGACY_FAV_DIR);
    if legacy.is_dir() {
        for name in list_video_names(&legacy) {
            // Ignora cópias cujo original não existe mais na pasta principal
            if !video_dir.join(&name).is_file() {
                continue;
            }
            c.videos.insert(
                name,
                Mark {
                    status: Some(Status::Selecionado),
                    tags: vec![],
                },
            );
        }
        if !c.videos.is_empty() {
            println!(
                "↪️  Importados {} favoritos da pasta '{}' (a pasta não foi alterada)",
                c.videos.len(),
                LEGACY_FAV_DIR
            );
            if let Err(e) = save_curation(video_dir, &c) {
                eprintln!("⚠️  Falha ao salvar curadoria: {}", e);
            }
        }
    }
    Ok(c)
}

/// Grava as marcações na pasta dos vídeos.
pub fn save_curation(video_dir: &Path, c: &Curation) -> io::Result<()> {
    crate::config::write_json(video_dir, CURATION_FILE, c)
}

/// O que o purge faria: vídeos marcados para excluir que existem no disco
/// (com o tamanho) e entradas do JSON cujo arquivo não existe mais.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PurgePlan {
    pub to_delete: Vec<(String, u64)>,
    pub orphans: Vec<String>,
}

impl PurgePlan {
    pub fn is_empty(&self) -> bool {
        self.to_delete.is_empty() && self.orphans.is_empty()
    }

    pub fn total_bytes(&self) -> u64 {
        self.to_delete.iter().map(|(_, s)| s).sum()
    }
}

pub fn plan_purge(video_dir: &Path, c: &Curation) -> PurgePlan {
    plan_purge_with(c, |name| file_size(video_dir, name))
}

/// Tamanho do arquivo `name` da pasta (None: não existe, ou não é um arquivo).
pub fn file_size(video_dir: &Path, name: &str) -> Option<u64> {
    fs::metadata(video_dir.join(name))
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

/// O plano, com `size` dizendo o tamanho de cada arquivo da pasta (None: não
/// existe).
pub fn plan_purge_with(c: &Curation, size: impl Fn(&str) -> Option<u64>) -> PurgePlan {
    let mut orphans = Vec::new();
    let mut to_delete = Vec::new();
    for (name, mark) in &c.videos {
        match size(name) {
            // Entradas cujo arquivo já não existe (apagado à mão, renomeado, etc.)
            None => orphans.push(name.clone()),
            Some(bytes) if mark.status == Some(Status::Excluir) => {
                to_delete.push((name.clone(), bytes))
            }
            Some(_) => {}
        }
    }
    PurgePlan { to_delete, orphans }
}

/// Apaga os vídeos do plano com `remove` (de vez ou para a lixeira) e as
/// prévias da galeria que ficaram sem vídeo. Devolve as falhas (vídeo, erro).
/// Não mexe nas marcações: isso é com [`forget_marks`] (ou, no app, com
/// `AppState::forget_marks`).
pub fn delete_videos(
    video_dir: &Path,
    plan: &PurgePlan,
    remove: impl Fn(&Path) -> Result<(), String>,
) -> Failures {
    let failures = plan
        .to_delete
        .iter()
        .filter_map(|(n, _)| Some((n.clone(), remove(&video_dir.join(n)).err()?)))
        .collect();
    crate::gallery::remove_orphan_previews(video_dir);
    failures
}

impl PurgePlan {
    /// Os vídeos que saem das marcações depois de [`delete_videos`]: os
    /// apagados (menos os que falharam) e as entradas órfãs.
    pub fn gone(&self, failures: &Failures) -> Vec<String> {
        let deleted = self
            .to_delete
            .iter()
            .map(|(n, _)| n)
            .filter(|n| !failures.iter().any(|(f, _)| f == *n));
        self.orphans.iter().chain(deleted).cloned().collect()
    }
}

/// Tira `names` das marcações gravadas em `video_dir`. Lê o arquivo de
/// novo, para valerem as marcações feitas enquanto os vídeos eram apagados.
/// No app, só numa pasta que não é mais a aberta: a aberta passa pelo
/// `AppState`.
pub fn forget_marks(video_dir: &Path, names: &[String]) -> Result<(), String> {
    let mut c = load_curation(video_dir)?;
    c.forget(names);
    save_curation(video_dir, &c).map_err(|e| save_failed(&e))
}

/// O aviso de quando não deu para gravar as marcações.
pub fn save_failed(e: &dyn std::fmt::Display) -> String {
    format!("Falha ao salvar {}: {}", CURATION_FILE, e)
}

/// `--purge` no terminal: mostra o plano, confirma e apaga de vez (sem
/// lixeira). Devolve o código de saída do processo.
pub fn run_purge(video_dir: &Path, c: Curation, yes: bool) -> i32 {
    let plan = plan_purge(video_dir, &c);
    if plan.is_empty() {
        println!("✅ Nada a fazer: nenhum vídeo marcado para excluir e nenhuma entrada órfã.");
        return 0;
    }

    if !plan.orphans.is_empty() {
        println!(
            "🧹 {} entrada(s) no {} sem arquivo correspondente (serão removidas do JSON):",
            plan.orphans.len(),
            CURATION_FILE
        );
        for n in &plan.orphans {
            println!("   - {}", n);
        }
    }
    if !plan.to_delete.is_empty() {
        println!(
            "🗑️  {} vídeo(s) marcados para excluir ({}) serão APAGADOS do disco:",
            plan.to_delete.len(),
            size_label(plan.total_bytes())
        );
        for (n, s) in &plan.to_delete {
            println!("   - {}  ({})", n, size_label(*s));
        }
    }

    if !yes {
        print!("\nConfirmar? [s/N] ");
        io::stdout().flush().ok();
        let mut answer = String::new();
        io::stdin().read_line(&mut answer).ok();
        if !matches!(
            answer.trim().to_lowercase().as_str(),
            "s" | "sim" | "y" | "yes"
        ) {
            println!("Cancelado. Nada foi alterado.");
            return 0;
        }
    }

    let failures = delete_videos(video_dir, &plan, |p| {
        fs::remove_file(p).map_err(|e| e.to_string())
    });
    if let Err(e) = forget_marks(video_dir, &plan.gone(&failures)) {
        eprintln!("⚠️  {}", e);
        return 1;
    }
    for (n, e) in &failures {
        eprintln!("⚠️  Falha ao apagar {}: {}", n, e);
    }
    println!(
        "✅ Pronto: {} vídeo(s) apagado(s), {} entrada(s) órfã(s) removida(s){}.",
        plan.to_delete.len() - failures.len(),
        plan.orphans.len(),
        if failures.is_empty() {
            String::new()
        } else {
            format!(", {} falha(s)", failures.len())
        }
    );
    if failures.is_empty() {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purge_tira_os_excluidos_e_as_orfas() {
        let dir = std::env::temp_dir().join(format!("vc-purge-{}", std::process::id()));
        fs::create_dir_all(dir.join(crate::gallery::PREVIEW_DIR)).unwrap();
        for f in ["fica.mp4", "sai.mp4", "trava.mp4"] {
            fs::write(dir.join(f), b"123").unwrap();
            fs::write(crate::gallery::preview_path(&dir, f), b"1").unwrap();
        }
        let mut c = Curation::default();
        let excluir = Mark {
            status: Some(Status::Excluir),
            tags: vec![],
        };
        c.set_mark("sai.mp4", excluir.clone()).unwrap();
        c.set_mark("trava.mp4", excluir.clone()).unwrap();
        c.set_mark("sumiu.mp4", excluir).unwrap();
        c.set_mark(
            "fica.mp4",
            Mark {
                status: Some(Status::Selecionado),
                tags: vec![],
            },
        )
        .unwrap();

        let plan = plan_purge(&dir, &c);
        let mut names: Vec<_> = plan.to_delete.iter().map(|(n, _)| n.as_str()).collect();
        names.sort();
        assert_eq!(names, ["sai.mp4", "trava.mp4"]);
        assert_eq!(plan.orphans, ["sumiu.mp4"]);
        assert_eq!(plan.total_bytes(), 6);

        // "trava.mp4" falha ao apagar: continua no disco e marcado
        save_curation(&dir, &c).unwrap();
        let failures = delete_videos(&dir, &plan, |p| {
            if p.ends_with("trava.mp4") {
                Err("em uso".into())
            } else {
                fs::remove_file(p).map_err(|e| e.to_string())
            }
        });
        // Marcação feita enquanto a lixeira rodava: não se perde
        c.set_mark(
            "fica.mp4",
            Mark {
                status: Some(Status::Selecionado),
                tags: vec![TAG_DEVAGAR.to_string()],
            },
        )
        .unwrap();
        save_curation(&dir, &c).unwrap();
        forget_marks(&dir, &plan.gone(&failures)).unwrap();
        assert_eq!(failures, [("trava.mp4".to_string(), "em uso".to_string())]);
        assert!(!dir.join("sai.mp4").exists());
        assert!(dir.join("trava.mp4").exists());
        // a prévia some junto com o vídeo
        assert!(!crate::gallery::preview_path(&dir, "sai.mp4").exists());
        assert!(crate::gallery::preview_path(&dir, "trava.mp4").exists());
        let saved = load_curation(&dir).unwrap();
        assert_eq!(saved.mark("trava.mp4").status, Some(Status::Excluir));
        assert_eq!(saved.mark("fica.mp4").status, Some(Status::Selecionado));
        assert!(saved.mark("fica.mp4").has_tag(TAG_DEVAGAR));
        assert!(!saved.videos.contains_key("sai.mp4"));
        assert!(!saved.videos.contains_key("sumiu.mp4"));
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn set_mark_normaliza_tags_e_remove_vazias() {
        let mut c = Curation::default();
        c.set_mark(
            "a.mp4",
            Mark {
                status: None,
                tags: vec!["contador".into(), "escurecer".into(), "contador".into()],
            },
        )
        .unwrap();
        assert_eq!(c.mark("a.mp4").tags, vec!["escurecer", "contador"]);

        c.set_mark("a.mp4", Mark::default()).unwrap();
        assert!(!c.videos.contains_key("a.mp4"));
    }

    #[test]
    fn set_mark_rejeita_tag_desconhecida() {
        let mut c = Curation::default();
        let r = c.set_mark(
            "a.mp4",
            Mark {
                status: None,
                tags: vec!["foo".into()],
            },
        );
        assert!(r.is_err());
        assert!(c.videos.is_empty());
    }

    #[test]
    fn json_compativel_com_formato_atual() {
        let json = r#"{"tags":["escurecer","devagar","contador","extra"],
            "videos":{"b.mov":{"status":"selecionado","tags":["devagar"]},"a.mp4":{"status":"excluir"}}}"#;
        let c: Curation = serde_json::from_str(json).unwrap();
        assert_eq!(c.mark("a.mp4").status, Some(Status::Excluir));
        assert!(c.mark("b.mov").has_tag("devagar"));
        assert_eq!(c.tags.len(), 4);
        let out = serde_json::to_string(&c).unwrap();
        assert!(out.contains(r#""a.mp4":{"status":"excluir"}"#));
    }
}
