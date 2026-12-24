// ============================================================================
// NOTICE: Full documentation, design decisions, and fix history for this file
// live in docs/com.midmanstudio.alembic.md, section "Runtime/Core/MixtureTest.cs"
// ============================================================================
// Runs one mixture in a private simulation context and counts what came out.
// No scene, renderer or Play Mode is needed.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using UnityEngine;

namespace MidManStudio.Alembic.Core
{
    /// <summary>One ingredient: an element symbol (or a custom element's number) and how many atoms.</summary>
    [Serializable]
    public struct MixtureIngredient
    {
        public string Element;
        public int Atoms;

        public MixtureIngredient(string element, int atoms)
        {
            Element = element;
            Atoms = atoms;
        }
    }

    /// <summary>Replaces an element's built-in bond limit for one test.</summary>
    [Serializable]
    public struct BondLimitOverride
    {
        public string Element;
        [Range(0, 255)] public int MaxBonds;
    }

    /// <summary>Replaces one built-in bond energy for one test.</summary>
    [Serializable]
    public struct BondEnergyOverride
    {
        public string ElementA;
        public string ElementB;
        [Range(1, 3)] public int Order;
        public float KjPerMol;
    }

    /// <summary>Everything about a test except the ingredients.</summary>
    [Serializable]
    public sealed class MixtureSettings
    {
        public ChemBondingMode Mode = ChemBondingMode.StrongerBondsWin;

        [Range(1, 3)] public int MaxBondOrder = 3;

        [Tooltip("Keep atoms inside a sphere.")]
        public bool UseFlask = true;

        [Tooltip("Smallest flask radius in Angstroms. Grows if the atoms need more room to start.")]
        public float FlaskRadius = 9f;

        [Tooltip("Temperature the mixture settles at, Kelvin.")]
        public float TemperatureK = 300f;

        [Tooltip("Heat to this for the first half, then cool. 0 means no heating.")]
        public float HeatToK = 2500f;

        [Tooltip("How often heat tries to break a bond while heating. 0 means never.")]
        public float HeatAttemptsPerFs = 0.05f;

        [Range(100, 200000)] public int Steps = 20000;

        public float DtFs = 1f;

        [Tooltip("Repeat with different random starts and add the results up.")]
        [Range(1, 20)] public int Runs = 5;

        public int Seed = 1;

        public List<BondLimitOverride> BondLimits = new List<BondLimitOverride>();
        public List<BondEnergyOverride> BondEnergies = new List<BondEnergyOverride>();
    }

    /// <summary>What a test produced, added up over every run.</summary>
    public sealed class MixtureResult
    {
        /// <summary>Product formula to how many of it appeared.</summary>
        public readonly Dictionary<string, int> Products = new Dictionary<string, int>();

        /// <summary>Total bond energy at the end, kJ/mol, averaged over the runs.</summary>
        public float BondEnergyKjMol;

        public int RunsCompleted;
        public bool Cancelled;

        public string Report()
        {
            var lines = new List<KeyValuePair<string, int>>(Products);
            lines.Sort((a, b) => b.Value != a.Value ? b.Value.CompareTo(a.Value) : string.CompareOrdinal(a.Key, b.Key));

            var text = new StringBuilder();
            text.Append("Runs completed: ").Append(RunsCompleted);
            if (Cancelled) text.Append(" (cancelled)");
            text.Append('\n').Append("Bond energy at the end (average): ")
                .Append(BondEnergyKjMol.ToString("0")).Append(" kJ/mol\n");
            foreach (var line in lines)
                text.Append(line.Value).Append(" x ").Append(line.Key).Append('\n');
            return text.ToString();
        }
    }

    /// <summary>Spawns a mixture, steps it, and groups bonded atoms into products.</summary>
    public static class MixtureRunner
    {
        public const int MaxAtoms = 2000;

        private const int ProgressInterval = 500;
        private const float StartRadius = 6f;

        private static readonly string[] Symbols =
        {
            "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne",
            "Na", "Mg", "Al", "Si", "P", "S", "Cl", "Ar", "K", "Ca",
            "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn",
            "Ga", "Ge", "As", "Se", "Br", "Kr", "Rb", "Sr", "Y", "Zr",
            "Nb", "Mo", "Tc", "Ru", "Rh", "Pd", "Ag", "Cd", "In", "Sn",
            "Sb", "Te", "I", "Xe", "Cs", "Ba", "La", "Ce", "Pr", "Nd",
            "Pm", "Sm", "Eu", "Gd", "Tb", "Dy", "Ho", "Er", "Tm", "Yb",
            "Lu", "Hf", "Ta", "W", "Re", "Os", "Ir", "Pt", "Au", "Hg",
            "Tl", "Pb", "Bi", "Po", "At", "Rn", "Fr", "Ra", "Ac", "Th",
            "Pa", "U", "Np", "Pu", "Am", "Cm", "Bk", "Cf", "Es", "Fm",
            "Md", "No", "Lr", "Rf", "Db", "Sg", "Bh", "Hs", "Mt", "Ds",
            "Rg", "Cn", "Nh", "Fl", "Mc", "Lv", "Ts", "Og",
        };

        /// <summary>Element symbol or number to atomic number. Returns 0 if it is neither.</summary>
        public static int AtomicNumberOf(string element)
        {
            if (string.IsNullOrWhiteSpace(element)) return 0;
            string trimmed = element.Trim();
            for (int i = 0; i < Symbols.Length; i++)
                if (string.Equals(Symbols[i], trimmed, StringComparison.OrdinalIgnoreCase))
                    return i + 1;
            return int.TryParse(trimmed, out int number) && number > 0 ? number : 0;
        }

        private static string SymbolOf(int atomicNumber) =>
            atomicNumber >= 1 && atomicNumber <= Symbols.Length ? Symbols[atomicNumber - 1] : "[" + atomicNumber + "]";

        /// <summary>
        /// Run the mixture. <paramref name="progress"/> receives 0 to 1 and
        /// returns false to stop early. Throws ArgumentException for a bad
        /// ingredient list and InvalidOperationException if the native
        /// library is missing or older than these bindings.
        /// </summary>
        public static MixtureResult Run(
            IReadOnlyList<MixtureIngredient> ingredients,
            MixtureSettings settings,
            Func<float, bool> progress = null)
        {
            if (ingredients == null) throw new ArgumentException("No ingredients.");
            if (settings == null) throw new ArgumentException("No settings.");
            if (!ChemistryLib.IsAvailable)
                throw new InvalidOperationException("The chemistry native library did not load.");
            ChemistryLib.ValidateStructSizes();

            var atoms = new List<int>();
            var order = new List<int>();
            foreach (var ingredient in ingredients)
            {
                int z = AtomicNumberOf(ingredient.Element);
                if (z == 0 || !ChemistryLib.IsElementRegistered(z))
                    throw new ArgumentException($"Unknown element '{ingredient.Element}'.");
                if (ingredient.Atoms < 0 || ingredient.Atoms > MaxAtoms - atoms.Count)
                    throw new ArgumentException($"Atom counts must be 0 or more, with at most {MaxAtoms} atoms in total.");
                if (!order.Contains(z)) order.Add(z);
                for (int i = 0; i < ingredient.Atoms; i++) atoms.Add(z);
            }
            if (atoms.Count == 0) throw new ArgumentException("Add at least one atom.");

            var result = new MixtureResult();
            float energySum = 0f;
            int runs = Mathf.Max(1, settings.Runs);

            try
            {
                for (int run = 0; run < runs && !result.Cancelled; run++)
                {
                    IntPtr ctx = ChemistryLib.chem_context_create(10f);
                    try
                    {
                        if (RunOnce(ctx, atoms, settings, run, runs, progress))
                        {
                            Collect(ctx, order, result.Products);
                            energySum += ChemistryLib.chem_bond_energy_total(ctx);
                            result.RunsCompleted++;
                        }
                        else
                        {
                            result.Cancelled = true;
                        }
                    }
                    finally
                    {
                        ChemistryLib.chem_context_destroy(ctx);
                    }
                }
            }
            catch (EntryPointNotFoundException ex)
            {
                throw new InvalidOperationException(
                    "The native chemistry library is older than the C# bindings. Run the " +
                    "'Build Rust Native Chemistry Libs' workflow, pull, and restart the Editor. " +
                    ex.Message, ex);
            }

            if (result.RunsCompleted > 0) result.BondEnergyKjMol = energySum / result.RunsCompleted;
            return result;
        }

        private static bool RunOnce(
            IntPtr ctx, List<int> atoms, MixtureSettings settings, int run, int runs, Func<float, bool> progress)
        {
            ulong seed = Scramble(unchecked((ulong)(settings.Seed + (long)run)));
            var random = new System.Random(unchecked((int)seed));

            ChemistryLib.chem_set_max_bond_order(ctx, (byte)Mathf.Clamp(settings.MaxBondOrder, 1, 3));
            ApplyOverrides(ctx, settings);

            float radius = Place(ctx, Shuffled(atoms, random), random);
            ChemistryLib.chem_init(ctx, settings.TemperatureK, seed);
            ChemistryLib.SetBondingMode(ctx, settings.Mode);
            if (settings.UseFlask)
                ChemistryLib.chem_set_walls(ctx, 0f, 0f, 0f, Mathf.Max(radius + 1f, settings.FlaskRadius));

            bool heating = settings.HeatToK > 0f;
            ChemistryLib.chem_set_thermostat(ctx, heating ? settings.HeatToK : settings.TemperatureK, 50f);
            if (heating) ChemistryLib.chem_set_heat_breaking(ctx, settings.HeatAttemptsPerFs);

            int steps = Mathf.Max(1, settings.Steps);
            for (int step = 0; step < steps; step++)
            {
                if (heating && step == steps / 2)
                    ChemistryLib.chem_set_thermostat(ctx, settings.TemperatureK, 200f);

                if (progress != null && step % ProgressInterval == 0 && !progress((run + step / (float)steps) / runs))
                    return false;

                ChemistryLib.chem_step(ctx, settings.DtFs, 10f);
            }
            return true;
        }

        private static void ApplyOverrides(IntPtr ctx, MixtureSettings settings)
        {
            if (settings.BondLimits != null)
            {
                foreach (var limit in settings.BondLimits)
                {
                    int z = AtomicNumberOf(limit.Element);
                    if (z == 0) throw new ArgumentException($"Unknown element '{limit.Element}' in bond limits.");
                    ChemistryLib.chem_set_element_bond_limit(ctx, z, (byte)Mathf.Clamp(limit.MaxBonds, 0, 255));
                }
            }

            if (settings.BondEnergies != null)
            {
                foreach (var energy in settings.BondEnergies)
                {
                    int a = AtomicNumberOf(energy.ElementA);
                    int b = AtomicNumberOf(energy.ElementB);
                    if (a == 0 || b == 0)
                        throw new ArgumentException($"Unknown element in bond energy '{energy.ElementA}-{energy.ElementB}'.");
                    ChemistryLib.chem_set_bond_energy(ctx, a, b, (byte)Mathf.Clamp(energy.Order, 1, 3), energy.KjPerMol);
                }
            }
        }

        // SplitMix64 finaliser: turns a small, readable seed into well-spread bits.
        private static ulong Scramble(ulong value)
        {
            unchecked
            {
                ulong x = value + 0x9E3779B97F4A7C15UL;
                x = (x ^ (x >> 30)) * 0xBF58476D1CE4E5B9UL;
                x = (x ^ (x >> 27)) * 0x94D049BB133111EBUL;
                return x ^ (x >> 31);
            }
        }

        private static List<int> Shuffled(List<int> source, System.Random random)
        {
            var copy = new List<int>(source);
            for (int i = copy.Count - 1; i > 0; i--)
            {
                int j = random.Next(i + 1);
                (copy[i], copy[j]) = (copy[j], copy[i]);
            }
            return copy;
        }

        // Random positions with no pair closer than its own rest length. The
        // sphere grows until every atom fits. Returns the radius used.
        private static float Place(IntPtr ctx, List<int> atoms, System.Random random)
        {
            float radius = StartRadius;
            var x = new float[atoms.Count];
            var y = new float[atoms.Count];
            var z = new float[atoms.Count];
            var spacing = new Dictionary<(int, int), float>();

            while (true)
            {
                int placed = 0;
                while (placed < atoms.Count && TryPlace(atoms, placed, radius, random, x, y, z, spacing)) placed++;
                if (placed == atoms.Count) break;
                radius *= 1.05f;
            }

            for (int i = 0; i < atoms.Count; i++)
                ChemistryLib.chem_spawn_atom(ctx, atoms[i], x[i], y[i], z[i]);
            return radius;
        }

        private static bool TryPlace(
            List<int> atoms, int index, float radius, System.Random random,
            float[] x, float[] y, float[] z, Dictionary<(int, int), float> spacing)
        {
            for (int attempt = 0; attempt < 300; attempt++)
            {
                float px = (float)(random.NextDouble() * 2.0 - 1.0) * radius;
                float py = (float)(random.NextDouble() * 2.0 - 1.0) * radius;
                float pz = (float)(random.NextDouble() * 2.0 - 1.0) * radius;
                if (px * px + py * py + pz * pz > radius * radius) continue;

                bool clear = true;
                for (int other = 0; other < index && clear; other++)
                {
                    var pair = (atoms[index], atoms[other]);
                    if (!spacing.TryGetValue(pair, out float need))
                    {
                        need = ChemistryLib.chem_bond_r_min(pair.Item1, pair.Item2);
                        spacing[pair] = need;
                    }
                    float dx = px - x[other], dy = py - y[other], dz = pz - z[other];
                    clear = dx * dx + dy * dy + dz * dz >= need * need;
                }
                if (!clear) continue;

                x[index] = px;
                y[index] = py;
                z[index] = pz;
                return true;
            }
            return false;
        }

        // Union-find over the live bonds; every connected group is one product.
        private static void Collect(IntPtr ctx, List<int> order, Dictionary<string, int> products)
        {
            int atomCount = ChemistryLib.chem_atom_count(ctx);
            var parent = new int[atomCount];
            for (int i = 0; i < atomCount; i++) parent[i] = i;

            int Root(int i)
            {
                while (parent[i] != i)
                {
                    parent[i] = parent[parent[i]];
                    i = parent[i];
                }
                return i;
            }

            IntPtr bonds = ChemistryLib.chem_bonds_ptr(ctx, out int bondCount);
            int bondSize = Marshal.SizeOf<BondRecord>();
            for (int i = 0; i < bondCount; i++)
            {
                var bond = Marshal.PtrToStructure<BondRecord>(IntPtr.Add(bonds, i * bondSize));
                parent[Root((int)bond.AtomAIndex)] = Root((int)bond.AtomBIndex);
            }

            IntPtr states = ChemistryLib.chem_atoms_ptr(ctx);
            int stateSize = Marshal.SizeOf<AtomState>();
            var groups = new Dictionary<int, Dictionary<int, int>>();
            for (int i = 0; i < atomCount; i++)
            {
                int z = Marshal.PtrToStructure<AtomState>(IntPtr.Add(states, i * stateSize)).AtomicNumber;
                int root = Root(i);
                if (!groups.TryGetValue(root, out var counts)) groups[root] = counts = new Dictionary<int, int>();
                counts.TryGetValue(z, out int have);
                counts[z] = have + 1;
            }

            // Symbols are written in ingredient order, so "H, O" reads as H2O.
            foreach (var counts in groups.Values)
            {
                var formula = new StringBuilder();
                foreach (int z in order)
                {
                    if (!counts.TryGetValue(z, out int n)) continue;
                    formula.Append(SymbolOf(z));
                    if (n > 1) formula.Append(n);
                }
                string key = formula.ToString();
                products.TryGetValue(key, out int seen);
                products[key] = seen + 1;
            }
        }
    }
}
