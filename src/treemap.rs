use eframe::egui::{Pos2, Rect};

fn worst_ratio(row: &[f64], extra: f64, sum: f64, side: f64) -> f64 {
    let mut worst = 0.0f64;
    for &s in row.iter().chain(std::iter::once(&extra)) {
        if s <= 0.0 {
            continue;
        }
        let ratio = (s * side * side) / (sum * sum);
        worst = worst.max(ratio.max(1.0 / ratio));
    }
    worst
}

/// Layout squarified: ogni area e' proporzionale ai byte e i riquadri restano
/// il piu' possibile quadrati, cosi' la mappa resta leggibile. Le frazioni
/// vengono rinormalizzate sul rettangolo residuo a ogni riga.
pub fn squarify(rect: Rect, items: &[(usize, u64)]) -> Vec<(usize, Rect)> {
    let total: u64 = items.iter().map(|(_, s)| *s).sum();
    if items.is_empty() || total == 0 || rect.width() < 1.0 || rect.height() < 1.0 {
        return vec![];
    }
    let fracs: Vec<f64> = items
        .iter()
        .map(|(_, s)| *s as f64 / total as f64)
        .collect();
    let mut out = Vec::with_capacity(items.len());
    let mut rest = rect;
    let mut i = 0;
    while i < items.len() {
        let horizontal_band = rest.width() >= rest.height();
        let side = (if horizontal_band {
            rest.height()
        } else {
            rest.width()
        }) as f64;
        if side < 1.0 {
            break;
        }
        let free = (rest.width() * rest.height()) as f64;
        let remaining: f64 = fracs[i..].iter().sum();
        if remaining <= 0.0 {
            break;
        }
        // Scala da frazione a pixel quadrati dello spazio ancora libero.
        let scale = free / remaining;
        let mut row_areas: Vec<f64> = Vec::new();
        let mut row_sum = 0.0f64;
        while i + row_areas.len() < items.len() {
            let k = i + row_areas.len();
            let cand = fracs[k] * scale;
            let cand_sum = row_sum + cand;
            let better = row_areas.is_empty()
                || worst_ratio(&row_areas, cand, cand_sum, side)
                    <= worst_ratio(&row_areas, 0.0, row_sum, side);
            if better {
                row_areas.push(cand);
                row_sum = cand_sum;
            } else {
                break;
            }
        }
        let thickness = (row_sum / side) as f32;
        // Lo spessore della fila corre lungo il lato lungo, gli elementi si
        // impilano lungo il lato corto.
        let (band, tail) = if horizontal_band {
            (
                Rect::from_min_max(rest.min, Pos2::new(rest.min.x + thickness, rest.max.y)),
                Rect::from_min_max(Pos2::new(rest.min.x + thickness, rest.min.y), rest.max),
            )
        } else {
            (
                Rect::from_min_max(rest.min, Pos2::new(rest.max.x, rest.min.y + thickness)),
                Rect::from_min_max(Pos2::new(rest.min.x, rest.min.y + thickness), rest.max),
            )
        };
        let short = if horizontal_band {
            band.height()
        } else {
            band.width()
        };
        let mut offset = 0.0f32;
        for (k, &area) in row_areas.iter().enumerate() {
            let len = (area / row_sum * short as f64) as f32;
            let seg = if horizontal_band {
                Rect::from_min_max(
                    Pos2::new(band.min.x, band.min.y + offset),
                    Pos2::new(band.max.x, band.min.y + offset + len),
                )
            } else {
                Rect::from_min_max(
                    Pos2::new(band.min.x + offset, band.min.y),
                    Pos2::new(band.min.x + offset + len, band.max.y),
                )
            };
            out.push((items[i + k].0, seg));
            offset += len.max(0.0);
        }
        i += row_areas.len();
        rest = tail;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Vec2;

    #[test]
    fn squarified_areas_cover_rect() {
        let items: Vec<(usize, u64)> = vec![(0, 70), (1, 20), (2, 10), (3, 5), (4, 5)];
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        let parts = squarify(rect, &items);
        assert_eq!(parts.len(), items.len());
        let sum: f32 = parts.iter().map(|(_, r)| r.area()).sum();
        assert!((sum - rect.area()).abs() < 0.2);
        for (_, r) in &parts {
            assert!(rect.contains_rect(*r));
            assert!(r.width() > 0.0 && r.height() > 0.0);
        }
    }

    #[test]
    fn squarify_empty_or_zero() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        assert!(squarify(rect, &[]).is_empty());
        assert!(squarify(rect, &[(0, 0)]).is_empty());
    }
}
