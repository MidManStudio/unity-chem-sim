// ============================================================================
// NOTICE: Full documentation, design decisions, and fix history for this file
// live in docs/chemistry_core.md, section "simulation/reaction.rs"
// ============================================================================
//! Opt-in chemistry rules on top of the proximity bonding in `simulation.rs`:
//! bond limits, "stronger bonds win", heat that breaks bonds, a spherical
//! wall and a thermostat.
//!
//! Everything here is off on a new context. With it off, `step()` does the
//! same work in the same order as it did before this module existed.

use std::collections::HashMap;

use mid_collections::GenerationalIndex;
use mid_math::Xorshift64;

use super::{
    break_one_bond, form_bond, set_bond_order, temperature, AngleParams, BondParams, SimContext,
};
use crate::{bond_data, element_data, BondEvent};

/// Bond anything reactive that is in range. The behaviour with no rules set.
pub const BONDING_PROXIMITY: u8 = 0;
/// As above, but an atom stops at its element's bond limit.
pub const BONDING_LIMITED: u8 = 1;
/// Bond limits, and a change is made whenever it raises the total bond
/// energy, including taking a bond away from a weaker partner.
pub const BONDING_STRONGEST: u8 = 2;

/// A change has to gain at least this much (kJ/mol), so that equal energies
/// cannot swap back and forth.
const MIN_GAIN_KJ: f32 = 1.0;
/// How long a pair that heat has just split is kept from rejoining.
const PAIR_COOLDOWN_FS: f32 = 100.0;
/// J / (mol K).
const GAS_CONSTANT: f32 = 8.314_462;
/// Time constant used when `set_thermostat` is given none.
const DEFAULT_THERMOSTAT_TAU_FS: f32 = 50.0;

/// One bond this change takes away from a partner to free a slot.
#[derive(Clone, Copy)]
struct Freed {
    partner: usize,
    new_order: u8,
}

#[derive(Clone, Copy)]
struct Proposal {
    gain: f32,
    i: usize,
    j: usize,
    order: u8,
    freed_i: Option<Freed>,
    freed_j: Option<Freed>,
}

/// A generator whose first draws are usable for any seed. Xorshift64 started
/// from a small number returns values near zero for its first few draws, so
/// the seed is mixed (the SplitMix64 finalizer) before use.
fn scrambled_rng(seed: u64) -> Xorshift64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    Xorshift64::new_safe(z ^ (z >> 31))
}

/// Rule settings and scratch buffers, one per `SimContext`.
pub(super) struct Rules {
    mode: u8,
    /// True once a caller has chosen a highest bond order.
    pub(super) order_ceiling_set: bool,
    limit_overrides: HashMap<i32, u8>,
    energy_overrides: HashMap<(i32, i32, u8), f32>,
    walls: Option<([f32; 3], f32)>,
    /// (target temperature in K, time constant in fs)
    thermostat: Option<(f32, f32)>,
    heat_rate_per_fs: f32,
    /// Pairs heat has split, with femtoseconds left before they may rejoin.
    cooling: Vec<(GenerationalIndex, GenerationalIndex, f32)>,
    rng: Xorshift64,
    touched: Vec<bool>,
    proposals: Vec<Proposal>,
}

impl Rules {
    pub(super) fn new() -> Self {
        Self {
            mode: BONDING_PROXIMITY,
            order_ceiling_set: false,
            limit_overrides: HashMap::new(),
            energy_overrides: HashMap::new(),
            walls: None,
            thermostat: None,
            heat_rate_per_fs: 0.0,
            cooling: Vec::new(),
            rng: scrambled_rng(1),
            touched: Vec::new(),
            proposals: Vec::new(),
        }
    }

    pub(super) fn mode(&self) -> u8 {
        self.mode
    }

    pub(super) fn reseed(&mut self, seed: u64) {
        self.rng = scrambled_rng(seed);
    }

    fn limit(&self, z: i32) -> u8 {
        self.limit_overrides
            .get(&z)
            .copied()
            .unwrap_or_else(|| bond_data::default_bond_limit(z))
    }

    fn energy(&self, a: i32, b: i32, order: u8) -> Option<f32> {
        let key = (a.min(b), a.max(b), order);
        if let Some(&e) = self.energy_overrides.get(&key) {
            return Some(e);
        }
        let en_a = element_data::params(a).electronegativity;
        let en_b = element_data::params(b).electronegativity;
        bond_data::default_bond_energy(a, b, order, en_a, en_b)
    }

    /// Energy of a bond that already exists. A bond upgraded by compression
    /// may have no listed value for its order, so it counts singles.
    fn held_energy(&self, a: i32, b: i32, order: u8) -> f32 {
        if order == 0 {
            return 0.0;
        }
        self.energy(a, b, order)
            .or_else(|| self.energy(a, b, 1).map(|e| e * order as f32))
            .unwrap_or(0.0)
    }

    fn is_cooling(&self, a: GenerationalIndex, b: GenerationalIndex) -> bool {
        self.cooling
            .iter()
            .any(|&(x, y, _)| (x == a && y == b) || (x == b && y == a))
    }
}

// ── Settings ────────────────────────────────────────────────────────────────

/// Choose how bonds are made. Values above `BONDING_STRONGEST` are clamped.
/// Bonds that already exist are left as they are.
pub fn set_bonding_mode(ctx: &mut SimContext, mode: u8) {
    ctx.rules.mode = mode.min(BONDING_STRONGEST);
}

/// Override one element's bond limit. 255 means no limit.
pub fn set_element_bond_limit(ctx: &mut SimContext, atomic_number: i32, max_bonds: u8) {
    ctx.rules.limit_overrides.insert(atomic_number, max_bonds);
}

/// The bond limit in force for an element.
pub fn element_bond_limit(ctx: &SimContext, atomic_number: i32) -> u8 {
    ctx.rules.limit(atomic_number)
}

/// Override the energy of one bond (kJ/mol). A value of zero or less
/// removes the override.
pub fn set_bond_energy(ctx: &mut SimContext, a: i32, b: i32, order: u8, kj_per_mol: f32) {
    let key = (a.min(b), a.max(b), order);
    if kj_per_mol > 0.0 {
        ctx.rules.energy_overrides.insert(key, kj_per_mol);
    } else {
        ctx.rules.energy_overrides.remove(&key);
    }
}

/// Keep atoms inside a sphere. A radius of zero or less removes the wall.
pub fn set_walls(ctx: &mut SimContext, center: [f32; 3], radius: f32) {
    ctx.rules.walls = (radius > 0.0).then_some((center, radius));
}

/// Pull the temperature towards `temperature_k`. Zero or less switches the
/// thermostat off, which also stops heat from breaking bonds.
pub fn set_thermostat(ctx: &mut SimContext, temperature_k: f32, tau_fs: f32) {
    let tau = if tau_fs > 0.0 { tau_fs } else { DEFAULT_THERMOSTAT_TAU_FS };
    ctx.rules.thermostat = (temperature_k > 0.0).then_some((temperature_k, tau));
    if ctx.rules.thermostat.is_none() {
        ctx.rules.cooling.clear();
    }
}

/// Let heat break bonds: how often per femtosecond a bond "tries". Zero
/// switches it off. Needs a thermostat, which supplies the temperature.
pub fn set_heat_breaking(ctx: &mut SimContext, attempts_per_fs: f32) {
    ctx.rules.heat_rate_per_fs = attempts_per_fs.max(0.0);
    if ctx.rules.heat_rate_per_fs == 0.0 {
        ctx.rules.cooling.clear();
    }
}

/// Sum of the energy of every bond, kJ/mol. The rise between two reads is
/// the energy a reaction gave out.
pub fn bond_energy_total(ctx: &SimContext) -> f32 {
    let mut total = 0.0;
    for i in 0..ctx.atoms.len() {
        let Some(list) = ctx.bonds.get(ctx.handles[i]) else { continue };
        for b in list {
            let Some(j) = dense(ctx, b.partner) else { continue };
            if j > i {
                total += ctx.rules.held_energy(
                    ctx.atoms[i].atomic_number,
                    ctx.atoms[j].atomic_number,
                    b.order,
                );
            }
        }
    }
    total
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn dense(ctx: &SimContext, h: GenerationalIndex) -> Option<usize> {
    let &pos = ctx.slot_of.get(h.index())?;
    (ctx.handles[pos as usize] == h).then_some(pos as usize)
}

/// Rest length of a single bond between the elements at two positions.
fn rest_length(ctx: &SimContext, i: usize, j: usize) -> f32 {
    let (sigma, _) = element_data::combine(
        element_data::params(ctx.atoms[i].atomic_number),
        element_data::params(ctx.atoms[j].atomic_number),
    );
    sigma * 2f32.powf(1.0 / 6.0)
}

/// Bond orders this atom holds, added up.
fn used_slots(ctx: &SimContext, i: usize) -> u16 {
    ctx.bonds
        .get(ctx.handles[i])
        .map_or(0, |list| list.iter().map(|b| b.order as u16).sum())
}

/// How many more bond orders the atom at `i` may take on.
pub(super) fn free_slots(ctx: &SimContext, i: usize) -> u16 {
    let limit = ctx.rules.limit(ctx.atoms[i].atomic_number);
    if limit == bond_data::UNLIMITED {
        return u16::MAX;
    }
    (limit as u16).saturating_sub(used_slots(ctx, i))
}

/// The cheapest way for the full atom at `i` to free one slot without
/// touching its bond to `keep`: what it costs, and what to change.
fn cheapest_freed(ctx: &SimContext, i: usize, keep: GenerationalIndex) -> Option<(f32, Freed)> {
    let list = ctx.bonds.get(ctx.handles[i])?;
    let zi = ctx.atoms[i].atomic_number;
    let mut best: Option<(f32, Freed)> = None;
    for b in list {
        if b.partner == keep || ctx.suppressed.contains(b.partner) {
            continue;
        }
        let Some(k) = dense(ctx, b.partner) else { continue };
        let zk = ctx.atoms[k].atomic_number;
        let lower = b.order - 1;
        let keeps_lower = lower > 0 && ctx.rules.energy(zi, zk, lower).is_some();
        let new_order = if keeps_lower { lower } else { 0 };
        let cost = ctx.rules.held_energy(zi, zk, b.order) - ctx.rules.held_energy(zi, zk, new_order);
        if best.map_or(true, |(c, f)| cost < c || (cost == c && k < f.partner)) {
            best = Some((cost, Freed { partner: k, new_order }));
        }
    }
    best
}

/// Would raising the bond between `i` and `j` by one order raise the total
/// energy?
fn consider(ctx: &SimContext, params: &BondParams, ceiling: u8, i: usize, j: usize) -> Option<Proposal> {
    let (hi, hj) = (ctx.handles[i], ctx.handles[j]);
    if ctx.suppressed.contains(hj) || ctx.rules.is_cooling(hi, hj) {
        return None;
    }
    let (zi, zj) = (ctx.atoms[i].atomic_number, ctx.atoms[j].atomic_number);
    if element_data::reactivity_index(element_data::params(zj)) < params.min_reactivity {
        return None;
    }
    let existing = ctx
        .bonds
        .get(hi)
        .and_then(|list| list.iter().find(|b| b.partner == hj))
        .map_or(0, |b| b.order);
    let order = existing + 1;
    if order > ceiling || order > ctx.rules.limit(zi) || order > ctx.rules.limit(zj) {
        return None;
    }
    // A new bond needs the pair to be at bonding distance. A pair that is
    // already bonded only needs the slots.
    if existing == 0 {
        let r = (ctx.positions[j] - ctx.positions[i]).length_sq().sqrt();
        let r_min = rest_length(ctx, i, j);
        if r > r_min * params.range_factor || r < r_min * params.min_range_factor {
            return None;
        }
    }
    let mut gain = ctx.rules.energy(zi, zj, order)? - ctx.rules.held_energy(zi, zj, existing);
    let mut freed_i = None;
    if free_slots(ctx, i) == 0 {
        let (cost, freed) = cheapest_freed(ctx, i, hj)?;
        gain -= cost;
        freed_i = Some(freed);
    }
    let mut freed_j = None;
    if free_slots(ctx, j) == 0 {
        let (cost, freed) = cheapest_freed(ctx, j, hi)?;
        gain -= cost;
        freed_j = Some(freed);
    }
    (gain > MIN_GAIN_KJ).then_some(Proposal { gain, i, j, order, freed_i, freed_j })
}

/// Change the bond between two positions to `new_order`, 0 removing it, and
/// record the event.
fn change_order(ctx: &mut SimContext, i: usize, j: usize, new_order: u8, params: &BondParams) {
    let (hi, hj) = (ctx.handles[i], ctx.handles[j]);
    let old = ctx
        .bonds
        .get(hi)
        .and_then(|list| list.iter().find(|b| b.partner == hj))
        .map_or(0, |b| b.order);
    let kind = if new_order == 0 {
        break_one_bond(ctx, hi, hj);
        1
    } else {
        let eq_len = rest_length(ctx, i, j) * params.order_length_factor[(new_order - 1) as usize];
        set_bond_order(ctx, hi, hj, new_order, eq_len);
        2
    };
    ctx.bond_events_scratch.push(BondEvent {
        atom_a_index: i as u32,
        atom_b_index: j as u32,
        kind,
        order: if new_order == 0 { old } else { new_order },
    });
}

// ── Per-step work ───────────────────────────────────────────────────────────

/// Replaces Pass 2 of `compute_bonds` in `BONDING_STRONGEST` mode. Each atom
/// takes part in at most one change per call, so every change is applied
/// against the bonds it was judged on.
pub(super) fn react(ctx: &mut SimContext, params: &BondParams, angle_params: &AngleParams) {
    let n = ctx.atoms.len();
    let ceiling = if ctx.rules.order_ceiling_set { params.max_bond_order } else { 3 };

    let mut proposals = core::mem::take(&mut ctx.rules.proposals);
    proposals.clear();
    {
        let c: &SimContext = ctx;
        for i in 0..n {
            if c.suppressed.contains(c.handles[i]) {
                continue;
            }
            let p = element_data::params(c.atoms[i].atomic_number);
            if element_data::reactivity_index(p) < params.min_reactivity {
                continue;
            }
            c.grid.for_each_candidate(c.positions[i], |j| {
                let j = j as usize;
                if j <= i {
                    return;
                }
                if let Some(p) = consider(c, params, ceiling, i, j) {
                    proposals.push(p);
                }
            });
        }
    }
    proposals.sort_by(|a, b| b.gain.total_cmp(&a.gain).then(a.i.cmp(&b.i)).then(a.j.cmp(&b.j)));

    let mut touched = core::mem::take(&mut ctx.rules.touched);
    touched.clear();
    touched.resize(n, false);
    for p in &proposals {
        let k_i = p.freed_i.map(|f| f.partner);
        let k_j = p.freed_j.map(|f| f.partner);
        if [Some(p.i), Some(p.j), k_i, k_j].into_iter().flatten().any(|a| touched[a]) {
            continue;
        }
        for a in [Some(p.i), Some(p.j), k_i, k_j].into_iter().flatten() {
            touched[a] = true;
        }
        if let Some(f) = p.freed_i {
            change_order(ctx, p.i, f.partner, f.new_order, params);
        }
        if let Some(f) = p.freed_j {
            change_order(ctx, p.j, f.partner, f.new_order, params);
        }
        if p.order == 1 {
            let (hi, hj) = (ctx.handles[p.i], ctx.handles[p.j]);
            let eq_len = rest_length(ctx, p.i, p.j);
            form_bond(ctx, hi, hj, eq_len, angle_params);
            ctx.bond_events_scratch.push(BondEvent {
                atom_a_index: p.i as u32,
                atom_b_index: p.j as u32,
                kind: 0,
                order: 1,
            });
        } else {
            change_order(ctx, p.i, p.j, p.order, params);
        }
    }
    ctx.rules.touched = touched;
    ctx.rules.proposals = proposals;
}

/// Lower a bond by one order with an Arrhenius chance per step.
pub(super) fn heat_break(ctx: &mut SimContext, params: &BondParams, dt: f32) {
    let rate = ctx.rules.heat_rate_per_fs;
    let Some((temperature_k, _)) = ctx.rules.thermostat else { return };
    if rate <= 0.0 {
        return;
    }
    ctx.rules.cooling.retain_mut(|c| {
        c.2 -= dt;
        c.2 > 0.0
    });

    let mut rng = ctx.rules.rng.clone();
    let mut broken: Vec<(usize, usize, u8)> = Vec::new();
    for i in 0..ctx.atoms.len() {
        let Some(list) = ctx.bonds.get(ctx.handles[i]) else { continue };
        for b in list {
            let Some(j) = dense(ctx, b.partner) else { continue };
            if j <= i {
                continue;
            }
            let (zi, zj) = (ctx.atoms[i].atomic_number, ctx.atoms[j].atomic_number);
            let lower = b.order - 1;
            let step_energy =
                ctx.rules.held_energy(zi, zj, b.order) - ctx.rules.held_energy(zi, zj, lower);
            let chance = rate * dt * (-step_energy * 1000.0 / (GAS_CONSTANT * temperature_k)).exp();
            if rng.f32() < chance {
                broken.push((i, j, lower));
            }
        }
    }
    ctx.rules.rng = rng;

    for (i, j, lower) in broken {
        let (hi, hj) = (ctx.handles[i], ctx.handles[j]);
        change_order(ctx, i, j, lower, params);
        ctx.rules.cooling.push((hi, hj, PAIR_COOLDOWN_FS));
    }
}

/// Put any atom that has left the sphere back on it, moving inwards.
pub(super) fn apply_walls(ctx: &mut SimContext) {
    let Some((center, radius)) = ctx.rules.walls else { return };
    for a in ctx.atoms.iter_mut() {
        let d = [
            a.position[0] - center[0],
            a.position[1] - center[1],
            a.position[2] - center[2],
        ];
        let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if dist <= radius {
            continue;
        }
        let n = [d[0] / dist, d[1] / dist, d[2] / dist];
        for k in 0..3 {
            a.position[k] = center[k] + n[k] * radius;
        }
        let outward = a.velocity[0] * n[0] + a.velocity[1] * n[1] + a.velocity[2] * n[2];
        if outward > 0.0 {
            for k in 0..3 {
                a.velocity[k] -= 2.0 * outward * n[k];
            }
        }
    }
}

/// Berendsen velocity scaling towards the target temperature. The factor is
/// clamped so that one step can never change speeds violently.
pub(super) fn apply_thermostat(ctx: &mut SimContext, dt: f32) {
    let Some((target, tau)) = ctx.rules.thermostat else { return };
    let now = temperature(ctx);
    if now <= 1e-3 {
        return;
    }
    let factor = (1.0 + (dt / tau).min(1.0) * (target / now - 1.0))
        .max(0.0)
        .sqrt()
        .clamp(0.8, 1.25);
    for a in ctx.atoms.iter_mut() {
        for v in a.velocity.iter_mut() {
            *v *= factor;
        }
    }
}

#[cfg(test)]
#[path = "reaction_tests.rs"]
mod tests;
