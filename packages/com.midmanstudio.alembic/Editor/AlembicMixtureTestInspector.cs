// ============================================================================
// NOTICE: Full documentation, design decisions, and fix history for this file
// live in docs/com.midmanstudio.alembic.md, section
// "Editor/AlembicMixtureTestInspector.cs"
// ============================================================================
// Adds the Run Test button and the result box to a mixture test asset.

using System;
using UnityEditor;
using UnityEngine;
using MidManStudio.Alembic.Core;

namespace MidManStudio.Alembic.Editor
{
    [CustomEditor(typeof(AlembicMixtureTest))]
    public sealed class AlembicMixtureTestInspector : UnityEditor.Editor
    {
        public override void OnInspectorGUI()
        {
            DrawDefaultInspector();
            var test = (AlembicMixtureTest)target;

            EditorGUILayout.Space();
            if (GUILayout.Button("Run Test")) Run(test);

            if (!string.IsNullOrEmpty(test.LastReport))
                EditorGUILayout.HelpBox(test.LastReport, MessageType.None);
        }

        private static void Run(AlembicMixtureTest test)
        {
            try
            {
                var result = MixtureRunner.Run(
                    test.Ingredients,
                    test.Settings,
                    fraction => !EditorUtility.DisplayCancelableProgressBar("Mixture test", test.name, fraction));
                test.LastReport = result.Report();
                Debug.Log($"[MixtureTest] {test.name}\n{test.LastReport}", test);
            }
            catch (Exception ex) when (ex is ArgumentException || ex is InvalidOperationException)
            {
                test.LastReport = ex.Message;
                Debug.LogError($"[MixtureTest] {test.name}: {ex.Message}", test);
            }
            finally
            {
                EditorUtility.ClearProgressBar();
                EditorUtility.SetDirty(test);
            }
        }
    }
}
