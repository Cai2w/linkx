//! Writes the app icon (the same drawing as the tray icon) as a macOS `.iconset` folder; the
//! packaging script turns it into `AppIcon.icns` with `iconutil`:
//!   cargo run --release -p uulan-ui --features icon-export --bin app-icon -- OUT.iconset

use image::{imageops, RgbaImage};

fn main() {
    let mut args = std::env::args_os().skip(1);
    let first = args.next().expect("usage: app-icon OUT.iconset | --desktop OUT_DIR");
    if first == "--desktop" {
        let dir = std::path::PathBuf::from(args.next().expect("output directory"));
        return desktop(&dir).expect("export Windows and browser icons");
    }
    let out = std::path::PathBuf::from(first);
    std::fs::create_dir_all(&out).expect("create the output folder");
    for base in [16u32, 32, 128, 256, 512] {
        for scale in [1u32, 2] {
            let size = base * scale;
            // macOS icon grid: the rounded square is 824 of 1024 points, centered.
            let inner = ((size as f32) * 824.0 / 1024.0).round() as u32;
            let art = RgbaImage::from_raw(inner, inner, uulan_ui::app_icon_rgba(inner, false)).unwrap();
            let mut img = RgbaImage::new(size, size);
            let off = ((size - inner) / 2) as i64;
            imageops::overlay(&mut img, &art, off, off);
            let name = if scale == 1 {
                format!("icon_{base}x{base}.png")
            } else {
                format!("icon_{base}x{base}@2x.png")
            };
            img.save(out.join(&name)).expect("write png");
        }
    }
}

// Windows and web use the same H1 geometry as the tray, without the macOS inset.
// Use 32-bit DIB entries for small sizes (including NSIS) and a PNG at 256 px.
fn desktop(out: &std::path::Path) -> std::io::Result<()> {
    use image::ImageEncoder;
    use std::{fs, io};
    fn png(n: u32) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(&uulan_ui::app_icon_rgba(n, false), n, n, image::ExtendedColorType::Rgba8)
            .map_err(io::Error::other)?;
        Ok(bytes)
    }

    fs::create_dir_all(out)?;
    fs::write(out.join("icon.png"), png(180)?)?;
    let sizes = [16u32, 24, 32, 48, 64, 256];
    let mut header = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = vec![];
    for n in sizes {
        let offset = (6 + sizes.len() * 16 + data.len()) as u32;
        let start = data.len();
        if n == 256 {
            data.extend(png(n)?);
        } else {
            for field in [40, n, n * 2, (32 << 16) | 1, 0, n * n * 4, 0, 0, 0, 0] {
                data.extend(field.to_le_bytes());
            }
            let rgba = uulan_ui::app_icon_rgba(n, false);
            let mut mask = vec![0u8; (n.div_ceil(32) * 4 * n) as usize];
            for (y, row) in rgba.chunks_exact(4 * n as usize).rev().enumerate() {
                for (x, p) in row.chunks_exact(4).enumerate() {
                    data.extend([p[2], p[1], p[0], p[3]]);
                    if p[3] == 0 {
                        mask[y * n.div_ceil(32) as usize * 4 + x / 8] |= 0x80 >> (x % 8);
                    }
                }
            }
            data.extend(mask);
        }
        header.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        header.extend(((data.len() - start) as u32).to_le_bytes());
        header.extend(offset.to_le_bytes());
    }
    header.extend(data);
    fs::write(out.join("LinkX.ico"), header)
}
