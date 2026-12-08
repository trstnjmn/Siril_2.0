//! Minimaler FITS-Leser für die Vorschau.
//! Unterstützt die von siril-cli erzeugten Formate: BITPIX 16, -32 und -64,
//! grau oder RGB (NAXIS3 = 3,planare Speicherung). Für exoticere FITS-Varianten
//! wird ein verständlicher Fehler angezeigt.

use anyhow::{bail, Context, Result};
use egui::{Color32, ColorImage};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

struct Header {
    bitpix: i32,
    width: usize,
    height: usize,
    channels: usize,
    bzero: f64,
    bscale: f64,
    data_offset: usize,
}

fn card_value(map: &HashMap<String, String>, key: &str) -> Option<f64> {
    map.get(key)?.parse::<f64>().ok()
}

fn parse_header(data: &[u8]) -> Result<Header> {
    let mut offset = 0usize;
    let mut cards: HashMap<String, String> = HashMap::new();

    loop {
        if offset + 2880 > data.len() {
            bail!("FITS-Header ist unvollständig");
        }
        let block = &data[offset..offset + 2880];
        let mut ended = false;
        for card in block.chunks(80) {
            if card.len() < 80 {
                continue;
            }
            let text = String::from_utf8_lossy(card);
            let key = text.get(0..8).unwrap_or("").trim();
            if key == "END" {
                ended = true;
                break;
            }
            if key.is_empty() {
                continue;
            }
            if let Some(eq) = text.find('=') {
                let raw = text[eq + 1..].trim();
                let value = raw
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches('\'')
                    .trim()
                    .to_string();
                cards.insert(key.to_string(), value);
            }
        }
        offset += 2880;
        if ended {
            break;
        }
    }

    let bitpix = card_value(&cards, "BITPIX").context("BITPIX fehlt im FITS-Header")? as i32;
    let width = card_value(&cards, "NAXIS1").context("NAXIS1 fehlt")? as usize;
    let height = card_value(&cards, "NAXIS2").context("NAXIS2 fehlt")? as usize;
    let naxis = card_value(&cards, "NAXIS").unwrap_or(2.0) as usize;
    let channels = if naxis >= 3 {
        card_value(&cards, "NAXIS3").unwrap_or(1.0) as usize
    } else {
        1
    };

    if width == 0 || height == 0 || width > 200_000 || height > 200_000 {
        bail!("Unplausible Bildgröße im FITS-Header");
    }
    if !matches!(bitpix, 8 | 16 | 32 | -32 | -64) {
        bail!("Dieses FITS-Format (BITPIX {bitpix}) kann die Vorschau nicht lesen");
    }
    if channels != 1 && channels != 3 {
        bail!("Vorschau unterstützt nur Graustufen oder RGB, nicht {channels} Kanäle");
    }

    Ok(Header {
        bitpix,
        width,
        height,
        channels,
        bzero: card_value(&cards, "BZERO").unwrap_or(0.0),
        bscale: card_value(&cards, "BSCALE").unwrap_or(1.0),
        data_offset: offset,
    })
}

fn bytes_per_pixel(bitpix: i32) -> usize {
    match bitpix {
        8 => 1,
        16 => 2,
        32 | -32 => 4,
        -64 => 8,
        _ => 0,
    }
}

fn read_plane(data: &[u8], h: &Header, channel: usize) -> Result<Vec<f32>> {
    let count = h.width * h.height;
    let bpp = bytes_per_pixel(h.bitpix);
    let start = h
        .data_offset
        .checked_add(channel * count * bpp)
        .context("FITS-Datenoffset ungültig")?;
    let needed = start + count * bpp;
    if needed > data.len() {
        bail!("FITS-Bilddaten sind abgeschnitten");
    }

    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let p = start + i * bpp;
        let raw: f64 = match h.bitpix {
            8 => data[p] as f64,
            16 => i16::from_be_bytes([data[p], data[p + 1]]) as f64,
            32 => i32::from_be_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]) as f64,
            -32 => f32::from_be_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]) as f64,
            -64 => f64::from_be_bytes([
                data[p],
                data[p + 1],
                data[p + 2],
                data[p + 3],
                data[p + 4],
                data[p + 5],
                data[p + 6],
                data[p + 7],
            ]),
            _ => unreachable!(),
        };
        out.push((raw * h.bscale + h.bzero) as f32);
    }
    Ok(out)
}

/// Liest die Bildgröße aus einem FITS-Header, ohne die Bilddaten zu laden.
/// Bildgröße inklusive Kanälen (NAXIS3), damit gemischte RGB-/Graubilder
/// nicht in dieselbe Sequenz geraten.
pub fn shape(path: &Path) -> Option<(usize, usize, usize)> {
    let data = fs::read(path).ok()?;
    let header = parse_header(&data).ok()?;
    Some((header.width, header.height, header.channels))
}

/// Einstellungen für die automatische Streckung der Vorschau.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Stretch {
    /// Perzentil für den Schwarzwert (0,0–0,4).
    pub background: f32,
    /// Perzentil für den Weißwert (0,7–1,0).
    pub highlight: f32,
    /// Gamma: größer = hellere Mitten.
    pub gamma: f32,
    /// Farbsättigung (0–2).
    pub saturation: f32,
    /// Kanal-Verstärkung [R, G, B] (je 0–2).
    pub channel_gains: [f32; 3],
}

impl Default for Stretch {
    fn default() -> Self {
        Self {
            background: 0.20,
            highlight: 0.995,
            gamma: 2.2,
            saturation: 1.0,
            channel_gains: [1.0, 1.0, 1.0],
        }
    }
}

/// Liest eine FITS-Datei und liefert eine für egui direkt anzeigbare Textur.
#[allow(dead_code)]
pub fn load_preview(path: &Path, max_side: usize) -> Result<(ColorImage, String)> {
    load_preview_with(path, max_side, Stretch::default())
}

/// Wie `load_preview`, aber mit frei einstellbarer Streckung.
pub fn load_preview_with(
    path: &Path,
    max_side: usize,
    stretch: Stretch,
) -> Result<(ColorImage, String)> {
    let data = fs::read(path)
        .with_context(|| format!("Datei konnte nicht gelesen werden: {}", path.display()))?;
    let h = parse_header(&data)?;

    let planes: Vec<Vec<f32>> = (0..h.channels)
        .map(|c| read_plane(&data, &h, c))
        .collect::<Result<_>>()?;

    let step = ((h.width.max(h.height) as f64 / max_side as f64).ceil() as usize).max(1);
    let ow = (h.width + step - 1) / step;
    let oh = (h.height + step - 1) / step;

    // Automatische Weißabgleich-Korrektur:
    // 1) Hintergrund pro Kanal schätzen und abziehen (entfernt den Grünstich).
    // 2) Gemeinsame Helligkeitsskala für alle Kanäle (erhält die Farben).
    let mut backgrounds: Vec<f32> = Vec::with_capacity(h.channels);
    for channel in 0..h.channels {
        let mut samples: Vec<f32> = Vec::new();
        for y in (0..h.height).step_by(step) {
            for x in (0..h.width).step_by(step) {
                samples.push(planes[channel][y * h.width + x]);
            }
        }
        samples.sort_by(|a, b| a.total_cmp(b));
        // 20%-Perzentil: robuster als der Mittelwert, aber weniger empfindlich
        // als 0,5% gegenüber leichten Helligkeitsgradienten.
        let index = (samples.len() as f32 * stretch.background) as usize;
        let background = samples.get(index.min(samples.len() - 1)).copied().unwrap_or(0.0);
        backgrounds.push(background);
    }

    let mut highlights: Vec<f32> = Vec::new();
    for y in (0..h.height).step_by(step) {
        for x in (0..h.width).step_by(step) {
            let idx = y * h.width + x;
            let brightest = (0..h.channels)
                .map(|c| {
                    (planes[c][idx] - backgrounds[c]).max(0.0)
                        * stretch.channel_gains.get(c).copied().unwrap_or(1.0)
                })
                .fold(0.0_f32, f32::max);
            highlights.push(brightest);
        }
    }
    highlights.sort_by(|a, b| a.total_cmp(b));
    let highlight_index = (highlights.len() as f32 * stretch.highlight) as usize;
    let span = highlights
        .get(highlight_index.min(highlights.len().saturating_sub(1)))
        .copied()
        .filter(|v| *v > 0.0)
        .unwrap_or(1.0);

    let mut image = ColorImage::new([ow, oh], Color32::BLACK);
    for oy in 0..oh {
        for ox in 0..ow {
            let sx = (ox * step).min(h.width - 1);
            let sy = (oy * step).min(h.height - 1);
            let idx = sy * h.width + sx;
            let pixel = |c: usize| -> f32 {
                let gain = stretch.channel_gains.get(c).copied().unwrap_or(1.0);
                let t = ((planes[c][idx] - backgrounds[c]) * gain / span).clamp(0.0, 1.0);
                t.powf(1.0 / stretch.gamma.max(0.1))
            };
            let color = if h.channels == 3 {
                let r = pixel(0);
                let g = pixel(1);
                let b = pixel(2);
                let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let adjust = |v: f32| -> u8 {
                    (luminance + (v - luminance) * stretch.saturation)
                        .clamp(0.0, 1.0)
                        .mul_add(255.0, 0.0)
                        .round() as u8
                };
                Color32::from_rgb(adjust(r), adjust(g), adjust(b))
            } else {
                let g = (pixel(0) * 255.0).round() as u8;
                Color32::from_rgb(g, g, g)
            };
            image.pixels[oy * ow + ox] = color;
        }
    }

    Ok((
        image,
        format!("{} × {} px, {} Kanal/ Kanäle", h.width, h.height, h.channels),
    ))
}

/// Exportiert das gestreckte Bild als 16-Bit-TIFF (Lightroom/Photoshop).
pub fn save_tiff16(
    path: &Path,
    target: &Path,
    max_side: usize,
    stretch: Stretch,
) -> Result<()> {
    let data = fs::read(path)
        .with_context(|| format!("Datei konnte nicht gelesen werden: {}", path.display()))?;
    let h = parse_header(&data)?;
    let planes: Vec<Vec<f32>> = (0..h.channels)
        .map(|c| read_plane(&data, &h, c))
        .collect::<Result<_>>()?;
    let step = ((h.width.max(h.height) as f64 / max_side as f64).ceil() as usize).max(1);
    let ow = (h.width + step - 1) / step;
    let oh = (h.height + step - 1) / step;

    let mut backgrounds: Vec<f32> = Vec::with_capacity(h.channels);
    for channel in 0..h.channels {
        let mut samples: Vec<f32> = Vec::new();
        for y in (0..h.height).step_by(step) {
            for x in (0..h.width).step_by(step) {
                samples.push(planes[channel][y * h.width + x]);
            }
        }
        samples.sort_by(|a, b| a.total_cmp(b));
        let index = (samples.len() as f32 * stretch.background) as usize;
        backgrounds.push(samples.get(index.min(samples.len() - 1)).copied().unwrap_or(0.0));
    }
    let mut highlights: Vec<f32> = Vec::new();
    for y in (0..h.height).step_by(step) {
        for x in (0..h.width).step_by(step) {
            let idx = y * h.width + x;
            let brightest = (0..h.channels)
                .map(|c| {
                    (planes[c][idx] - backgrounds[c]).max(0.0)
                        * stretch.channel_gains.get(c).copied().unwrap_or(1.0)
                })
                .fold(0.0_f32, f32::max);
            highlights.push(brightest);
        }
    }
    highlights.sort_by(|a, b| a.total_cmp(b));
    let highlight_index = (highlights.len() as f32 * stretch.highlight) as usize;
    let span = highlights
        .get(highlight_index.min(highlights.len().saturating_sub(1)))
        .copied()
        .filter(|v| *v > 0.0)
        .unwrap_or(1.0);

    let mut rgb = Vec::with_capacity(ow * oh * 3);
    for oy in 0..oh {
        for ox in 0..ow {
            let sx = (ox * step).min(h.width - 1);
            let sy = (oy * step).min(h.height - 1);
            let idx = sy * h.width + sx;
            let pixel = |c: usize| -> u16 {
                let gain = stretch.channel_gains.get(c).copied().unwrap_or(1.0);
                let t = ((planes[c][idx] - backgrounds[c]) * gain / span).clamp(0.0, 1.0);
                let t = t.powf(1.0 / stretch.gamma.max(0.1));
                (t * 65535.0).round() as u16
            };
            if h.channels == 3 {
                rgb.push(pixel(0));
                rgb.push(pixel(1));
                rgb.push(pixel(2));
            } else {
                let g = pixel(0);
                rgb.extend_from_slice(&[g, g, g]);
            }
        }
    }
    let buffer: image::ImageBuffer<image::Rgb<u16>, Vec<u16>> = image::ImageBuffer::from_raw(ow as u32, oh as u32, rgb)
        .context("TIFF-Puffer konnte nicht erzeugt werden")?;
    image::DynamicImage::ImageRgb16(buffer).save(target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(key: &str, value: &str) -> [u8; 80] {
        let mut block = [b' '; 80];
        let text = format!("{key:<8}= {value}");
        for (i, b) in text.bytes().take(80).enumerate() {
            block[i] = b;
        }
        block
    }

    fn sample_fits(values: &[f32]) -> Vec<u8> {
        let mut header = Vec::new();
        for card_text in [
            card("SIMPLE", "T"),
            card("BITPIX", "-32"),
            card("NAXIS", "2"),
            card("NAXIS1", "2"),
            card("NAXIS2", "2"),
            card("BSCALE", "1.0"),
            card("BZERO", "0.0"),
            card("END", ""),
        ] {
            header.extend_from_slice(&card_text);
        }
        header.resize(2880, b' ');
        let mut data = Vec::new();
        for v in values {
            data.extend_from_slice(&v.to_be_bytes());
        }
        data.resize(2880, 0);
        header.extend_from_slice(&data);
        header
    }

    #[test]
    fn reads_float_fits_and_stretches_preview() {
        let path = std::env::temp_dir().join(format!(
            "siril-guide-fits-test-{}.fit",
            std::process::id()
        ));
        fs::write(&path, sample_fits(&[0.0, 1.0, 2.0, 3.0])).unwrap();

        let (image, info) = load_preview(&path, 100).unwrap();
        assert_eq!(image.size, [2, 2]);
        assert!(info.contains("2 × 2"));
        let black = image.pixels[0];
        let white = image.pixels[3];
        assert!(black.r() < 5 && black.g() < 5 && black.b() < 5);
        assert!(white.r() > 250 && white.g() > 250 && white.b() > 250);

        fs::remove_file(path).ok();
    }

    #[test]
    fn dump_preview_png() {
        let Ok(input) = std::env::var("SIRIL_PREVIEW_INPUT") else {
            return;
        };
        let params = std::env::var("SIRIL_PREVIEW_PARAMS").ok();
        let stretch = params
            .as_deref()
            .and_then(|v| {
                let parts: Vec<f32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                if parts.len() >= 4 {
                    let gains = if parts.len() >= 7 {
                        [parts[4], parts[5], parts[6]]
                    } else {
                        [1.0, 1.0, 1.0]
                    };
                    Some(Stretch {
                        background: parts[0],
                        highlight: parts[1],
                        gamma: parts[2],
                        saturation: parts[3],
                        channel_gains: gains,
                    })
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let (image, _) = load_preview_with(Path::new(&input), 1200, stretch).unwrap();
        let mut pixels = Vec::with_capacity(image.pixels.len() * 4);
        for c in &image.pixels {
            pixels.extend_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
        }
        let rgba = image::RgbaImage::from_raw(image.width() as u32, image.height() as u32, pixels)
            .unwrap();
        image::DynamicImage::ImageRgba8(rgba)
            .save("/tmp/opencode/siril-preview.png")
            .unwrap();
    }

    #[test]
    fn export_tiff16_works() {
        let Ok(input) = std::env::var("SIRIL_PREVIEW_INPUT") else {
            return;
        };
        let target = std::env::temp_dir().join("siril-guide-export-test.tif");
        save_tiff16(Path::new(&input), &target, 1200, Stretch::default()).unwrap();
        assert!(target.exists());
        assert!(fs::metadata(&target).unwrap().len() > 1000);
        fs::remove_file(target).ok();
    }

    #[test]
    fn rejects_broken_header() {
        let path = std::env::temp_dir().join(format!(
            "siril-guide-fits-broken-{}.fit",
            std::process::id()
        ));
        fs::write(&path, b"not a fits file").unwrap();
        assert!(load_preview(&path, 100).is_err());
        fs::remove_file(path).ok();
    }
}
