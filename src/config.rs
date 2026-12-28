//! A pasta de configuração do usuário e os arquivos JSON do app: ler e
//! gravar as preferências (`estilo.json`, `configuracoes.json`), e a gravação
//! atômica, usada também pelos arquivos da pasta dos vídeos.

use serde::{de::DeserializeOwned, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// Nome da pasta de configuração.
const CONFIG_NAME: &str = "video-loop-curator";
/// Nome da pasta até a 0.3.1, quando o app se chamava video-curator.
const OLD_CONFIG_NAME: &str = "video-curator";

/// Onde ficam as pastas de configuração: `~/.config` (ou
/// `$XDG_CONFIG_HOME`); no Windows, `%APPDATA%`.
fn config_base() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }
}

/// `~/.config/video-loop-curator` (ou `$XDG_CONFIG_HOME`); no Windows,
/// `%APPDATA%\video-loop-curator`.
pub fn config_dir() -> Option<PathBuf> {
    config_base().map(|b| b.join(CONFIG_NAME))
}

/// Renomeia a pasta de configuração do nome antigo (video-curator) para o
/// novo, se só a antiga existir: o estilo, as fontes preferidas e as
/// configurações continuam. Chamado ao abrir, antes de ler qualquer coisa.
pub fn migrate_config_dir() -> Result<(), String> {
    match config_base() {
        Some(base) => migrate_config_in(&base),
        None => Ok(()),
    }
}

fn migrate_config_in(base: &std::path::Path) -> Result<(), String> {
    let new = base.join(CONFIG_NAME);
    let old = base.join(OLD_CONFIG_NAME);
    if new.exists() || !old.is_dir() {
        return Ok(());
    }
    std::fs::rename(&old, &new).map_err(|e| {
        format!(
            "Não deu para renomear {} para {}: {}",
            old.display(),
            new.display(),
            e
        )
    })
}

/// Lê as preferências de `file`, na pasta de configuração; sem o arquivo (ou
/// com ele inválido), o padrão.
pub fn load<T: DeserializeOwned + Default>(file: &str) -> T {
    let Some(path) = config_dir().map(|d| d.join(file)) else {
        return T::default();
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("⚠️  {} inválido, usando o padrão: {}", path.display(), e);
            T::default()
        }),
        Err(_) => T::default(),
    }
}

/// Grava as preferências em `file`, na pasta de configuração.
pub fn save(file: &str, value: &impl Serialize) -> Result<(), String> {
    let dir = config_dir().ok_or("pasta de configuração desconhecida")?;
    std::fs::create_dir_all(&dir)
        .and_then(|()| write_json(&dir, file, value))
        .map_err(|e| e.to_string())
}

/// Grava `value` em `dir`/`file` de forma atômica (arquivo temporário e
/// rename): uma queda no meio não deixa o arquivo pela metade.
pub fn write_json(dir: &Path, file: &str, value: &impl Serialize) -> io::Result<()> {
    let tmp = dir.join(format!(".{file}.tmp"));
    let json = serde_json::to_string_pretty(value)?;
    std::fs::write(&tmp, json + "\n")?;
    std::fs::rename(&tmp, dir.join(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasta_antiga_vira_a_nova() {
        let base = std::env::temp_dir().join(format!("vc-migra-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let old = base.join(OLD_CONFIG_NAME);
        let new = base.join(CONFIG_NAME);
        // Sem pasta nenhuma: nada a fazer
        std::fs::create_dir_all(&base).unwrap();
        migrate_config_in(&base).unwrap();
        assert!(!new.exists());
        // Só a antiga: vira a nova, com os arquivos dentro
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("estilo.json"), "{}").unwrap();
        migrate_config_in(&base).unwrap();
        assert!(!old.exists());
        assert!(new.join("estilo.json").exists());
        // As duas: a nova fica como está e a antiga não é tocada
        std::fs::create_dir_all(&old).unwrap();
        migrate_config_in(&base).unwrap();
        assert!(old.exists() && new.join("estilo.json").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
