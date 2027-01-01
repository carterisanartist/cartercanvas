//! Touch and stylus samples from the Java host, packed as doubles.
//!
//! Each sample is [`FIELDS`] doubles: pointer id, phase (0 down, 1 move, 2 up, 3 cancel), tool
//! (0 finger, 1 stylus), x and y in points, pressure 0..1, altitude and azimuth in radians, barrel
//! roll in radians, and the event time in seconds on the frame clock.

use cartercanvas_ios::input::CcTouch;

/// Doubles per sample.
pub const FIELDS: usize = 10;

/// Most samples one call may carry (a fast stylus stroke with history is a few hundred).
pub const MAX_SAMPLES: usize = 4096;

/// The well-formed samples in `data`; malformed ones (unknown phase or tool, NaN positions) are
/// dropped rather than handed to the canvas.
pub fn parse(data: &[f64]) -> Vec<CcTouch> {
    data.chunks_exact(FIELDS).take(MAX_SAMPLES).filter_map(sample).collect()
}

fn sample(f: &[f64]) -> Option<CcTouch> {
    let &[id, phase, kind, x, y, pressure, altitude, azimuth, roll, timestamp] = f else { return None };
    if !(id.is_finite() && id >= 0.0 && id <= u32::MAX as f64) {
        return None;
    }
    let phase = whole(phase, 3)?;
    let kind = whole(kind, 1)?;
    if !(x.is_finite() && y.is_finite() && timestamp.is_finite()) {
        return None;
    }
    let unit = |v: f64, max: f64| if v.is_finite() { v.clamp(0.0, max) as f32 } else { 0.0 };
    let angle = |v: f64| if v.is_finite() { v as f32 } else { 0.0 };
    Some(CcTouch {
        id: id as u64,
        phase,
        kind,
        x: x as f32,
        y: y as f32,
        pressure: unit(pressure, 1.0),
        altitude: unit(altitude, std::f64::consts::FRAC_PI_2),
        azimuth: angle(azimuth),
        roll: angle(roll),
        timestamp,
    })
}

fn whole(v: f64, max: u32) -> Option<u32> {
    (v.is_finite() && v >= 0.0 && v <= f64::from(max) && v.fract() == 0.0).then_some(v as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(s: [f64; FIELDS]) -> Vec<f64> {
        s.to_vec()
    }

    #[test]
    fn a_stylus_sample_round_trips() {
        let t = parse(&pack([3.0, 1.0, 1.0, 10.5, 20.25, 0.5, 1.0, 0.25, 0.0, 12.5]));
        assert_eq!(t.len(), 1);
        let t = &t[0];
        assert_eq!((t.id, t.phase, t.kind), (3, 1, 1));
        assert_eq!((t.x, t.y, t.pressure, t.altitude, t.azimuth), (10.5, 20.25, 0.5, 1.0, 0.25));
        assert_eq!(t.timestamp, 12.5);
    }

    #[test]
    fn hostile_samples_are_dropped_not_panicked_on() {
        assert!(parse(&[]).is_empty());
        assert!(parse(&[1.0, 2.0, 3.0]).is_empty());
        assert!(parse(&pack([0.0, 7.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])).is_empty());
        assert!(parse(&pack([0.0, 0.0, 9.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])).is_empty());
        assert!(parse(&pack([f64::NAN, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])).is_empty());
        assert!(parse(&pack([-1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])).is_empty());
        assert!(parse(&pack([0.0, 0.5, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])).is_empty());
        assert!(parse(&pack([0.0, 0.0, 0.0, f64::INFINITY, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])).is_empty());
    }

    #[test]
    fn out_of_range_pressure_and_angles_are_clamped() {
        let t = parse(&pack([0.0, 0.0, 1.0, 0.0, 0.0, 9.0, -3.0, f64::NAN, f64::INFINITY, 0.0]));
        assert_eq!((t[0].pressure, t[0].altitude, t[0].azimuth, t[0].roll), (1.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn sample_count_is_capped() {
        let one = [0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let data: Vec<f64> = std::iter::repeat_n(one, MAX_SAMPLES + 10).flatten().collect();
        assert_eq!(parse(&data).len(), MAX_SAMPLES);
    }
}
