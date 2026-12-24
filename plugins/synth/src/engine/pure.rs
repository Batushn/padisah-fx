//! Chords in pure intervals. A keyboard tuned for every key at once has
//! none that is right in any of them: its thirds beat. Here the notes that
//! sound together decide, chord by chord.

/// What each step above the root is moved by, in cents.
fn ratio(step: usize, notes: u16) -> f32 {
    let has = |k: usize| notes >> k & 1 == 1;
    match step {
        1 => 11.73,                  // 16:15
        2 => 3.91,                   // 9:8
        3 => 15.64,                  // 6:5
        4 => -13.69,                 // 5:4
        5 => -1.96,                  // 4:3
        6 if !has(7) => -17.49,      // 7:5
        6 => -9.78,                  // 45:32
        7 => 1.96,                   // 3:2
        8 => 13.69,                  // 8:5
        9 => -15.64,                 // 5:3
        10 if has(4) => -31.17,      // 7:4, the sweet seventh
        10 if has(3) => 17.60,       // 9:5
        10 => -3.91,                 // 16:9
        11 => -11.73,                // 15:8
        _ => 0.0,
    }
}

/// How well a step fits over a root.
const FIT: [f32; 12] = [0.0, -1.2, 0.6, 1.6, 2.0, -0.4, -0.2, 3.0, -0.6, 0.3, 1.0, 0.7];

/// Cents for every note of the octave, given the ones that sound (a bit
/// each, C first) and the lowest. They average to nothing, so the chord as a
/// whole stays where the keyboard is.
pub fn tune(notes: u16, bass: usize) -> [f32; 12] {
    let mut out = [0.0; 12];
    let count = notes.count_ones();
    if count < 2 {
        return out;
    }
    let over = |root: usize| ((notes as u32 | (notes as u32) << 12) >> root) as u16 & 0xfff;
    let score = |root: usize| (0..12).filter(|k| over(root) >> k & 1 == 1).map(|k| FIT[k]).sum::<f32>() + if root == bass { 0.8 } else { 0.0 };
    let root = (0..12).filter(|r| notes >> r & 1 == 1).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(bass);
    let mut mean = 0.0;
    for k in (0..12).filter(|k| over(root) >> k & 1 == 1) {
        out[(root + k) % 12] = ratio(k, over(root));
        mean += ratio(k, over(root)) / count as f32;
    }
    for (i, o) in out.iter_mut().enumerate() {
        if notes >> i & 1 == 1 {
            *o -= mean;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(keys: &[usize]) -> u16 {
        keys.iter().fold(0, |m, k| m | 1 << (k % 12))
    }

    #[test]
    fn thirds_and_fifths_come_out_pure() {
        // C major in any position, and its relatives
        for (keys, third) in [([0, 4, 7], -13.69), ([4, 7, 12], -13.69), ([7, 12, 16], -13.69)] {
            let t = tune(set(&keys), keys[0] % 12);
            assert!((t[4] - t[0] - third).abs() < 0.01 && (t[7] - t[0] - 1.96).abs() < 0.01, "{keys:?} {t:?}");
            assert!((t[0] + t[4] + t[7]).abs() < 0.01);
        }
        // A minor
        let t = tune(set(&[9, 0, 4]), 9);
        assert!((t[0] - t[9] - 15.64).abs() < 0.01 && (t[4] - t[9] - 1.96).abs() < 0.01);
        // G7 over its third still has G for a root
        let t = tune(set(&[11, 2, 5, 7]), 11);
        assert!((t[5] - t[7] + 31.17).abs() < 0.01, "{t:?}");
        assert_eq!(tune(set(&[3]), 3), [0.0; 12]);
        // nothing is ever far off
        for n in 1..4096u16 {
            let b = n.trailing_zeros() as usize;
            assert!(tune(n, b).iter().all(|c| c.abs() < 40.0), "{n:b}");
        }
    }
}
