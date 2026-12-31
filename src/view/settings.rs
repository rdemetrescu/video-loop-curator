//! A janela de configurações (Ctrl+,) e as abas dela.

use super::*;
use crate::settings::{AutoAnalysis, BitrateAlert, Decoding, Settings};

/// Abas da janela de configurações.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum SettingsTab {
    #[default]
    Bitrate,
    Analysis,
    Video,
}

impl SettingsTab {
    const ALL: [SettingsTab; 3] = [
        SettingsTab::Bitrate,
        SettingsTab::Analysis,
        SettingsTab::Video,
    ];

    fn label(self) -> &'static str {
        match self {
            SettingsTab::Bitrate => "Alerta de bitrate",
            SettingsTab::Analysis => "Análise de vídeos",
            SettingsTab::Video => "Vídeo",
        }
    }
}

/// O que a aba Análise de vídeos mostra.
pub struct AnalysisStatus<'a> {
    /// Analisando agora: (feitos, total).
    pub running: Option<(usize, usize)>,
    /// Vídeos da pasta ainda sem análise.
    pub pending: usize,
    /// Vídeos da pasta.
    pub total: usize,
    /// O que deu errado na última análise.
    pub error: Option<&'a str>,
}

/// O que mudou na janela de configurações.
pub enum SettingsEvent {
    Changed(Settings),
    /// Botão "Analisar agora".
    AnalyzeNow,
    /// Botão "Analisar tudo de novo": todos os vídeos, do zero.
    AnalyzeAll,
}

/// Página do YouTube com a tabela de taxas, já aberta na parte das taxas.
pub const YOUTUBE_BITRATES_URL: &str =
    "https://support.google.com/youtube/answer/1722171?hl=pt-BR#zippy=%2Ctaxa-de-bits";

/// Janela de configurações (Ctrl+,), com as abas na lateral.
pub fn draw_settings_panel(
    ctx: &egui::Context,
    bar: BottomBar,
    open: &mut bool,
    tab: &mut SettingsTab,
    settings: &Settings,
    analysis: &AnalysisStatus,
) -> Option<SettingsEvent> {
    let mut new = settings.clone();
    let mut analyze = None;
    // Abre no centro, mas dá para arrastar (para ver a galeria ao mudar o
    // nível do alerta)
    let placement = Placement::Draggable {
        pivot: Align2::CENTER_CENTER,
        pos: bar.free_rect(ctx).center(),
    };
    dialog::window(ctx, "configuracoes", "Configurações", placement)
        .open(open)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(150.0);
                    let label = |t: SettingsTab| t.label().to_string();
                    if let Some(t) = choice(
                        ui,
                        "Abas",
                        &SettingsTab::ALL,
                        *tab,
                        label,
                        OptionsLook::Tabs,
                    ) {
                        *tab = t;
                    }
                    ui.add_space(SECTION_GAP);
                    ui.label(RichText::new(app_version()).color(NOTE_COLOR));
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(380.0);
                    match tab {
                        SettingsTab::Bitrate => bitrate_tab(ui, &mut new),
                        SettingsTab::Analysis => analyze = analysis_tab(ui, &mut new, analysis),
                        SettingsTab::Video => video_tab(ui, &mut new),
                    }
                });
            });
        });
    if let Some(all) = analyze {
        Some(if all {
            SettingsEvent::AnalyzeAll
        } else {
            SettingsEvent::AnalyzeNow
        })
    } else {
        (new != *settings).then_some(SettingsEvent::Changed(new))
    }
}

/// Aba Vídeo: quem decodifica e a suavização, para computadores modestos.
fn video_tab(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.label(
        "Se o vídeo grande fica preto, rosa ou travando, mas as prévias da \
         galeria aparecem, teste as opções abaixo com o vídeo aberto: \
         valem na hora e ficam gravadas neste computador.",
    );
    ui.add_space(8.0);
    ui.strong("Decodificação do vídeo:");
    let label = |d: Decoding| d.label().to_string();
    if let Some(d) = choice(
        ui,
        "Decodificação do vídeo",
        &Decoding::ALL,
        settings.decodificacao,
        label,
        OptionsLook::Radio,
    ) {
        settings.decodificacao = d;
    }
    note(
        ui,
        "No automático, o Windows usa a placa de vídeo com cópia. Direto, \
         algumas placas antigas mostram o vídeo rosa ou roxo; o processador \
         funciona em qualquer máquina, mas um vídeo 4K pode não dar conta.",
    );
    ui.add_space(8.0);
    ui.checkbox(&mut settings.suavizacao, "Suavização do movimento");
    note(
        ui,
        "Deixa o movimento mais suave em telas de 60 Hz (vídeos de 24 ou 25 \
         fps e a tag devagar), mas pesa mais na placa de vídeo. Desligue se o \
         vídeo aparece, mas trava.",
    );
    ui.add_space(8.0);
    ui.strong("Registro do vídeo (para diagnóstico):");
    match crate::player::log_path() {
        Some(path) => {
            note(
                ui,
                "Se o vídeo não aparecer, mande este arquivo para quem cuida \
                 do app (ele é refeito a cada abertura):",
            );
            // Numa linha própria, para quebrar se o caminho for comprido
            // (no Windows, C:\Users\<nome>\AppData\Roaming\...)
            ui.label(RichText::new(path.display().to_string()).monospace());
            if ui.small_button("Copiar o caminho").clicked() {
                ui.ctx().copy_text(path.display().to_string());
            }
        }
        None => note(ui, "Pasta de configuração desconhecida."),
    }
}

/// Aba Análise. Devolve o botão clicado: `Some(false)` em "Analisar agora",
/// `Some(true)` em "Analisar tudo de novo".
fn analysis_tab(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    status: &AnalysisStatus,
) -> Option<bool> {
    ui.label(
        "A análise abre alguns quadros de cada vídeo com o ffmpeg e mede as \
         cores (para o filtro de cor e a paleta da barra) e a emenda do loop \
         (para o selo roxo \"corte no loop\" e o filtro de emenda). Leva de uma fração \
         de segundo a alguns segundos por vídeo, e fica guardada no \
         analise.json da pasta: cada vídeo só é analisado de novo se o \
         arquivo mudar.",
    );
    ui.add_space(8.0);
    ui.strong("Analisar os vídeos novos automaticamente:");
    let label = |a: AutoAnalysis| a.label().to_string();
    if let Some(a) = choice(
        ui,
        "Analisar os vídeos novos",
        &AutoAnalysis::ALL,
        settings.analise_automatica,
        label,
        OptionsLook::Radio,
    ) {
        settings.analise_automatica = a;
    }
    note(
        ui,
        "Vale ao abrir a pasta e quando aparecem vídeos novos nela com o app \
         aberto (copiados para a pasta, por exemplo).",
    );
    ui.add_space(8.0);
    // Some(false): analisar os que faltam; Some(true): todos de novo
    let mut clicked = None;
    match status.running {
        Some((done, total)) => {
            let frac = if total == 0 {
                0.0
            } else {
                done as f32 / total as f32
            };
            ui.label("Analisando os vídeos…");
            ui.add(
                egui::ProgressBar::new(frac)
                    .text(format!("{} de {}", done, total))
                    .desired_width(260.0),
            );
            note(ui, "Dá para continuar usando o app enquanto isso.");
        }
        None => {
            let label = if status.pending > 0 {
                format!("Analisar agora ({} sem análise)", status.pending)
            } else {
                "Analisar agora".to_string()
            };
            if ui
                .add_enabled(status.pending > 0, egui::Button::new(label))
                .clicked()
            {
                clicked = Some(false);
            }
            if status.pending == 0 && status.total > 0 {
                note(ui, "Todos os vídeos desta pasta já foram analisados.");
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(status.total > 0, egui::Button::new("Analisar tudo de novo"))
                .clicked()
            {
                clicked = Some(true);
            }
            note(
                ui,
                "Refaz a análise de todos os vídeos desta pasta, inclusive os já \
                 analisados (numa pasta grande, leva alguns minutos). Até terminar, \
                 vale a análise de antes.",
            );
        }
    }
    if let Some(e) = status.error {
        ui.colored_label(ERROR_RED, e);
    }
    clicked
}

fn bitrate_tab(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.label(
        "A taxa de bits (Mbps) é quanto do arquivo se gasta por segundo de \
         vídeo. Acima de certo ponto, o arquivo só fica maior e mais pesado \
         para o computador tocar, sem melhora visível na projeção.",
    );
    ui.add_space(4.0);
    ui.label(
        "O vídeo que passa da taxa que o YouTube recomenda para a resolução e \
         o fps dele fica em vermelho na barra e na galeria. Shift+C grava uma \
         cópia mais leve.",
    );
    ui.add_space(4.0);
    ui.label(
        "Por que o YouTube? Os vídeos continuam sendo para projetar no \
         culto (Holyrics ou outro programa); nada vai para o YouTube. Não existe uma tabela oficial para projeção, e a \
         do YouTube é pública e generosa: diz quanto basta para um vídeo \
         chegar com qualidade alta. Serve só de régua.",
    );
    ui.add_space(8.0);
    ui.strong("Marcar em vermelho:");
    let label = |b: BitrateAlert| b.label().to_string();
    if let Some(b) = choice(
        ui,
        "Marcar em vermelho",
        &BitrateAlert::ALL,
        settings.alerta_bitrate,
        label,
        OptionsLook::Radio,
    ) {
        settings.alerta_bitrate = b;
    }
    note(
        ui,
        "Folgado serve para telões grandes com um computador forte.",
    );
    ui.add_space(8.0);
    ui.strong("Taxas recomendadas pelo YouTube (Mbps)");
    egui::Grid::new("tabela-youtube")
        .striped(true)
        .num_columns(3)
        .spacing(Vec2::new(24.0, 4.0))
        .show(ui, |ui| {
            ui.strong("Resolução");
            ui.strong("24, 25 ou 30 fps");
            ui.strong("48, 50 ou 60 fps");
            ui.end_row();
            let rows = [
                ("8K", "80–160", "120–240"),
                ("4K (2160p)", "35–45", "53–68"),
                ("2K (1440p)", "16", "24"),
                ("1080p", "8", "12"),
                ("720p", "5", "7,5"),
                ("480p", "2,5", "4"),
                ("360p", "1", "1,5"),
            ];
            for (name, std, high) in rows {
                ui.label(name);
                ui.label(std);
                ui.label(high);
                ui.end_row();
            }
        });
    ui.add_space(4.0);
    note(
        ui,
        "No 4K e no 8K, vale o maior valor da faixa. Entre duas linhas, e \
         entre 30 e 48 fps, um valor intermediário. Vídeo em pé conta pelo \
         lado menor.",
    );
    ui.hyperlink_to(
        "Fonte: Configurações recomendadas de codificação de envio do YouTube",
        YOUTUBE_BITRATES_URL,
    );
}

/// Parágrafo de explicação. (O cinza padrão do egui é escuro demais para ler
/// parágrafos.)
fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(NOTE_COLOR));
}
