//! Courbe distance -> volume Discord (0..=200, 100 = volume normal).
//! Aucune dépendance : testable seul avec `rustc --test`.

/// - `d`      : distance entre les deux personnages (unités du lobby)
/// - `near`   : en dessous, volume maximal
/// - `far`    : au dessus, silence total
/// - `curve`  : 1.0 = linéaire, >1 = décroît plus vite près de la source
/// - `max`    : volume à distance `near` (100 = normal, jusqu'à 200)
pub fn volume_for_distance(d: f32, near: f32, far: f32, curve: f32, max: u32) -> u32 {
    let max = max.min(200);
    if far <= near {
        return if d <= near { max } else { 0 };
    }
    if d <= near {
        return max;
    }
    if d >= far {
        return 0;
    }
    let t = (far - d) / (far - near);
    let v = t.powf(curve.max(0.1)) * max as f32;
    v.round().clamp(0.0, 200.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_is_max() {
        assert_eq!(volume_for_distance(0.0, 3.0, 20.0, 1.5, 100), 100);
        assert_eq!(volume_for_distance(3.0, 3.0, 20.0, 1.5, 100), 100);
    }

    #[test]
    fn far_is_silent() {
        assert_eq!(volume_for_distance(20.0, 3.0, 20.0, 1.5, 100), 0);
        assert_eq!(volume_for_distance(50.0, 3.0, 20.0, 1.5, 100), 0);
    }

    #[test]
    fn monotonic_decreasing() {
        let mut prev = u32::MAX;
        let mut d = 0.0;
        while d < 25.0 {
            let v = volume_for_distance(d, 3.0, 20.0, 1.5, 100);
            assert!(v <= prev, "d={d} v={v} prev={prev}");
            prev = v;
            d += 0.25;
        }
    }

    #[test]
    fn linear_midpoint() {
        // milieu de [3, 20] = 11.5 -> t = 0.5
        assert_eq!(volume_for_distance(11.5, 3.0, 20.0, 1.0, 100), 50);
    }

    #[test]
    fn max_is_capped() {
        assert_eq!(volume_for_distance(0.0, 3.0, 20.0, 1.0, 999), 200);
    }
}
