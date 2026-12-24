# Alembic

Real-time particle chemistry simulation for Unity. Rust simulation core
(spatial hash, Lennard-Jones forces, velocity Verlet integration), SIMD
math via `mid-math`, Burst-batched FFI marshaling, no-GameObject rendering.

Standalone and game-agnostic by design — Alembic does not know about
runes, spells, or any specific game. It simulates atoms; what a project
does with the output (a spell VFX, a crafting result, whatever) lives
outside this package.

## Requirements

This package needs `com.midmanstudio.mdix` for loading `.mdix` chemistry
data at runtime. Unity's Package Manager does not resolve git dependencies
declared inside another package's own `package.json` (only in a project's
own `Packages/manifest.json`), so add this to your project's manifest
directly, alongside Alembic's own entry:

```json
"com.midmanstudio.mdix": "https://github.com/Mid-D-Man/DixScript-Rust.git?path=com.midmanstudio.mdix"
```

Pin this to a tag once DixScript-Rust cuts one for the mdix Unity package —
tracking a branch head is fine for now, not for a shipped build.

## Testing a mixture

No scene or Play Mode needed.

1. In the Project window: **Create > MidManStudio > Alembic > Mixture Test**.
2. In **Ingredients**, type element symbols and how many atoms of each. The
   new asset starts as 20 H and 10 O.
3. Press **Run Test**. The box below lists what came out, for example
   `9 x H2O`, and the Console gets the same text.

Each asset keeps its own ingredients and settings, so make one per mixture.

| Setting | What it does |
|---|---|
| Mode | `Proximity` is the old rule. `BondLimits` stops each element at its usual number of bonds. `StrongerBondsWin` also swaps weak bonds for stronger ones. |
| Heat To K | Heats for the first half, then cools. `0` for no heating. |
| Temperature K | Where the mixture settles. |
| Steps, Runs | How long each run is and how many to add together. |
| Bond Limits, Bond Energies | Replace a built-in value for this test only. |

The same test can be called from code with `MixtureRunner.Run`.

If it reports that the native library is older than the bindings, run the
**Build Rust Native Chemistry Libs** workflow, pull, and restart the Editor
(Unity keeps a loaded native plugin until it restarts).

## Status

`Runtime/Core` (the full `ChemistryLib` FFI layer), `Runtime/Adapters`
(Burst-batched bond marshaling), and `Runtime/Rendering` (atom/bond/angle
renderers, dual instanced/combined-mesh paths, the shared
`InstancedPrimitive_URP` shader) are all implemented against
`chemistry_core`'s current FFI surface — this is no longer scaffold-only,
that note is stale relative to what's actually in this folder now. Native
plugin binaries for Windows/macOS/Linux/Android/iOS/WebGL are committed
under `Runtime/Plugins/Native/`.

What's still open: `Runtime/Core` doesn't yet load chemistry data from
`.mdix` through `com.midmanstudio.mdix` at runtime the way
`Documentation~/index.md`'s own pipeline diagram describes —
`chemistry_core`'s element table is still a hand-synced Rust-side copy
(see `element_data.rs`'s own doc for why), so that diagram is closer to
the target architecture than to what ships today.

See `Documentation~/index.md` for the architecture this is built toward,
and `Samples~/Playground/README.md` for a drop-in Play Mode test scene
that exercises the full spawn/step/render loop end-to-end — the fastest
way to see whether any of the above actually works.
