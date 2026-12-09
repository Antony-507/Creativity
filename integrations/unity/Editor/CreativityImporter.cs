// Creativity → Unity. Copia este archivo en Assets/Editor/ de tu proyecto.
// Menú «Creativity > Importar paquete…»: elige la carpeta que generó
// `creativity-cli connect run unity` (contiene creativity.json y un .glb).
// Unity necesita un importador glTF: glTFast (com.unity.cloud.gltfast) o UnityGLTF.
#if UNITY_EDITOR
using System.IO;
using UnityEditor;
using UnityEngine;

public static class CreativityImporter
{
    [System.Serializable]
    class Manifest
    {
        public int creativity;
        public string scene;
        public string file;
        public string units;
        public string[] models;
        public string[] lost;
    }

    [MenuItem("Creativity/Importar paquete…")]
    static void Import()
    {
        string dir = EditorUtility.OpenFolderPanel("Paquete de Creativity", "", "");
        if (string.IsNullOrEmpty(dir)) return;
        string manifestPath = Path.Combine(dir, "creativity.json");
        if (!File.Exists(manifestPath))
        {
            EditorUtility.DisplayDialog("Creativity", "La carpeta no tiene creativity.json.", "Aceptar");
            return;
        }
        Manifest m = JsonUtility.FromJson<Manifest>(File.ReadAllText(manifestPath));
        if (m == null || m.creativity != 1 || string.IsNullOrEmpty(m.file) || m.file.Contains("..") || Path.IsPathRooted(m.file))
        {
            EditorUtility.DisplayDialog("Creativity", "creativity.json no es válido o es de otra versión.", "Aceptar");
            return;
        }
        string safe = string.Join("_", m.scene.Split(Path.GetInvalidFileNameChars()));
        string target = "Assets/Creativity/" + safe;
        Directory.CreateDirectory(target);
        string asset = target + "/" + Path.GetFileName(m.file);
        File.Copy(Path.Combine(dir, m.file), asset, true);
        AssetDatabase.ImportAsset(asset, ImportAssetOptions.ForceUpdate);

        GameObject model = AssetDatabase.LoadAssetAtPath<GameObject>(asset);
        if (model == null)
        {
            EditorUtility.DisplayDialog("Creativity",
                "El .glb se copió en " + asset + ", pero Unity no sabe leerlo.\n\nInstala glTFast (com.unity.cloud.gltfast) desde el Package Manager y vuelve a importar.", "Aceptar");
            return;
        }
        // El paquete ya viene en metros (1 stud = 0,28 m): no hace falta escalar.
        GameObject instance = (GameObject)PrefabUtility.InstantiatePrefab(model);
        instance.name = m.scene;
        string prefab = target + "/" + safe + ".prefab";
        PrefabUtility.SaveAsPrefabAssetAndConnect(instance, prefab, InteractionMode.UserAction);
        Selection.activeObject = instance;
        string lost = m.lost == null || m.lost.Length == 0 ? "" : "\n\nNo viaja:\n· " + string.Join("\n· ", m.lost);
        Debug.Log("Creativity: «" + m.scene + "» importada en " + prefab + lost);
        EditorUtility.DisplayDialog("Creativity", "«" + m.scene + "» importada: " + (m.models == null ? 0 : m.models.Length) + " modelos.\nPrefab: " + prefab + lost, "Aceptar");
    }
}
#endif
