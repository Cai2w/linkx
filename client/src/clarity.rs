//! Windows 本地缩小画面的采样表。生成和测试不依赖显卡。
use std::f64::consts::PI;

pub fn shrinking(src: (u32, u32), dst: (u32, u32)) -> bool {
    dst.0 > 0 && dst.1 > 0 && dst.0 <= src.0 && dst.1 <= src.1 && dst != src
}

/// 每列对应一个输出像素。首项是起始坐标，其余是归一化权重。
/// 每行打包为四个浮点数，常见的轻微缩小只需两行（起点和七个权重）。
pub fn lanczos3(src: u32, dst: u32) -> (u32, Vec<[f32; 4]>) {
    fn sinc(x: f64) -> f64 {
        if x.abs() < 1e-8 {
            1.0
        } else {
            (PI * x).sin() / (PI * x)
        }
    }
    let scale = src as f64 / dst as f64;
    let taps = (6 * src).div_ceil(dst);
    let rows = (1 + taps).div_ceil(4);
    let mut data = vec![[0.0; 4]; (dst * rows) as usize];
    for x in 0..dst {
        let center = (x as f64 + 0.5) * scale - 0.5;
        let first = (center - 3.0 * scale).ceil();
        data[x as usize][0] = first as f32;
        let mut total = 0.0;
        for i in 1..=taps {
            let t = (first + (i - 1) as f64 - center) / scale;
            let w = if t.abs() < 3.0 { sinc(t) * sinc(t / 3.0) } else { 0.0 };
            data[(x + i / 4 * dst) as usize][i as usize % 4] = w as f32;
            total += w;
        }
        for i in 1..=taps {
            data[(x + i / 4 * dst) as usize][i as usize % 4] /= total as f32;
        }
    }
    (rows, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shrink_after_fitting() {
        assert!(shrinking((2560, 1440), (2414, 1358)));
        assert!(shrinking((3840, 2160), (2560, 1440)));
        assert!(!shrinking((2560, 1440), (2560, 1440)));
        assert!(!shrinking((1280, 720), (1920, 1080)));
        assert!(!shrinking((1280, 720), (0, 0)));
    }

    #[test]
    fn weights_preserve_flat_colors_and_center_on_source_pixels() {
        for (src, dst) in [(2560, 2414), (1440, 1358), (3840, 2560), (1920, 320), (64, 64), (512, 1)] {
            let (rows, data) = lanczos3(src, dst);
            assert_eq!(data.len(), (rows * dst) as usize);
            for x in 0..dst {
                let get = |i: u32| data[(x + i / 4 * dst) as usize][i as usize % 4];
                let sum: f32 = (1..rows * 4).map(get).sum();
                assert!((sum - 1.0).abs() < 1e-5);
                let center = (x as f64 + 0.5) * src as f64 / dst as f64 - 0.5;
                let peak = (1..rows * 4).max_by(|a, b| get(*a).total_cmp(&get(*b))).unwrap();
                assert!((get(0) as f64 + (peak - 1) as f64 - center).abs() < 0.501);
            }
        }
    }
}
