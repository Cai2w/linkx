//! LinkX H1: paired screens on a fixed light tile. The menu bar uses a template
//! mask instead, with a separate dot while someone is controlling this Mac.
fn render(size: u32, template: bool, connected: bool) -> Vec<u8> {
    let mut pixels = vec![0; (size * size * 4) as usize];
    let scale = if template { 0.8 } else { 1.0 };
    // Leave a distinct gap even at a nominal 16 px.
    let gap = if template || size < 32 { 1.85 } else { 0.0 };
    let panel = |x: f32, y: f32, width: f32, height: f32| {
        let dx = (x.abs() - width / 2. + 4.3).max(0.);
        let dy = (y.abs() - height / 2. + 4.3).max(0.);
        dx * dx + dy * dy <= 4.3 * 4.3
    };
    let sample = |x: f32, y: f32| -> Option<[u32; 3]> {
        let x = (x - 50.) * scale;
        let y = (y - 50.) * scale;
        let upper = panel(x - 10.5, y + 18. + 0.25 * (x - 10.5) + gap, 49., 26.6);
        let lower = panel(x + 9.5, y - 17. - 0.18 * (x + 9.5) - gap, 51., 26.6);
        if template {
            let badge = connected && (x - 28.).powi(2) + (y - 23.).powi(2) <= 8. * 8.;
            return (upper || lower || badge).then_some([0, 0, 0]);
        }
        if connected && (x - 32.).powi(2) + (y - 31.).powi(2) <= 10. * 10. {
            return Some([28, 186, 105]);
        }
        if upper {
            return Some([6, 48, 235]);
        }
        if lower {
            return Some([1, 202, 177]);
        }
        let dx = (x.abs() - 22.).max(0.) / 28.;
        let dy = (y.abs() - 22.).max(0.) / 28.;
        if dx.powi(3) + dy.powi(3) > 1. {
            return None;
        }
        let white = (252. - 0.06 * y - 1.5 * (x / 50.).powi(2)).round() as u32;
        Some([white, (white + 1).min(255), (white + 4).min(255)])
    };
    for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let mut rgb = [0; 3];
        let mut hit = 0;
        for sy in 0..4 {
            for sx in 0..4 {
                let coord = |n: u32, sub: u32| (n as f32 + (sub as f32 + 0.5) * 0.25) * 100.0 / size as f32;
                if let Some(c) = sample(coord(i as u32 % size, sx), coord(i as u32 / size, sy)) {
                    for j in 0..3 {
                        rgb[j] += c[j];
                    }
                    hit += 1;
                }
            }
        }
        if hit > 0 {
            for j in 0..3 {
                pixel[j] = (rgb[j] / hit) as u8;
            }
            pixel[3] = ((hit * 255 + 8) / 16) as u8;
        }
    }
    pixels
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn rgba(size: u32, badge: bool) -> Vec<u8> {
    render(size, false, badge)
}

#[cfg(target_os = "macos")]
pub fn template_rgba(size: u32, connected: bool) -> Vec<u8> {
    render(size, true, connected)
}

#[test]
fn fixed_tile_and_template_have_distinct_roles() {
    // Include the actual inset glyph sizes in the 16/32 px .icns entries.
    for size in [13, 16, 26, 32, 128, 256] {
        let tile = render(size, false, false);
        // One of the 16 subpixel samples touches the curve at 13 px.
        assert_eq!(tile[3], if size == 13 { 16 } else { 0 });
        assert!(tile.chunks_exact(4).any(|p| p == [6, 48, 235, 255]));
        assert!(tile.chunks_exact(4).any(|p| p == [1, 202, 177, 255]));
        // The top highlight must stay white when G and B saturate. At a
        // panel edge, antialiasing mixes blue or teal with white, but none
        // of those three colors can ever have red as the largest channel.
        assert_eq!(tile.chunks_exact(4).nth((size / 2) as usize).unwrap(), [255; 4]);
        assert!(
            tile.chunks_exact(4).all(|p| p[0] <= p[1] && p[0] <= p[2]),
            "overflow at {size}px"
        );
    }
    assert_ne!(rgba(32, false), rgba(32, true));
    let template = render(36, true, false);
    assert!(template.chunks_exact(4).all(|p| p[..3] == [0, 0, 0]));
    assert_ne!(template, render(36, true, true));
}
