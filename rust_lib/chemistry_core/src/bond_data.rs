// ============================================================================
// NOTICE: Full documentation, design decisions, and fix history for this file
// live in docs/chemistry_core.md, section "bond_data.rs"
// ============================================================================
//! Per-element bond limits and per-pair bond energies, used only when a
//! context has bond limits switched on (see `reaction.rs`).
//!
//! Energies are kJ per mole of bonds. A game can override any of them at
//! runtime, so these are defaults and not the last word.

/// An element with no entry below is not limited.
pub const UNLIMITED: u8 = u8::MAX;

/// Energy assumed for an element's bond to itself when nothing is tabulated,
/// only used to feed the estimate for a pair that has no listed value.
const FALLBACK_SELF_ENERGY: f32 = 150.0;

/// Default number of bonds (orders added up) an element can hold: its usual
/// valence, or `UNLIMITED` where there is no single usual one in this table.
pub fn default_bond_limit(z: i32) -> u8 {
    match z {
        2 | 10 | 18 | 36 | 54 | 86 => 0,
        1 | 3 | 9 | 11 | 17 | 19 | 35 | 47 | 53 => 1,
        4 | 8 | 12 | 20 | 29 | 30 | 80 | 82 => 2,
        5 | 7 | 13 | 26 | 33 | 51 | 79 => 3,
        6 | 14 | 50 => 4,
        15 => 5,
        16 => 6,
        _ => UNLIMITED,
    }
}

/// Listed single, double and triple bond energies for a pair, `a <= b`.
/// `0.0` means nothing is listed for that order.
///
/// Sources are given per group in docs/chemistry_core.md.
fn listed(a: i32, b: i32) -> Option<[f32; 3]> {
    let row = match (a, b) {
        // Non-metal pairs.
        (1, 1) => [436.0, 0.0, 0.0],
        (1, 6) => [413.0, 0.0, 0.0],
        (1, 7) => [391.0, 0.0, 0.0],
        (1, 8) => [463.0, 0.0, 0.0],
        (1, 9) => [565.0, 0.0, 0.0],
        (1, 15) => [322.0, 0.0, 0.0],
        (1, 16) => [347.0, 0.0, 0.0],
        (1, 17) => [432.0, 0.0, 0.0],
        (6, 6) => [346.0, 602.0, 835.0],
        (6, 7) => [305.0, 615.0, 887.0],
        (6, 8) => [358.0, 799.0, 0.0],
        (6, 9) => [485.0, 0.0, 0.0],
        (6, 16) => [272.0, 577.0, 0.0],
        (6, 17) => [339.0, 0.0, 0.0],
        (7, 7) => [163.0, 418.0, 945.0],
        (7, 8) => [201.0, 607.0, 0.0],
        (7, 9) => [283.0, 0.0, 0.0],
        (7, 17) => [192.0, 0.0, 0.0],
        (8, 8) => [146.0, 498.0, 0.0],
        (8, 9) => [190.0, 0.0, 0.0],
        (8, 15) => [0.0, 460.0, 0.0],
        (8, 16) => [364.0, 523.0, 0.0],
        (8, 17) => [218.0, 0.0, 0.0],
        (9, 9) => [155.0, 0.0, 0.0],
        (9, 17) => [253.0, 0.0, 0.0],
        (15, 15) => [209.0, 0.0, 489.0],
        (16, 16) => [226.0, 425.0, 0.0],
        (16, 17) => [255.0, 0.0, 0.0],
        (17, 17) => [242.0, 0.0, 0.0],
        // Metals with themselves.
        (11, 11) => [74.8, 0.0, 0.0],
        (12, 12) => [11.3, 0.0, 0.0],
        (13, 13) => [264.3, 0.0, 0.0],
        (19, 19) => [57.0, 0.0, 0.0],
        (20, 20) => [16.5, 0.0, 0.0],
        (26, 26) => [118.0, 0.0, 0.0],
        (29, 29) => [201.0, 0.0, 0.0],
        (80, 80) => [8.1, 0.0, 0.0],
        // Metals with oxygen, sulfur and chlorine.
        (8, 11) => [270.0, 0.0, 0.0],
        (8, 12) => [358.2, 0.0, 0.0],
        (8, 13) => [501.9, 0.0, 0.0],
        (8, 19) => [271.5, 0.0, 0.0],
        (8, 20) => [383.3, 0.0, 0.0],
        (8, 26) => [407.0, 0.0, 0.0],
        (8, 29) => [287.4, 0.0, 0.0],
        (8, 80) => [269.0, 0.0, 0.0],
        (11, 17) => [412.1, 0.0, 0.0],
        (12, 16) => [234.0, 0.0, 0.0],
        (12, 17) => [312.0, 0.0, 0.0],
        (13, 16) => [332.0, 0.0, 0.0],
        (13, 17) => [502.0, 0.0, 0.0],
        (16, 20) => [335.0, 0.0, 0.0],
        (16, 26) => [328.9, 0.0, 0.0],
        (16, 29) => [274.5, 0.0, 0.0],
        (16, 80) => [217.3, 0.0, 0.0],
        (17, 19) => [433.0, 0.0, 0.0],
        (17, 20) => [409.0, 0.0, 0.0],
        (17, 26) => [335.5, 0.0, 0.0],
        (17, 29) => [377.8, 0.0, 0.0],
        (17, 80) => [92.0, 0.0, 0.0],
        _ => return None,
    };
    Some(row)
}

/// Energy of a bond of `order` between elements `a` and `b`, or `None` if
/// that order is not available.
///
/// A listed value is used as it is. A single bond with no listed value is
/// estimated with Pauling's relation from the two elements'
/// bonds to themselves and their electronegativity difference.
pub fn default_bond_energy(a: i32, b: i32, order: u8, en_a: f32, en_b: f32) -> Option<f32> {
    if !(1..=3).contains(&order) {
        return None;
    }
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    if let Some(row) = listed(lo, hi) {
        let e = row[(order - 1) as usize];
        if e > 0.0 {
            return Some(e);
        }
    }
    if order != 1 {
        return None;
    }
    let self_energy = |z: i32| listed(z, z).map_or(FALLBACK_SELF_ENERGY, |r| r[0]);
    let diff = en_a - en_b;
    Some((self_energy(a) * self_energy(b)).sqrt() + 96.5 * diff * diff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_values_are_symmetric_and_orders_rise() {
        assert_eq!(default_bond_energy(1, 8, 1, 2.2, 3.44), Some(463.0));
        assert_eq!(default_bond_energy(8, 1, 1, 3.44, 2.2), Some(463.0));
        let single = default_bond_energy(8, 8, 1, 3.44, 3.44).unwrap();
        let double = default_bond_energy(8, 8, 2, 3.44, 3.44).unwrap();
        assert!(double > 2.0 * single, "O=O is worth more than two O-O");
        assert_eq!(default_bond_energy(8, 8, 3, 3.44, 3.44), None);
    }

    #[test]
    fn unlisted_pairs_get_an_estimated_single_bond_only() {
        let e = default_bond_energy(11, 16, 1, 0.93, 2.58).unwrap();
        let expected = (74.8f32 * 226.0).sqrt() + 96.5 * (0.93f32 - 2.58).powi(2);
        assert!((e - expected).abs() < 1e-3);
        assert_eq!(default_bond_energy(11, 16, 2, 0.93, 2.58), None);
        // P-O lists a double bond only, so its single bond is estimated.
        assert!(default_bond_energy(15, 8, 1, 2.19, 3.44).is_some());
    }

    #[test]
    fn limits_follow_usual_valence() {
        for (z, n) in [(1, 1), (2, 0), (6, 4), (7, 3), (8, 2), (11, 1), (16, 6), (26, 3)] {
            assert_eq!(default_bond_limit(z), n, "Z={z}");
        }
        assert_eq!(default_bond_limit(92), UNLIMITED);
    }
}
