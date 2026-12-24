// ============================================================================
// NOTICE: Full documentation, design decisions, and fix history for this file
// live in docs/com.midmanstudio.alembic.md, section "Editor/AlembicMixtureTest.cs"
// ============================================================================
// A saved mixture test. Create one from Assets > Create > MidManStudio >
// Alembic > Mixture Test, then press Run Test in the Inspector.

using System.Collections.Generic;
using UnityEngine;
using MidManStudio.Alembic.Core;

namespace MidManStudio.Alembic.Editor
{
    [CreateAssetMenu(fileName = "MixtureTest", menuName = "MidManStudio/Alembic/Mixture Test", order = 1)]
    public sealed class AlembicMixtureTest : ScriptableObject
    {
        [Tooltip("Element symbol (H, O, Na) or a custom element's number, and how many atoms.")]
        public List<MixtureIngredient> Ingredients = new List<MixtureIngredient>
        {
            new MixtureIngredient("H", 20),
            new MixtureIngredient("O", 10),
        };

        public MixtureSettings Settings = new MixtureSettings();

        [HideInInspector] public string LastReport = "";
    }
}
