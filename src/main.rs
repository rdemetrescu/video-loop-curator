// No Windows o app abre sem a janela preta do console (é usado com dois
// cliques); quem roda pelo terminal com opções reaproveita o console de lá.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod aspect;
mod colors;
mod compress;
mod config;
mod curation;
mod diag;
mod ffmpeg;
mod filters;
mod folder;
mod fonts;
mod gallery;
mod jobs;
mod loopcut;
mod monitors;
mod player;
mod reveal;
mod seam;
mod settings;
mod state;
mod store;
mod style;
mod video_info;
mod view;
mod watch;

use std::{env, path::PathBuf, process};

fn print_help() {
    // As teclas: a mesma lista da janela de atalhos (? ou F1)
    let mut keys = String::new();
    for section in view::SECTIONS {
        keys += &format!("\n{}:\n", section.title);
        for s in section.shortcuts {
            keys += &format!("  {:<14} {}\n", s.keys().join(" "), s.description);
        }
    }
    println!(
        "Uso: video-loop-curator [PASTA] [opções]

Sem opções, abre o curador numa janela nativa. Sem PASTA, usa a última pasta
aberta ou pergunta qual é (Ctrl+O troca a pasta com o app aberto).

Teclas (no app, ? ou F1 mostra esta lista):
{keys}
Opções:
  --purge     Apaga DE VEZ os vídeos marcados com \"excluir\" e remove do
              {f} as entradas de vídeos que não existem mais
  -y, --yes   Não pede confirmação (usar com --purge)
  --analisar  Analisa as cores, a emenda do loop e o som dos vídeos (precisa do
              ffmpeg) e grava em {a}; só analisa de novo os vídeos
              novos ou alterados
  --esquecer-pasta
              Abre como na primeira vez, sem pasta: ignora a última
              pasta aberta e não grava a escolhida (a de sempre continua
              gravada)
  -V, --version
              Mostra a versão do app
  -h, --help  Mostra esta ajuda",
        f = curation::CURATION_FILE,
        a = colors::ANALYSIS_FILE,
    );
}

/// No Windows, liga a saída de texto ao console de quem chamou (cmd ou
/// PowerShell), para --help, --purge e --analisar mostrarem o progresso.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    #[cfg(windows)]
    if env::args().len() > 1 {
        attach_console();
    }
    // Antes de ler qualquer configuração (até a 0.3.1 a pasta era video-curator)
    let migrated = config::migrate_config_dir();
    diag::start();
    if let Err(e) = migrated {
        eprintln!("⚠️  {}", e);
        diag::step(&e);
    }
    let mut dir_arg: Option<String> = None;
    let mut purge = false;
    let mut analyze = false;
    let mut yes = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--purge" => purge = true,
            "--analisar" => analyze = true,
            "--esquecer-pasta" => folder::forget(),
            "-y" | "--yes" => yes = true,
            "-h" | "--help" => {
                print_help();
                return;
            }
            "-V" | "--version" => {
                println!("{}", view::app_version());
                return;
            }
            a if a.starts_with('-') => {
                eprintln!("Opção desconhecida: {}\n", a);
                print_help();
                process::exit(2);
            }
            a if dir_arg.is_none() => dir_arg = Some(a.to_string()),
            a => {
                eprintln!("Argumento a mais: {}\n", a);
                print_help();
                process::exit(2);
            }
        }
    }

    // Pasta: a do argumento; senão a última usada. Na primeira vez, o app
    // abre sem pasta e mostra as boas-vindas (a janela de escolher só abre
    // pelo botão ou pelo Ctrl+O); --purge e --analisar perguntam na hora.
    let chosen = match dir_arg.map(PathBuf::from).or_else(folder::remembered) {
        Some(d) => d,
        None if !(purge || analyze) => {
            diag::step("sem pasta: boas-vindas");
            run_app(
                state::AppState::without_folder(std::sync::Arc::new(store::Disk))
                    .with_style(style::load()),
            );
            return;
        }
        None => match folder::pick(None) {
            Some(d) => d,
            None => {
                eprintln!("Nenhuma pasta de vídeos escolhida.");
                return;
            }
        },
    };
    // absolute (e não canonicalize): no Windows, canonicalize devolve
    // caminhos \\?\C:\... que atrapalham a exibição e o mpv
    let video_dir = match std::path::absolute(&chosen) {
        Ok(d) if d.is_dir() => d,
        _ => diag::fatal(&format!("Pasta de vídeos inválida: {}", chosen.display())),
    };

    diag::step(&format!("pasta: {}", video_dir.display()));
    let curation = match curation::load_curation(&video_dir) {
        Ok(c) => c,
        Err(e) => diag::fatal(&e),
    };

    if purge {
        process::exit(curation::run_purge(&video_dir, curation, yes));
    }
    if analyze {
        let videos = curation::list_video_names(&video_dir);
        process::exit(colors::run_analysis(&video_dir, &videos));
    }

    folder::remember(&video_dir);
    println!("📂 Lendo vídeos de: {}", video_dir.display());
    println!(
        "📝 Marcações em: {}",
        video_dir.join(curation::CURATION_FILE).display()
    );

    diag::step("marcações lidas");
    let analysis = colors::Analysis::load(&video_dir);
    diag::step("análise lida");
    let state = state::AppState::new(std::sync::Arc::new(store::Disk), video_dir, curation)
        .with_style(style::load())
        .with_analysis(analysis);
    run_app(state);
}

fn run_app(state: state::AppState) {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Curador de Vídeos em Loop")
            .with_app_id("video-loop-curator")
            .with_icon(app::icon())
            .with_inner_size([1280.0, 720.0]),
        ..Default::default()
    };
    diag::step("abrindo a janela");
    let result = eframe::run_native(
        "Curador de Vídeos em Loop",
        options,
        Box::new(|cc| Ok(Box::new(app::CuratorApp::new(cc, state)))),
    );
    match result {
        Ok(()) => diag::step("fechado"),
        Err(e) => diag::fatal(&format!("Erro ao abrir a janela: {}", e)),
    }
}
