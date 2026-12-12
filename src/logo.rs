// One vector mark for the executable resources, window and header.
pub fn rgba(size: usize, tile: bool) -> Vec<u8> {
    let mut image = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0u32; 4];
            for dy in 0..4 {
                for dx in 0..4 {
                    let px = (x as f32 + (dx as f32 + 0.5) * 0.25) / size as f32 * 2. - 1.;
                    let py = (y as f32 + (dy as f32 + 0.5) * 0.25) / size as f32 * 2. - 1.;
                    let scale = if tile { 0.83 } else { 1. };
                    let u = px / scale;
                    let v = py / scale;
                    let d = u.abs() * 0.54;
                    let face = if u.abs() < 0.86 && v > -0.98 + d && v < -0.055 - d {
                        Some([143, 248, 221])
                    } else if u < -0.045 && u > -0.88 && v > 0.042 - d && v < 1. - d {
                        Some([49, 177, 163])
                    } else if u > 0.045 && u < 0.88 && v > 0.042 - d && v < 1. - d {
                        Some([82, 226, 193])
                    } else if tile
                        && (px.abs() - 0.62).max(0.).hypot((py.abs() - 0.62).max(0.)) < 0.38
                    {
                        Some([20, 25, 32])
                    } else {
                        None
                    };
                    if let Some(rgb) = face {
                        for i in 0..3 {
                            sum[i] += rgb[i];
                        }
                        sum[3] += 1;
                    }
                }
            }
            for i in 0..3 {
                image.push((sum[i] / sum[3].max(1)) as u8);
            }
            image.push(((sum[3] * 255 + 8) / 16) as u8);
        }
    }
    image
}
