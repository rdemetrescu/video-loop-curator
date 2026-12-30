//! As cores de um vídeo: tira alguns quadros com o ffmpeg e calcula o
//! brilho, as cores principais (a paleta) e a família de cor.
//!
//! A família vem só das partes coloridas: pixels quase pretos ou cinzas não
//! contam. Assim uma galáxia escura com estrelas azuladas fica em "Azul";
//! só vídeos realmente sem cor ficam em "Sem cor".

use super::VideoAnalysis;
use crate::ffmpeg::tool;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Quadros por vídeo, espalhados pela duração.
const FRAMES: usize = 8;
const FRAME_W: usize = 96;
const FRAME_H: usize = 54;
/// Máximo de cores (fora o fundo) na paleta de cada vídeo.
const PALETTE_COLORS: usize = 5;
/// Fração das partes coloridas abaixo da qual uma família não entra na paleta.
const PALETTE_MIN_SHARE: f32 = 0.05;
/// Fatia máxima da faixa ocupada pelo fundo (preto/cinza), para as cores
/// continuarem visíveis num vídeo quase todo escuro.
const BACKGROUND_MAX_WIDTH: f32 = 0.4;
/// Nome dos blocos de fundo na paleta.
const BACKGROUND_DARK: &str = "Fundo escuro";
const BACKGROUND_LIGHT: &str = "Fundo claro";
/// Croma (OKLab) abaixo do qual o pixel é considerado cinza/preto.
const MIN_CHROMA: f32 = 0.03;
/// Croma médio abaixo do qual o vídeo todo é "Sem cor".
const NEUTRAL_MEAN_CHROMA: f32 = 0.012;
/// Croma a partir do qual o pixel tem cor forte, de verdade.
const STRONG_CHROMA: f32 = 0.06;
/// Fração da imagem com cor forte abaixo da qual o vídeo é "Sem cor", por
/// mais pixels levemente tingidos que tenha: um céu cinza com um leve tom
/// amarelado não é amarelo. (Nos vídeos medidos, os que têm cor, mesmo
/// pouca, passam de 0,8%; os cinzas tingidos ficam em 0–0,1%.)
const NEUTRAL_STRONG_SHARE: f32 = 0.005;
/// Mas uma cor apagada e uniforme é cor (um mar ou uma seda em ciano
/// acinzentado): sem cor forte, o vídeo fica com a família se as partes
/// coloridas puxam todas para o mesmo lado (concentração, de 0 a 1, ao menos
/// `COHERENT_MIN_CONCENTRATION`) e cobrem ao menos `COHERENT_MIN_SHARE` da
/// imagem. (Nos vídeos medidos, as cores apagadas que o olho vê ficam em
/// 0,96–1; os cinzas tingidos, com tons para vários lados, em 0,70–0,79.)
const COHERENT_MIN_CONCENTRATION: f32 = 0.9;
const COHERENT_MIN_SHARE: f32 = 0.05;
/// Sem uma família com mais que esta fração das cores, e com as cores
/// juntas num lado do círculo (concentração ao menos `MIX_MIN_CONCENTRATION`,
/// de 0 a 1), a família vem do matiz médio: azul com rosa é roxo.
const MIX_MAX_TOP_SHARE: f32 = 0.5;
const MIX_MIN_CONCENTRATION: f32 = 0.6;
/// Laranja ou amarelo apagado e claro é "Bege" (pão, madeira, papel): até
/// as partes mais vivas (os 10% de pixels coloridos com mais croma) ficam
/// abaixo de `BEIGE_MAX_VIVID`, e o brilho médio das partes coloridas passa
/// de `BEIGE_MIN_BRIGHTNESS`. O brilho separa o bege das fagulhas e luzes
/// douradas num fundo preto, tão apagadas quanto ele mas escuras (e que o
/// olho vê douradas).
const BEIGE_MAX_VIVID: f32 = 0.075;
const BEIGE_MIN_BRIGHTNESS: f32 = 0.40;
pub const BEIGE: &str = "Bege";

/// Famílias de cor pelo matiz OKLCh (graus): limite superior de cada faixa.
/// (Referências: vermelho 29°, laranja 53°, amarelo 97°, verde 142°,
/// ciano 195°, azul 264°, roxo 294°, magenta 328°, rosa-choque 353°.)
const FAMILIES: &[(f32, &str)] = &[
    (10.0, "Rosa"),
    (40.0, "Vermelho"),
    (75.0, "Laranja"),
    (120.0, "Amarelo"),
    (170.0, "Verde"),
    (225.0, "Ciano"),
    (280.0, "Azul"),
    (320.0, "Roxo"),
    (360.0, "Rosa"),
];
pub const NEUTRAL: &str = "Sem cor";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Swatch {
    /// "#rrggbb"
    pub cor: String,
    /// Largura na faixa da paleta (0–1; a soma dá 1).
    pub peso: f32,
    /// Família ("Azul"...) ou "Fundo escuro"/"Fundo claro".
    pub nome: String,
    /// Fração que representa: das partes coloridas (cores) ou da imagem
    /// (fundo).
    pub parte: f32,
}

// ------------------------------------------------------------ cores

/// sRGB (0–255) → OKLab (L, a, b).
fn oklab(rgb: [u8; 3]) -> [f32; 3] {
    let lin = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(rgb[0]), lin(rgb[1]), lin(rgb[2]));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// Família pelo matiz OKLCh, em graus.
fn family_of_hue(hue: f32) -> &'static str {
    let h = hue.rem_euclid(360.0);
    FAMILIES
        .iter()
        .find(|(max, _)| h < *max)
        .map(|(_, name)| *name)
        .unwrap_or("Vermelho")
}

/// Analisa os pixels (RGB) de todos os quadros de um vídeo.
fn analyze_pixels(pixels: &[[u8; 3]], bytes: u64) -> VideoAnalysis {
    let n = pixels.len().max(1) as f32;
    let labs: Vec<[f32; 3]> = pixels.iter().map(|p| oklab(*p)).collect();
    let brightness = labs.iter().map(|l| l[0]).sum::<f32>() / n;
    let mean_chroma = labs.iter().map(chroma).sum::<f32>() / n;
    let strong = labs.iter().filter(|l| chroma(l) >= STRONG_CHROMA).count() as f32 / n;

    // Peso de cada família = soma do croma dos pixels coloridos; e a soma
    // das cores como vetores (a, b), para o matiz médio
    let mut mass: BTreeMap<&str, f32> = BTreeMap::new();
    let (mut sum_a, mut sum_b, mut total) = (0.0f32, 0.0f32, 0.0f32);
    // Croma de cada pixel colorido e o brilho somado (pesado pelo croma), para o bege
    let mut chromas = Vec::new();
    let mut lightness = 0.0f32;
    for l in &labs {
        let c = chroma(l);
        if c >= MIN_CHROMA {
            let hue = l[2].atan2(l[1]).to_degrees();
            *mass.entry(family_of_hue(hue)).or_default() += c;
            sum_a += l[1];
            sum_b += l[2];
            total += c;
            chromas.push(c);
            lightness += l[0] * c;
        }
    }
    let top = mass.iter().max_by(|a, b| a.1.total_cmp(b.1));
    // O quanto as cores puxam para o mesmo matiz (1: todas iguais)
    let concentration = (sum_a * sum_a + sum_b * sum_b).sqrt() / total.max(1e-6);
    let coherent = concentration >= COHERENT_MIN_CONCENTRATION
        && chromas.len() as f32 / n >= COHERENT_MIN_SHARE;
    let neutral = mean_chroma < NEUTRAL_MEAN_CHROMA || (strong < NEUTRAL_STRONG_SHARE && !coherent);
    let family = if neutral {
        NEUTRAL
    } else {
        match top {
            None => NEUTRAL,
            Some((f, m)) => {
                // Famílias vizinhas quase empatadas (o céu do entardecer:
                // azul, rosa e roxo): vale a mistura delas
                if *m / total.max(1e-6) <= MIX_MAX_TOP_SHARE
                    && concentration >= MIX_MIN_CONCENTRATION
                {
                    family_of_hue(sum_b.atan2(sum_a).to_degrees())
                } else {
                    f
                }
            }
        }
    };

    let family = if matches!(family, "Laranja" | "Amarelo") {
        chromas.sort_by(f32::total_cmp);
        let vivid = chromas[chromas.len() * 9 / 10];
        if vivid < BEIGE_MAX_VIVID && lightness / total >= BEIGE_MIN_BRIGHTNESS {
            BEIGE
        } else {
            family
        }
    } else {
        family
    };

    VideoAnalysis {
        familia: family.to_string(),
        brilho: round3(brightness),
        saturacao: round3(mean_chroma),
        paleta: palette(pixels, &labs),
        bytes,
        emenda: None,
        som: None,
    }
}

/// Croma (intensidade da cor) de uma cor OKLab: 0 é cinza.
fn chroma(lab: &[f32; 3]) -> f32 {
    (lab[1] * lab[1] + lab[2] * lab[2]).sqrt()
}

fn round3(x: f32) -> f32 {
    (x * 1000.0).round() / 1000.0
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// Média RGB dos pixels escolhidos.
fn mean_rgb<'a>(pixels: impl Iterator<Item = &'a [u8; 3]>) -> [u8; 3] {
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for p in pixels {
        for d in 0..3 {
            sum[d] += p[d] as u64;
        }
        n += 1;
    }
    sum.map(|s| (s / n.max(1)) as u8)
}

/// Paleta pensada para mostrar quais cores aparecem, não quanto espaço
/// ocupam: o fundo (pixels sem cor, em até dois tons) fica com uma fatia
/// limitada da faixa, e cada família de cor com pelo menos 5% das partes
/// coloridas ganha um bloco, na cor dos seus pixels mais vivos. Assim um
/// pouco de vermelho num vídeo escuro e azul ainda aparece.
fn palette(pixels: &[[u8; 3]], labs: &[[f32; 3]]) -> Vec<Swatch> {
    let total = pixels.len().max(1) as f32;
    // Pixels coloridos por família: (índice, croma)
    let mut families: BTreeMap<&str, Vec<(usize, f32)>> = BTreeMap::new();
    let mut neutral = Vec::new();
    for (i, l) in labs.iter().enumerate() {
        let c = chroma(l);
        if c >= MIN_CHROMA {
            let hue = l[2].atan2(l[1]).to_degrees();
            families.entry(family_of_hue(hue)).or_default().push((i, c));
        } else {
            neutral.push(i);
        }
    }
    let mass = |v: &Vec<(usize, f32)>| v.iter().map(|(_, c)| c).sum::<f32>();
    let colored_mass: f32 = families.values().map(mass).sum();
    // (família, fração das partes coloridas, pixels)
    type FamilyPixels<'a> = (&'a str, f32, Vec<(usize, f32)>);
    let mut colors: Vec<FamilyPixels> = families
        .into_iter()
        .map(|(f, v)| (f, mass(&v) / colored_mass.max(1e-6), v))
        .filter(|(_, share, _)| *share >= PALETTE_MIN_SHARE)
        .collect();
    colors.sort_by(|a, b| b.1.total_cmp(&a.1));
    colors.truncate(PALETTE_COLORS);

    // Fundo: tons escuro e claro (cada um só se tiver pelo menos 10% do fundo)
    let (dark, light): (Vec<usize>, Vec<usize>) = neutral.iter().partition(|i| labs[**i][0] < 0.6);
    let backgrounds: Vec<(&str, Vec<usize>)> = [(BACKGROUND_DARK, dark), (BACKGROUND_LIGHT, light)]
        .into_iter()
        .filter(|(_, v)| !v.is_empty() && v.len() as f32 >= 0.1 * neutral.len() as f32)
        .collect();
    let background_area = neutral.len() as f32 / total;
    let background_width = if colors.is_empty() {
        1.0
    } else {
        background_area.min(BACKGROUND_MAX_WIDTH)
    };
    let kept_neutral: usize = backgrounds.iter().map(|(_, v)| v.len()).sum();

    let mut swatches = Vec::new();
    for (name, v) in &backgrounds {
        let part = v.len() as f32 / kept_neutral.max(1) as f32;
        swatches.push(Swatch {
            cor: hex(mean_rgb(v.iter().map(|i| &pixels[*i]))),
            peso: round3(background_width * part),
            nome: name.to_string(),
            parte: round3(v.len() as f32 / total),
        });
    }
    let colors_width = if backgrounds.is_empty() {
        1.0
    } else {
        1.0 - background_width
    };
    let kept_share: f32 = colors.iter().map(|(_, s, _)| s).sum();
    for (name, share, mut v) in colors {
        // A cor do bloco: média do quarto mais vivo dos pixels da família
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top = v.len().div_ceil(4);
        swatches.push(Swatch {
            cor: hex(mean_rgb(v[..top].iter().map(|(i, _)| &pixels[*i]))),
            peso: round3(colors_width * share / kept_share),
            nome: name.to_string(),
            parte: round3(share),
        });
    }
    swatches
}

/// Um quadro reduzido (FRAME_W×FRAME_H, RGB) no instante `secs`.
fn frame_at(path: &Path, secs: f64) -> Result<Vec<[u8; 3]>, String> {
    let out = tool("ffmpeg")
        // -nostdin: sem ele, rodando pelo terminal (--analisar), o ffmpeg lê
        // as teclas digitadas (e "q" o interrompe)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-ss",
            &format!("{:.3}", secs),
            "-i",
        ])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={}:{}:flags=area", FRAME_W, FRAME_H),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("ffmpeg: {}", e))?;
    if out.stdout.len() != FRAME_W * FRAME_H * 3 {
        return Err(format!(
            "ffmpeg não devolveu o quadro: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout.as_chunks::<3>().0.to_vec())
}

pub(super) fn analyze_colors(
    path: &Path,
    duration: f64,
    bytes: u64,
) -> Result<VideoAnalysis, String> {
    let mut pixels = Vec::with_capacity(FRAMES * FRAME_W * FRAME_H);
    for k in 0..FRAMES {
        let t = duration * (k as f64 + 0.5) / FRAMES as f64;
        pixels.extend(frame_at(path, t)?);
    }
    Ok(analyze_pixels(&pixels, bytes))
}

/// Grupos de cor (as famílias dos vídeos e quantos há em cada uma), do maior
/// para o menor.
pub fn group_counts<'a>(families: impl Iterator<Item = &'a str>) -> Vec<(String, usize)> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for family in families {
        *count.entry(family).or_default() += 1;
    }
    let mut groups: Vec<_> = count.into_iter().map(|(f, n)| (f.to_string(), n)).collect();
    groups.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family(rgb: [u8; 3]) -> &'static str {
        let l = oklab(rgb);
        family_of_hue(l[2].atan2(l[1]).to_degrees())
    }

    #[test]
    fn familias_das_cores_basicas() {
        assert_eq!(family([255, 0, 0]), "Vermelho");
        assert_eq!(family([255, 128, 0]), "Laranja");
        assert_eq!(family([255, 220, 0]), "Amarelo");
        assert_eq!(family([0, 200, 0]), "Verde");
        assert_eq!(family([0, 220, 220]), "Ciano");
        assert_eq!(family([0, 0, 255]), "Azul");
        assert_eq!(family([128, 0, 255]), "Roxo");
        assert_eq!(family([255, 0, 160]), "Rosa");
    }

    #[test]
    fn fundo_preto_com_pontos_azuis_e_azul() {
        // 95% preto + 5% de "estrelas" azuladas: a cor vem das estrelas
        let mut px = vec![[3u8, 3, 8]; 950];
        px.extend(vec![[90u8, 140, 255]; 50]);
        let v = analyze_pixels(&px, 0);
        assert_eq!(v.familia, "Azul");
        assert!(v.brilho < 0.2);
        // Só cinzas: neutro
        let v = analyze_pixels(&vec![[40u8, 40, 40]; 1000], 0);
        assert_eq!(v.familia, NEUTRAL);
        assert_eq!(v.paleta.len(), 1);
        assert_eq!(v.paleta[0].nome, BACKGROUND_DARK);
        assert_eq!(v.paleta[0].peso, 1.0);
    }

    #[test]
    fn cinza_levemente_tingido_e_sem_cor() {
        // Céu cinza com leves tons amarelados e lilases (como
        // crucifixion_clouds): os pixels passam do mínimo para contar como
        // coloridos, mas nenhum tem cor forte, e os tons puxam para lados
        // diferentes
        let mut px = vec![[77u8, 70, 78]; 200];
        px.extend(vec![[220u8, 212, 185]; 500]);
        px.extend(vec![[175u8, 170, 200]; 300]);
        let v = analyze_pixels(&px, 0);
        assert_eq!(v.familia, NEUTRAL);
        // Ciano apagado e uniforme (como Dark_and_Silky): sem cor forte,
        // mas tudo puxa para o mesmo lado
        let mut px = vec![[55u8, 96, 100]; 700];
        px.extend(vec![[40u8, 45, 45]; 300]);
        assert_eq!(analyze_pixels(&px, 0).familia, "Ciano");
        // O mesmo ciano em só 3% da imagem não basta
        let mut px = vec![[55u8, 96, 100]; 30];
        px.extend(vec![[40u8, 45, 45]; 970]);
        assert_eq!(analyze_pixels(&px, 0).familia, NEUTRAL);
        // Pouca cor forte, mas o bastante: 1% de estrelas azuis
        let mut px = vec![[3u8, 3, 8]; 990];
        px.extend(vec![[60u8, 120, 255]; 10]);
        assert_eq!(analyze_pixels(&px, 0).familia, "Azul");
    }

    #[test]
    fn azul_com_rosa_e_roxo() {
        // Entardecer: azul (40%) e rosa (35%) quase empatados, um pouco de
        // roxo: pela maior fatia daria azul; a mistura é roxa
        let mut px = vec![[40u8, 50, 150]; 400];
        px.extend(vec![[190u8, 90, 140]; 350]);
        px.extend(vec![[110u8, 70, 150]; 250]);
        assert_eq!(analyze_pixels(&px, 0).familia, "Roxo");
        // Cores opostas (azul e laranja): a mistura não vale, fica a maior
        let mut px = vec![[40u8, 70, 200]; 450];
        px.extend(vec![[230u8, 120, 30]; 400]);
        px.extend(vec![[200u8, 40, 40]; 150]);
        assert_eq!(analyze_pixels(&px, 0).familia, "Azul");
    }

    #[test]
    fn laranja_apagado_e_claro_e_bege() {
        // Pão sobre a mesa: laranja apagado e claro
        let mut px = vec![[50u8, 45, 42]; 500];
        px.extend(vec![[170u8, 135, 105]; 500]);
        assert_eq!(analyze_pixels(&px, 0).familia, BEIGE);
        // Fagulhas douradas num fundo preto: tão apagadas, mas escuras
        let mut px = vec![[5u8, 4, 3]; 500];
        px.extend(vec![[90u8, 60, 25]; 500]);
        assert_eq!(analyze_pixels(&px, 0).familia, "Laranja");
        // Laranja vivo e claro continua laranja
        let mut px = vec![[50u8, 45, 42]; 500];
        px.extend(vec![[240u8, 140, 40]; 500]);
        assert_eq!(analyze_pixels(&px, 0).familia, "Laranja");
    }

    #[test]
    fn paleta_mostra_cor_minoritaria_num_video_escuro() {
        // 80% fundo escuro, 15% azul, 5% vermelho escuro (como faíscas)
        let mut px = vec![[20u8, 20, 26]; 800];
        px.extend(vec![[40u8, 90, 220]; 150]);
        px.extend(vec![[150u8, 20, 20]; 50]);
        let v = analyze_pixels(&px, 0);
        assert_eq!(v.familia, "Azul");
        let names: Vec<&str> = v.paleta.iter().map(|s| s.nome.as_str()).collect();
        assert_eq!(names, [BACKGROUND_DARK, "Azul", "Vermelho"]);
        // O fundo fica limitado; as larguras somam 1
        assert!((v.paleta[0].peso - BACKGROUND_MAX_WIDTH).abs() < 1e-3);
        let sum: f32 = v.paleta.iter().map(|s| s.peso).sum();
        assert!((sum - 1.0).abs() < 0.01);
        // O bloco vermelho é vermelho (não a média com o fundo)
        assert_eq!(v.paleta[2].cor, "#961414");
        assert!(v.paleta[2].parte > 0.1);
    }
}
