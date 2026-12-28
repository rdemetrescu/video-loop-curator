//! Os dados de um vídeo (resolução, duração, peso...), como aparecem em texto
//! e o que neles merece alerta. Não depende da interface: serve à barra, à
//! galeria e ao terminal.

/// Número com vírgula decimal e até duas casas: "30", "29,97".
pub fn fmt_number(x: f64) -> String {
    if (x - x.round()).abs() < 0.005 {
        format!("{}", x.round() as i64)
    } else {
        format!("{:.2}", x)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    }
}

/// Taxas que o YouTube recomenda para receber vídeos (SDR), em Mbps, por
/// linhas (o lado menor do vídeo): (linhas, até 30 fps, de 48 a 60 fps).
/// Do 4K e do 8K, o maior valor da faixa. Fonte: "Configurações
/// recomendadas de codificação de envio do YouTube",
/// <https://support.google.com/youtube/answer/1722171?hl=pt-BR#zippy=%2Ctaxa-de-bits>.
pub const YOUTUBE_MBPS: &[(f64, f64, f64)] = &[
    (360.0, 1.0, 1.5),
    (480.0, 2.5, 4.0),
    (720.0, 5.0, 7.5),
    (1080.0, 8.0, 12.0),
    (1440.0, 16.0, 24.0),
    (2160.0, 45.0, 68.0),
    (4320.0, 160.0, 240.0),
];

/// Taxa de bits acima da qual o vídeo é pesado demais para a resolução e o
/// fps dele: a que o YouTube recomenda para recebê-lo (com qualidade de
/// sobra, já que ele ainda vai recomprimir). Entre duas linhas da tabela, e
/// entre 30 e 48 fps, um valor intermediário. Vídeo em pé conta pelo lado
/// menor, como o deitado.
pub fn heavy_limit_mbps(w: i32, h: i32, fps: f64) -> f64 {
    let lines = w.min(h) as f64;
    let at = |i: usize| {
        let (_, std, high) = YOUTUBE_MBPS[i];
        let t = ((fps - 30.0) / (48.0 - 30.0)).clamp(0.0, 1.0);
        std + t * (high - std)
    };
    let last = YOUTUBE_MBPS.len() - 1;
    match YOUTUBE_MBPS.iter().position(|(l, _, _)| lines <= *l) {
        Some(0) => at(0),
        None => at(last),
        Some(i) => {
            let (l0, l1) = (YOUTUBE_MBPS[i - 1].0, YOUTUBE_MBPS[i].0);
            let t = (lines - l0) / (l1 - l0);
            at(i - 1) + t * (at(i) - at(i - 1))
        }
    }
}

/// Destaque de uma parte dos dados do vídeo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Alert {
    None,
    /// Selo laranja: resolução ou proporção que não casam com a tela.
    Warn,
    /// Selo vermelho: taxa de bits acima de [`heavy_limit_mbps`].
    Heavy,
    /// Selo roxo: corte na volta do loop (ver `loopcut.rs`).
    Cut,
    /// Selo vermelho: o vídeo tem som (no culto, tocaria junto com a banda).
    Audio,
}

/// O que é cada parte da linha de dados do vídeo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Resolution,
    Aspect,
    Duration,
    Fps,
    Size,
    Bitrate,
    Cut,
    Audio,
}

impl Field {
    /// Dica ao passar o mouse (a linha não tem rótulos: a unidade de cada
    /// número já diz o que ele é).
    pub fn hint(self) -> &'static str {
        match self {
            Field::Resolution => "Resolução do vídeo",
            Field::Aspect => "Proporção do vídeo",
            Field::Duration => "Duração",
            Field::Fps => "Quadros por segundo",
            Field::Size => "Tamanho do arquivo",
            Field::Bitrate => "Taxa de bits: quanto do arquivo se gasta por segundo de vídeo",
            Field::Cut => "A volta do loop tem um corte visível (j toca a emenda)",
            Field::Audio => "O vídeo tem som: Shift+S grava uma cópia sem som",
        }
    }

    /// Grupo por assunto: entre grupos, um espaço maior.
    pub fn group(self) -> u8 {
        match self {
            Field::Resolution | Field::Aspect => 0,
            Field::Duration | Field::Fps => 1,
            Field::Size | Field::Bitrate => 2,
            Field::Cut => 3,
            Field::Audio => 4,
        }
    }
}

/// Uma parte da linha de dados do vídeo.
#[derive(Clone, PartialEq, Debug)]
pub struct InfoField {
    pub kind: Field,
    pub text: String,
    pub alert: Alert,
}

/// Dados do vídeo atual mostrados ao lado do nome. O que ainda não se sabe
/// (o mpv não abriu o vídeo, ou na galeria) fica de fora.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct VideoInfo {
    /// Largura × altura como o vídeo aparece (já com rotação e aspecto).
    pub size: Option<(i32, i32)>,
    /// Largura × altura da tela onde o vídeo é exibido (o projetor, quando
    /// projetando), em pixels físicos.
    pub screen: Option<(i32, i32)>,
    /// A tela simulada (janela de monitores), se ligada: os selos comparam
    /// com ela.
    pub simulated: Option<(i32, i32)>,
    /// Projetando com a tela simulada: se ela está no tamanho real (r) ou
    /// ampliada, o maior possível.
    pub simulated_exact: Option<bool>,
    /// Tamanho do arquivo, em bytes.
    pub bytes: Option<u64>,
    /// Duração, em segundos.
    pub duration: Option<f64>,
    pub fps: Option<f64>,
    /// Nível do alerta de taxa de bits (nas configurações).
    pub bitrate_alert: crate::settings::BitrateAlert,
    /// Corte na volta do loop (a razão medida), se passou do limite.
    pub loop_cut: Option<f32>,
    /// O arquivo tem som (None: ainda não se sabe).
    pub audio: Option<bool>,
}

impl VideoInfo {
    /// Com as medidas de um vídeo (do mpv ou do ffprobe); o resto, vazio.
    pub fn measured(
        probe: crate::ffmpeg::Probe,
        bytes: Option<u64>,
        bitrate_alert: crate::settings::BitrateAlert,
    ) -> Self {
        VideoInfo {
            size: probe.size,
            fps: probe.fps,
            duration: probe.duration,
            bytes,
            bitrate_alert,
            ..Default::default()
        }
    }

    /// "1920×1080 · 16:9 · 15 s · 30 fps · 12,3 MB · 6,5 Mbps".
    #[cfg(test)]
    pub fn label(&self, speed: f64) -> String {
        let parts: Vec<_> = self.parts(speed).into_iter().map(|(t, _)| t).collect();
        parts.join(" · ")
    }

    /// As partes da linha (texto e destaque), na ordem em que aparecem.
    pub fn parts(&self, speed: f64) -> Vec<(String, Alert)> {
        self.fields(speed)
            .into_iter()
            .map(|f| (f.text, f.alert))
            .collect()
    }

    /// As partes da linha com o que cada uma é. A ordem agrupa por assunto:
    /// a imagem (resolução, proporção), o tempo (duração, fps) e o peso do
    /// arquivo (tamanho, taxa de bits), para a taxa de bits em vermelho ficar
    /// ao lado do tamanho que ela explica.
    pub fn fields(&self, speed: f64) -> Vec<InfoField> {
        let warn = |w: bool| if w { Alert::Warn } else { Alert::None };
        let mut fields = Vec::new();
        let mut push = |kind, text, alert| fields.push(InfoField { kind, text, alert });
        if let Some((w, h)) = self.size {
            push(
                Field::Resolution,
                format!("{w}×{h}"),
                warn(self.smaller_than_screen()),
            );
            push(
                Field::Aspect,
                crate::aspect::label(w, h),
                warn(self.aspect_differs()),
            );
        }
        if let Some(secs) = self.duration {
            push(Field::Duration, duration_label(secs), Alert::None);
        }
        if let Some(fps) = self.fps {
            push(Field::Fps, fps_label(fps, speed), Alert::None);
        }
        if let Some(bytes) = self.bytes {
            push(Field::Size, size_label(bytes), Alert::None);
        }
        if let Some(mbps) = self.mbps() {
            let alert = if self.heavy().is_some() {
                Alert::Heavy
            } else {
                Alert::None
            };
            push(Field::Bitrate, mbps_label(mbps), alert);
        }
        if self.loop_cut.is_some() {
            push(Field::Cut, "corte no loop".to_string(), Alert::Cut);
        }
        if self.audio == Some(true) {
            push(Field::Audio, "com som".to_string(), Alert::Audio);
        }
        fields
    }

    /// Taxa de bits média, em megabits por segundo: o tamanho do arquivo
    /// dividido pela duração (inclui o som, se houver).
    pub fn mbps(&self) -> Option<f64> {
        match (self.bytes, self.duration) {
            (Some(bytes), Some(secs)) if secs > 0.0 => Some(bytes as f64 * 8.0 / secs / 1e6),
            _ => None,
        }
    }

    /// A taxa de bits, se passa do limite para a resolução e o fps do vídeo
    /// ([`heavy_limit_mbps`], vezes o fator do nível do alerta). Sem saber a
    /// resolução, ou com o alerta desligado, nada; sem o fps, conta como 30.
    pub fn heavy(&self) -> Option<f64> {
        let factor = self.bitrate_alert.factor()?;
        let mbps = self.mbps()?;
        let (w, h) = self.size?;
        let limit = heavy_limit_mbps(w, h, self.fps.unwrap_or(30.0)) * factor;
        (mbps > limit).then_some(mbps)
    }

    /// A proporção do vídeo é outra que a da tela (ver [`crate::aspect::differs`]).
    pub fn aspect_differs(&self) -> bool {
        match (self.size, self.simulated.or(self.screen)) {
            (Some(video), Some(screen)) => crate::aspect::differs(video, screen),
            _ => false,
        }
    }

    /// O vídeo é menor que a tela em alguma das medidas (1920×1080 numa tela
    /// 1920×1200 também): para preenchê-la, precisa ser ampliado.
    pub fn smaller_than_screen(&self) -> bool {
        match (self.size, self.simulated.or(self.screen)) {
            (Some((w, h)), Some((sw, sh))) => w < sw || h < sh,
            _ => false,
        }
    }
}

/// Duração: "15 s" até um minuto, depois "1:05" e "1:02:03".
pub fn duration_label(secs: f64) -> String {
    let total = secs.round().max(1.0) as u64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if total < 60 {
        format!("{s} s")
    } else if h == 0 {
        format!("{m}:{s:02}")
    } else {
        format!("{h}:{m:02}:{s:02}")
    }
}

/// Tamanho do arquivo como o Windows mostra (1 MB = 1024 × 1024 bytes):
/// "850 KB", "4,2 MB", "123 MB", "1,5 GB".
pub fn size_label(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    let (value, unit) = if b >= GB {
        (b / GB, "GB")
    } else if b >= MB {
        (b / MB, "MB")
    } else {
        (b / KB, "KB")
    };
    // Uma casa decimal só abaixo de 10 (como "4,2 MB"); acima, número inteiro
    let value = if value < 10.0 {
        (value * 10.0).round() / 10.0
    } else {
        value.round()
    };
    format!("{} {}", fmt_number(value), unit)
}

/// Taxa de bits: "6,5 Mbps" abaixo de 10, depois "15 Mbps".
pub fn mbps_label(mbps: f64) -> String {
    let value = if mbps < 10.0 {
        (mbps * 10.0).round() / 10.0
    } else {
        mbps.round()
    };
    format!("{} Mbps", fmt_number(value))
}

/// "29,97 fps", ou com a tag devagar "30 fps · 0,5× → 15 fps".
pub fn fps_label(fps: f64, speed: f64) -> String {
    if (speed - 1.0).abs() < f64::EPSILON {
        format!("{} fps", fmt_number(fps))
    } else {
        format!(
            "{} fps · {}× → {} fps",
            fmt_number(fps),
            fmt_number(speed),
            fmt_number(fps * speed)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotulo_de_fps() {
        assert_eq!(fps_label(30.0, 1.0), "30 fps");
        assert_eq!(fps_label(29.97002997, 1.0), "29,97 fps");
        assert_eq!(fps_label(30.0, 0.5), "30 fps · 0,5× → 15 fps");
        assert_eq!(fps_label(25.0, 0.5), "25 fps · 0,5× → 12,5 fps");
    }

    #[test]
    fn rotulo_de_duracao() {
        assert_eq!(duration_label(0.4), "1 s");
        assert_eq!(duration_label(10.0), "10 s");
        assert_eq!(duration_label(14.6), "15 s");
        assert_eq!(duration_label(59.4), "59 s");
        assert_eq!(duration_label(60.0), "1:00");
        assert_eq!(duration_label(65.0), "1:05");
        assert_eq!(duration_label(3723.0), "1:02:03");
    }

    #[test]
    fn rotulo_de_tamanho() {
        assert_eq!(size_label(500 * 1024), "500 KB");
        assert_eq!(size_label(4_404_019), "4,2 MB");
        assert_eq!(size_label(123 * 1024 * 1024), "123 MB");
        assert_eq!(size_label(1_610_612_736), "1,5 GB");
    }

    #[test]
    fn linha_de_dados_do_video() {
        let info = VideoInfo {
            size: Some((1920, 1080)),
            bytes: Some(12 * 1024 * 1024),
            fps: Some(30.0),
            duration: Some(15.0),
            ..Default::default()
        };
        assert_eq!(
            info.label(1.0),
            "1920×1080 · 16:9 · 15 s · 30 fps · 12 MB · 6,7 Mbps"
        );
        let gallery = VideoInfo {
            bytes: Some(12 * 1024 * 1024),
            ..Default::default()
        };
        assert_eq!(gallery.label(1.0), "12 MB");
        assert_eq!(VideoInfo::default().label(1.0), "");
    }

    #[test]
    fn alertas_de_proporcao_e_resolucao() {
        let on_fhd = |w, h| VideoInfo {
            size: Some((w, h)),
            screen: Some((1920, 1080)),
            ..Default::default()
        };
        let warns =
            |i: VideoInfo| -> (bool, bool) { (i.smaller_than_screen(), i.aspect_differs()) };
        assert_eq!(warns(on_fhd(1920, 1080)), (false, false));
        assert_eq!(warns(on_fhd(3840, 2160)), (false, false));
        assert_eq!(warns(on_fhd(854, 480)), (true, false));
        assert_eq!(warns(on_fhd(1280, 720)), (true, false));
        assert_eq!(warns(on_fhd(960, 720)), (true, true));
        // Basta uma medida menor
        assert_eq!(warns(on_fhd(1440, 1080)), (true, true));
        let on_wuxga = VideoInfo {
            size: Some((1920, 1080)),
            screen: Some((1920, 1200)),
            ..Default::default()
        };
        assert_eq!(warns(on_wuxga), (true, true));
        assert_eq!(warns(on_fhd(5760, 1080)), (false, true));
        // Os dois são "21:9", mesmo com números um pouco diferentes
        let on_ultrawide = VideoInfo {
            size: Some((2560, 1080)),
            screen: Some((3440, 1440)),
            ..Default::default()
        };
        assert_eq!(warns(on_ultrawide), (true, false));
        // Simulando a tela da igreja (1280×800) num monitor ultrawide
        let simulated = VideoInfo {
            size: Some((1920, 1080)),
            screen: Some((3440, 1440)),
            simulated: Some((1280, 800)),
            ..Default::default()
        };
        assert_eq!(warns(simulated), (false, true));
        let simulated = VideoInfo {
            size: Some((1280, 720)),
            screen: Some((3440, 1440)),
            simulated: Some((1280, 800)),
            ..Default::default()
        };
        assert_eq!(warns(simulated), (true, true));
        // Sem saber a tela, nada de alerta
        let unknown = VideoInfo {
            size: Some((640, 480)),
            ..Default::default()
        };
        assert_eq!(warns(unknown), (false, false));
        let parts = on_fhd(960, 720).parts(1.0);
        assert_eq!(
            parts,
            vec![("960×720".into(), Alert::Warn), ("4:3".into(), Alert::Warn)]
        );
    }

    #[test]
    fn taxa_de_bits() {
        // StoryLoop: 33,7 MB em 18,7 s, Full HD 30 fps (limite 8)
        let heavy = VideoInfo {
            size: Some((1920, 1080)),
            fps: Some(30.0),
            bytes: Some(35_306_985),
            duration: Some(18.7),
            ..Default::default()
        };
        assert_eq!(heavy.parts(1.0)[5], ("15 Mbps".into(), Alert::Heavy));
        let light = VideoInfo {
            bytes: Some(22_292_373),
            duration: Some(30.03),
            ..heavy
        };
        assert_eq!(light.parts(1.0)[5], ("5,9 Mbps".into(), Alert::None));
        // O mesmo peso em 4K é normal
        let uhd = VideoInfo {
            size: Some((3840, 2160)),
            ..heavy
        };
        assert_eq!(uhd.heavy(), None);
        // Sem a resolução, sem alerta
        let unknown = VideoInfo {
            size: None,
            ..heavy
        };
        assert_eq!(unknown.heavy(), None);
        // Folgado: só acima do dobro (16 Mbps); desligado, nunca
        use crate::settings::BitrateAlert;
        let relaxed = |bytes| VideoInfo {
            bytes: Some(bytes),
            bitrate_alert: BitrateAlert::Folgado,
            ..heavy
        };
        assert_eq!(relaxed(35_306_985).heavy(), None);
        assert!(relaxed(40_000_000).heavy().is_some());
        let off = VideoInfo {
            bytes: Some(400_000_000),
            bitrate_alert: BitrateAlert::Desligado,
            ..heavy
        };
        assert_eq!(off.heavy(), None);
        assert_eq!(mbps_label(0.84), "0,8 Mbps");
        // Sem a duração (galeria), sem taxa
        let gallery = VideoInfo {
            bytes: Some(1000),
            ..Default::default()
        };
        assert_eq!(gallery.mbps(), None);
    }

    #[test]
    fn limite_pela_tabela_do_youtube() {
        let near = |a: f64, b: f64| (a - b).abs() < 0.01;
        assert!(near(heavy_limit_mbps(1920, 1080, 30.0), 8.0));
        assert!(near(heavy_limit_mbps(1920, 1080, 29.97), 8.0));
        assert!(near(heavy_limit_mbps(1920, 1080, 60.0), 12.0));
        assert!(near(heavy_limit_mbps(1280, 720, 25.0), 5.0));
        assert!(near(heavy_limit_mbps(3840, 2160, 30.0), 45.0));
        // Em pé conta pelo lado menor
        assert!(near(heavy_limit_mbps(1080, 1920, 30.0), 8.0));
        // Entre 1080 e 1440 linhas, e entre 30 e 48 fps
        assert!(near(heavy_limit_mbps(2240, 1260, 30.0), 12.0));
        assert!(near(heavy_limit_mbps(1920, 1080, 39.0), 10.0));
        // Fora da tabela, as pontas
        assert!(near(heavy_limit_mbps(320, 240, 30.0), 1.0));
        assert!(near(heavy_limit_mbps(15360, 8640, 30.0), 160.0));
    }
}
