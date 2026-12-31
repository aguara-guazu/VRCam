// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.

using System;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using UnityEditor;
using UnityEngine;
using UnityEngine.Networking;

namespace VRCam.EditorTools
{
    // New versions of the camera, from the releases of the repository on GitHub.
    // The repository also publishes the apps, with other tags: `prop-v1.2.3` is
    // a version of the camera. It looks once a day and says so in a dialog, once
    // per version; Tools > Nitro Cam > Install… shows it too. Nothing is imported
    // until the user accepts it, and Unity shows the list of files before.
    public static class VRCamUpdates
    {
        // The one thing to change for a new version of the camera.
        public const string Version = "0.4.1";

        const string Feed = "https://api.github.com/repos/aguara-guazu/NitroCam/releases?per_page=100";
        const string Tag = "prop-v";
        const string LookedPref = "VRCam.Updates.Looked";
        const string ToldPref = "VRCam.Updates.Told";
        // The generator only exists in the project where the camera is made:
        // importing a package there would write over what is being worked on.
        const string Generator = "Assets/VRCam/Editor/VRCamBuilder.cs";

        public enum State { Idle, Looking, Current, Found, Downloading, Failed }

        [Serializable]
        public sealed class Release
        {
            public string tag_name;
            public string html_url;
            public bool draft;
            public bool prerelease;
            public Asset[] assets;

            public string Number { get { return tag_name.Substring(Tag.Length); } }
        }

        [Serializable]
        public sealed class Asset
        {
            public string name;
            public string browser_download_url;
            public string digest;
        }

        [Serializable]
        sealed class Releases
        {
            public Release[] items;
        }

        public static State Now { get; private set; }
        public static Release New { get; private set; }
        public static string Problem { get; private set; }
        public static event Action Changed;

        static VRCamLanguage Language
        {
            get { return VRCamInstallWindow.StoredLanguage; }
        }

        static string T(string english, string spanish, string japanese)
        {
            return VRCamLanguages.Pick(Language, english, spanish, japanese);
        }

        [InitializeOnLoadMethod]
        static void OnLoad()
        {
            if (Application.isBatchMode || File.Exists(Generator)) return;
            EditorApplication.delayCall += () =>
            {
                long looked;
                long.TryParse(EditorPrefs.GetString(LookedPref, "0"), out looked);
                if (DateTime.UtcNow - new DateTime(Math.Max(looked, 0), DateTimeKind.Utc) < TimeSpan.FromDays(1)) return;
                Look(false);
            };
        }

        static void Set(State state, Release release = null, string problem = null)
        {
            Now = state;
            New = release;
            Problem = problem;
            if (Changed != null) Changed();
        }

        // `asked`: the user pressed the button, and looks at the answer in the window.
        public static void Look(bool asked)
        {
            if (Now == State.Looking || Now == State.Downloading) return;
            Set(State.Looking);
            var request = UnityWebRequest.Get(Feed);
            request.SetRequestHeader("Accept", "application/vnd.github+json");
            request.timeout = 30;
            request.SendWebRequest().completed += _ =>
            {
                using (request)
                {
                    if (request.result != UnityWebRequest.Result.Success)
                    {
                        Set(asked ? State.Failed : State.Idle, null, request.error);
                        return;
                    }
                    EditorPrefs.SetString(LookedPref, DateTime.UtcNow.Ticks.ToString());
                    Release found;
                    try
                    {
                        found = Newest(request.downloadHandler.text, Version);
                    }
                    catch (ArgumentException problem)
                    {
                        Set(asked ? State.Failed : State.Idle, null, problem.Message);
                        return;
                    }
                    Set(found != null ? State.Found : State.Current, found);
                    if (found != null && !asked) Tell(found);
                }
            };
        }

        static void Tell(Release release)
        {
            if (EditorPrefs.GetString(ToldPref, "") == release.Number) return;
            EditorPrefs.SetString(ToldPref, release.Number);
            int answer = EditorUtility.DisplayDialogComplex(
                "Nitro Cam " + release.Number,
                T(
                    "There is a new version of the Nitro Cam camera. This project has " + Version + ".\n\nAfter updating, upload the avatar again to use it in VRChat.",
                    "Hay una versión nueva de la cámara Nitro Cam. Este proyecto tiene la " + Version + ".\n\nDespués de actualizar, vuelva a subir el avatar para usarla en VRChat.",
                    "Nitro Camカメラの新しいバージョンがあります。このプロジェクトのバージョンは " + Version + " です。\n\n更新後、VRChatで使うにはアバターを再アップロードしてください。"),
                T("Update", "Actualizar", "更新する"),
                T("Later", "Más tarde", "後で"),
                T("What is new", "Qué hay de nuevo", "変更点を見る"));
            if (answer == 0) Import();
            if (answer == 2) Application.OpenURL(release.html_url);
        }

        static Version Parse(string text)
        {
            Version version;
            return text.Split('.').Length == 3 && System.Version.TryParse(text, out version) ? version : null;
        }

        static string FileOf(Release release)
        {
            return "VRCam-" + release.Number + ".unitypackage";
        }

        static Asset PackageOf(Release release)
        {
            // Without its checksum there is no way to know that it arrived whole.
            return (release.assets ?? new Asset[0]).FirstOrDefault(a => a.name == FileOf(release) && (a.digest ?? "").StartsWith("sha256:", StringComparison.Ordinal));
        }

        // The newest version of the camera in the list of releases, if it is newer than `current`.
        public static Release Newest(string feed, string current)
        {
            // JsonUtility does not read a list on its own.
            var all = JsonUtility.FromJson<Releases>("{\"items\":" + feed + "}").items ?? new Release[0];
            return all
                .Where(r => !r.draft && !r.prerelease && r.tag_name != null && r.tag_name.StartsWith(Tag, StringComparison.Ordinal))
                .Where(r => Parse(r.Number) != null && Parse(r.Number) > Parse(current) && PackageOf(r) != null)
                .OrderByDescending(r => Parse(r.Number))
                .FirstOrDefault();
        }

        public static void Import()
        {
            var release = New;
            if (release == null || Now == State.Downloading) return;
            var asset = PackageOf(release);
            string path = Path.GetFullPath(Path.Combine("Temp", FileOf(release)));
            Set(State.Downloading, release);
            var request = new UnityWebRequest(asset.browser_download_url, UnityWebRequest.kHttpVerbGET, new DownloadHandlerFile(path) { removeFileOnAbort = true }, null);
            request.SendWebRequest().completed += _ =>
            {
                using (request)
                {
                    if (request.result != UnityWebRequest.Result.Success)
                    {
                        Set(State.Failed, release, request.error);
                        return;
                    }
                }
                if (Sum(path) != asset.digest.Substring("sha256:".Length).ToLowerInvariant())
                {
                    File.Delete(path);
                    Set(State.Failed, release, T("the file did not arrive whole", "el archivo no llegó completo", "ファイルが正しくダウンロードされませんでした"));
                    return;
                }
                Set(State.Found, release);
                AssetDatabase.ImportPackage(path, true);
            };
        }

        static string Sum(string path)
        {
            using (var sha = SHA256.Create())
            using (var file = File.OpenRead(path))
            {
                return string.Concat(sha.ComputeHash(file).Select(b => b.ToString("x2")));
            }
        }

        // The last lines of the installation window.
        public static void Draw(GUIStyle small)
        {
            EditorGUILayout.Space(10f);
            using (new EditorGUILayout.HorizontalScope())
            {
                EditorGUILayout.LabelField(Text(), small);
                using (new EditorGUI.DisabledScope(Now == State.Looking || Now == State.Downloading || File.Exists(Generator)))
                {
                    if (New != null)
                    {
                        if (GUILayout.Button(T("Update", "Actualizar", "更新する"), GUILayout.Width(150f))) Import();
                    }
                    else if (GUILayout.Button(T("Check for updates", "Buscar actualizaciones", "更新を確認"), GUILayout.Width(150f)))
                    {
                        Look(true);
                    }
                }
            }
        }

        static string Text()
        {
            string version = "Nitro Cam " + Version + ". ";
            switch (Now)
            {
                case State.Looking: return version + T("Looking for updates…", "Buscando actualizaciones…", "更新を確認しています…");
                case State.Current: return version + T("It is the newest version.", "Es la versión más nueva.", "最新のバージョンです。");
                case State.Found: return version + string.Format(T("Version {0} is available.", "Está disponible la versión {0}.", "バージョン {0} を利用できます。"), New.Number);
                case State.Downloading: return version + string.Format(T("Downloading {0}…", "Descargando la {0}…", "{0} をダウンロード中…"), New.Number);
                case State.Failed: return version + string.Format(T("Could not update: {0}", "No se pudo actualizar: {0}", "更新できませんでした: {0}"), Problem);
                default: return version;
            }
        }
    }
}
