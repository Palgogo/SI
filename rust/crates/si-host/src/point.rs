//! Produce a marked copy only for the public reveal. The original decoded
//! image and archive bytes remain untouched, and normal question images never
//! contain a target marker.
use iced::widget::image::Handle;
use si_engine::answers::PointTarget;

pub(super) fn marked(handle: &Handle, target: PointTarget) -> Option<Handle> {
    let Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = handle
    else {
        return None;
    };
    if *width == 0 || *height == 0 || pixels.len() != *width as usize * *height as usize * 4 {
        return None;
    }
    let mut rgba = pixels.to_vec();
    let cx = target.x * f64::from(width.saturating_sub(1));
    let cy = target.y * f64::from(height.saturating_sub(1));
    // C# compares Euclidean distance after scaling x by authored aspect
    // ratio. Display the corresponding tolerance ellipse and a crosshair.
    let radius_x = (target.deviation / target.aspect_ratio * f64::from(*width)).max(4.0);
    let radius_y = (target.deviation * f64::from(*height)).max(4.0);
    let cross = (f64::from((*width).min(*height)) * 0.015).clamp(4.0, 40.0);
    let stroke = (cross * 0.18).max(1.0);
    let min_x = (cx - radius_x.max(cross) - 2.0 * stroke).floor().max(0.0) as u32;
    let min_y = (cy - radius_y.max(cross) - 2.0 * stroke).floor().max(0.0) as u32;
    let max_x = (cx + radius_x.max(cross) + 2.0 * stroke)
        .ceil()
        .min(f64::from(*width - 1)) as u32;
    let max_y = (cy + radius_y.max(cross) + 2.0 * stroke)
        .ceil()
        .min(f64::from(*height - 1)) as u32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = f64::from(x) - cx;
            let dy = f64::from(y) - cy;
            let ellipse = ((dx / radius_x).powi(2) + (dy / radius_y).powi(2)).sqrt();
            let ring_distance = (ellipse - 1.0).abs() * radius_x.min(radius_y);
            let cross_distance = if dx.abs() <= cross || dy.abs() <= cross {
                let horizontal = if dx.abs() <= cross {
                    dy.abs()
                } else {
                    f64::INFINITY
                };
                let vertical = if dy.abs() <= cross {
                    dx.abs()
                } else {
                    f64::INFINITY
                };
                horizontal.min(vertical)
            } else {
                f64::INFINITY
            };
            let distance = ring_distance.min(cross_distance);
            let color = if distance <= stroke {
                [95, 255, 115, 255]
            } else if distance <= 2.0 * stroke {
                [5, 15, 8, 255]
            } else {
                continue;
            };
            let offset = (y as usize * *width as usize + x as usize) * 4;
            rgba[offset..offset + 4].copy_from_slice(&color);
        }
    }
    Some(Handle::from_rgba(*width, *height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marker_never_mutates_original_or_dimensions() {
        let original = Handle::from_rgba(80, 40, vec![7; 80 * 40 * 4]);
        let target = PointTarget {
            x: 0.25,
            y: 0.5,
            aspect_ratio: 2.0,
            deviation: 0.1,
        };
        let reveal = marked(&original, target).unwrap();
        let Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = reveal
        else {
            panic!("expected RGBA marker");
        };
        assert_eq!((width, height), (80, 40));
        let offset = (20 * 80 + 20) * 4;
        assert_eq!(&pixels[offset..offset + 4], &[95, 255, 115, 255]);
        let Handle::Rgba { pixels, .. } = original else {
            unreachable!()
        };
        assert!(pixels.iter().all(|pixel| *pixel == 7));
    }
}
