// ============================================================================
// NOTICE: Full documentation, design decisions, and fix history for this file
// live in docs/chemistry_core.md, section "simulation/reaction_tests.rs"
// ============================================================================
use super::*;
use crate::simulation::{despawn_atom, init, spawn_atom, step, take_bond_events};
use crate::AtomHandle;

/// A centre atom with `n` hydrogens around it at bonding distance, far
/// enough apart from each other not to bond among themselves.
fn hub(mode: u8, centre: i32, n: usize) -> (SimContext, AtomHandle) {
    let corners = [(1.0, 1.0, 1.0), (1.0, -1.0, -1.0), (-1.0, 1.0, -1.0), (-1.0, -1.0, 1.0)];
    let mut ctx = SimContext::new(10.0);
    set_bonding_mode(&mut ctx, mode);
    let c = spawn_atom(&mut ctx, centre, [0.0; 3]);
    let d = 1.05 * crate::chem_bond_r_min(centre, 1) / 3f32.sqrt();
    for &(x, y, z) in corners.iter().take(n) {
        spawn_atom(&mut ctx, 1, [x * d, y * d, z * d]);
    }
    for _ in 0..200 {
        step(&mut ctx, 1.0, 10.0);
    }
    (ctx, c)
}

fn slots(ctx: &SimContext, h: AtomHandle) -> u16 {
    used_slots(ctx, ctx.slot_of.get(h.index).map(|&p| p as usize).unwrap())
}

#[test]
fn a_new_context_has_every_rule_off() {
    let ctx = SimContext::new(10.0);
    assert_eq!(ctx.rules.mode(), BONDING_PROXIMITY);
    assert!(ctx.rules.walls.is_none() && ctx.rules.thermostat.is_none());
    assert_eq!(ctx.rules.heat_rate_per_fs, 0.0);
}

#[test]
fn proximity_mode_keeps_bonding_past_valence() {
    let (ctx, o) = hub(BONDING_PROXIMITY, 8, 4);
    assert_eq!(slots(&ctx, o), 4);
}

#[test]
fn limited_and_strongest_modes_stop_oxygen_at_two() {
    for mode in [BONDING_LIMITED, BONDING_STRONGEST] {
        let (ctx, o) = hub(mode, 8, 4);
        assert_eq!(slots(&ctx, o), 2, "mode {mode}");
    }
}

#[test]
fn an_override_changes_the_limit() {
    let mut ctx = SimContext::new(10.0);
    assert_eq!(element_bond_limit(&ctx, 8), 2);
    set_element_bond_limit(&mut ctx, 8, 3);
    assert_eq!(element_bond_limit(&ctx, 8), 3);
}

#[test]
fn strongest_mode_makes_a_double_bond_from_free_slots() {
    let mut ctx = SimContext::new(10.0);
    set_bonding_mode(&mut ctx, BONDING_STRONGEST);
    spawn_atom(&mut ctx, 8, [0.0; 3]);
    spawn_atom(&mut ctx, 8, [1.02 * crate::chem_bond_r_min(8, 8), 0.0, 0.0]);
    for _ in 0..50 {
        step(&mut ctx, 1.0, 10.0);
    }
    assert!((bond_energy_total(&ctx) - 498.0).abs() < 1e-3);
}

#[test]
fn a_caller_chosen_order_ceiling_is_respected_in_strongest_mode() {
    let mut ctx = SimContext::new(10.0);
    set_bonding_mode(&mut ctx, BONDING_STRONGEST);
    crate::simulation::set_max_bond_order(&mut ctx, 1);
    spawn_atom(&mut ctx, 8, [0.0; 3]);
    spawn_atom(&mut ctx, 8, [1.02 * crate::chem_bond_r_min(8, 8), 0.0, 0.0]);
    for _ in 0..50 {
        step(&mut ctx, 1.0, 10.0);
    }
    assert!((bond_energy_total(&ctx) - 146.0).abs() < 1e-3);
}

#[test]
fn a_weak_partner_is_given_up_for_a_stronger_one() {
    // H-H (436) is formed first. An oxygen arriving next to it is worth
    // more to one of them (463), so that hydrogen changes partner.
    let mut ctx = SimContext::new(10.0);
    set_bonding_mode(&mut ctx, BONDING_STRONGEST);
    let r = crate::chem_bond_r_min(1, 8) * 1.02;
    spawn_atom(&mut ctx, 1, [0.0; 3]);
    spawn_atom(&mut ctx, 1, [crate::chem_bond_r_min(1, 1) * 1.02, 0.0, 0.0]);
    step(&mut ctx, 0.001, 10.0);
    assert!((bond_energy_total(&ctx) - 436.0).abs() < 1e-3);
    spawn_atom(&mut ctx, 8, [0.0, r, 0.0]);
    let mut n = 0i32;
    take_bond_events(&mut ctx, &mut n);
    step(&mut ctx, 0.001, 10.0);
    assert!((bond_energy_total(&ctx) - 463.0).abs() < 1e-3);
    take_bond_events(&mut ctx, &mut n);
    assert_eq!(n, 2, "one bond broken and one formed");
}

#[test]
fn walls_keep_atoms_inside() {
    let mut ctx = SimContext::new(10.0);
    set_walls(&mut ctx, [1.0, 0.0, 0.0], 5.0);
    for k in 0..8 {
        spawn_atom(&mut ctx, 2, [(k % 2) as f32 * 3.0, (k / 2 % 2) as f32 * 3.0, (k / 4) as f32 * 3.0]);
    }
    init(&mut ctx, 3000.0, 7);
    for _ in 0..3000 {
        step(&mut ctx, 1.0, 10.0);
    }
    for a in &ctx.atoms {
        let d = ((a.position[0] - 1.0).powi(2) + a.position[1].powi(2) + a.position[2].powi(2)).sqrt();
        assert!(d <= 5.0 + 0.2, "atom {d} A from the centre");
    }
}

#[test]
fn thermostat_moves_the_temperature_to_the_target() {
    let mut ctx = SimContext::new(10.0);
    set_walls(&mut ctx, [0.0; 3], 20.0);
    for k in 0..27 {
        spawn_atom(&mut ctx, 2, [(k % 3) as f32 * 6.0 - 6.0, (k / 3 % 3) as f32 * 6.0 - 6.0, (k / 9) as f32 * 6.0 - 6.0]);
    }
    init(&mut ctx, 300.0, 3);
    set_thermostat(&mut ctx, 1200.0, 20.0);
    for _ in 0..1000 {
        step(&mut ctx, 1.0, 10.0);
    }
    let t = temperature(&ctx);
    assert!((t - 1200.0).abs() < 120.0, "got {t}");
}

#[test]
fn heat_breaks_weak_bonds_and_cold_does_not() {
    let broke = |kelvin: f32| {
        let mut ctx = SimContext::new(10.0);
        set_bonding_mode(&mut ctx, BONDING_STRONGEST);
        crate::simulation::set_max_bond_order(&mut ctx, 1);
        set_thermostat(&mut ctx, kelvin, 50.0);
        set_heat_breaking(&mut ctx, 0.05);
        spawn_atom(&mut ctx, 8, [0.0; 3]);
        spawn_atom(&mut ctx, 8, [1.02 * crate::chem_bond_r_min(8, 8), 0.0, 0.0]);
        let mut broken = 0;
        for _ in 0..3000 {
            step(&mut ctx, 1.0, 10.0);
            let mut n = 0i32;
            let p = take_bond_events(&mut ctx, &mut n);
            if n > 0 {
                let events = unsafe { core::slice::from_raw_parts(p, n as usize) };
                broken += events.iter().filter(|e| e.kind == 1).count();
            }
        }
        broken
    };
    assert_eq!(broke(300.0), 0);
    assert!(broke(4000.0) > 0);
}

#[test]
fn despawn_with_a_cooling_pair_is_harmless() {
    let mut ctx = SimContext::new(10.0);
    set_bonding_mode(&mut ctx, BONDING_STRONGEST);
    set_thermostat(&mut ctx, 50_000.0, 50.0);
    set_heat_breaking(&mut ctx, 1.0);
    let a = spawn_atom(&mut ctx, 8, [0.0; 3]);
    spawn_atom(&mut ctx, 8, [1.02 * crate::chem_bond_r_min(8, 8), 0.0, 0.0]);
    for _ in 0..5 {
        step(&mut ctx, 1.0, 10.0);
    }
    assert!(despawn_atom(&mut ctx, a));
    step(&mut ctx, 1.0, 10.0);
}
