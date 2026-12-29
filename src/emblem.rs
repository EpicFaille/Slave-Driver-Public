use eframe::egui::IconData;
use std::f32::consts::TAU;

fn silver_arms(size: usize, small: bool) -> Vec<bool> {
    let mut mask = vec![false; size * size];
    let half = size as f32 / 2.;
    for arm in 0..3 {
        let (sin, cos) = (arm as f32 * TAU / 3.).sin_cos();
        for step in 0..=size {
            let t = step as f32 / size as f32;
            let angle = t * TAU * if small { 0.76 } else { 0.91 };
            let radius = 0.438 - 0.335 * t.powf(1.6);
            let x = radius * angle.sin();
            let y = radius * angle.cos() - 0.438;
            let cx = half * (1. + x * cos - y * sin);
            let cy = half * (1. + y * cos + x * sin);
            let width = half
                * if small {
                    0.114 - 0.035 * t
                } else {
                    0.100 - 0.04 * t
                };
            for row in (cy - width) as usize..=((cy + width) as usize).min(size - 1) {
                for col in (cx - width) as usize..=((cx + width) as usize).min(size - 1) {
                    if (row as f32 + 0.5 - cy).powi(2) + (col as f32 + 0.5 - cx).powi(2)
                        <= width * width
                    {
                        mask[row * size + col] = true;
                    }
                }
            }
        }
    }
    mask
}

pub fn icon(size: usize) -> IconData {
    let scale = if size <= 64 { 6 } else { 2 };
    let side = size * scale;
    let arms = silver_arms(side, size <= 24);
    let mut rgba = Vec::with_capacity(size * size * 4);
    for row in 0..size {
        for col in 0..size {
            let (mut value, mut count) = (0usize, 0usize);
            for sy in row * scale..(row + 1) * scale {
                for sx in col * scale..(col + 1) * scale {
                    let dy = 2. * (sy as f32 + 0.5) / side as f32 - 1.;
                    let dx = 2. * (sx as f32 + 0.5) / side as f32 - 1.;
                    let radius = dx.hypot(dy);
                    if radius > 1. {
                        continue;
                    }
                    count += 1;
                    value += if arms[sy * side + sx] {
                        (246. - dy * 9.) as usize
                    } else if radius > 0.97 && size >= 32 {
                        9
                    } else if radius > if size <= 24 { 0.9 } else { 0.911 } {
                        (185. - dy * 60.) as usize
                    } else {
                        (17. - dy * 7.) as usize
                    };
                }
            }
            let v = (value / count.max(1)) as u8;

            let v = if size <= 24 {
                ((v as f32 - 125.) * 1.6 + 125.).clamp(12., 249.) as u8
            } else {
                v
            };
            rgba.extend([
                v,
                v.saturating_add(2),
                v.saturating_add(6),
                (255 * count / (scale * scale)) as u8,
            ]);
        }
    }
    IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

pub fn write_ico(path: &std::path::Path) -> image::ImageResult<()> {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    let mut frames = Vec::new();
    for size in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256] {
        let data = icon(size);
        frames.push(IcoFrame::as_png(
            &data.rgba,
            data.width,
            data.height,
            image::ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(std::fs::File::create(path)?).encode_images(&frames)
}

#[test]
fn legible_at_shell_sizes() {
    for size in [16, 20, 24, 32, 48, 64, 128, 256] {
        let image = icon(size);
        let count = |min: u8, max: u8| {
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] == 255 && (min..=max).contains(&p[0]))
                .count()
        };
        assert!(count(205, 255) > size * size / 10);
        assert!(count(0, 42) > size * size / 5, "{size}: {}", count(0, 42));
        assert!(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[1].abs_diff(p[0]) <= 2)
        );
    }
}
