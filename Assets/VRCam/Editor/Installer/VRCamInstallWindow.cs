// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.

using System;
using System.Collections.Generic;
using System.Linq;
using UnityEditor;
using UnityEngine;

namespace VRCam.EditorTools
{
    // Tools > Nitro Cam > Install…: puts the camera on an avatar of the open scenes
    // and chooses the language of its menu in VRChat. The window itself is shown
    // in the chosen language.
    public sealed class VRCamInstallWindow : EditorWindow
    {
        const string LanguagePref = "VRCam.Install.Language";
        // Where VRCFury explains how to add it to a project.
        const string VrcFuryPage = "https://vrcfury.com/download";

        VRCamLanguage language;
        GameObject avatar;
        string result;
        MessageType resultType;

        [MenuItem("Tools/Nitro Cam/Install…", priority = 0)]
        public static void Open()
        {
            var window = GetWindow<VRCamInstallWindow>(true, "Nitro Cam");
            window.minSize = new Vector2(440f, 410f);
            window.Show();
        }

        void OnEnable()
        {
            language = StoredLanguage;
            VRCamUpdates.Changed += Repaint;
        }

        void OnDisable()
        {
            VRCamUpdates.Changed -= Repaint;
        }

        internal static VRCamLanguage StoredLanguage
        {
            get
            {
                int stored = EditorPrefs.GetInt(LanguagePref, (int)VRCamLanguages.FromSystem());
                return Enum.IsDefined(typeof(VRCamLanguage), stored) ? (VRCamLanguage)stored : VRCamLanguages.Default;
            }
        }

        void OnHierarchyChange()
        {
            Repaint();
        }

        string T(string english, string spanish, string japanese)
        {
            return VRCamLanguages.Pick(language, english, spanish, japanese);
        }

        // Two avatars can have the same name: the popup needs different texts.
        static string[] Names(List<GameObject> avatars)
        {
            var names = new string[avatars.Count];
            var seen = new Dictionary<string, int>();
            for (int i = 0; i < avatars.Count; i++)
            {
                // A slash would open a submenu in the popup.
                string name = avatars[i].name.Replace('/', '∕');
                int count;
                seen.TryGetValue(name, out count);
                seen[name] = count + 1;
                names[i] = count == 0 ? name : name + " (" + (count + 1) + ")";
            }
            return names;
        }

        void OnGUI()
        {
            var wrapped = new GUIStyle(EditorStyles.miniLabel) { wordWrap = true };
            DrawInstall(wrapped);
            VRCamUpdates.Draw(wrapped);
        }

        void DrawInstall(GUIStyle wrapped)
        {
            var title = new GUIStyle(EditorStyles.boldLabel) { fontSize = 14, wordWrap = true };

            EditorGUILayout.Space(8f);
            EditorGUILayout.LabelField(T("Install Nitro Cam on an avatar", "Instalar Nitro Cam en un avatar", "Nitro Camをアバターに導入"), title);
            EditorGUILayout.Space(8f);

            // ---- Language ----
            var names = VRCamLanguages.All.Select(VRCamLanguages.NativeName).ToArray();
            int index = Array.IndexOf(VRCamLanguages.All, language);
            EditorGUI.BeginChangeCheck();
            index = EditorGUILayout.Popup(T("Menu language", "Idioma del menú", "メニューの言語"), Mathf.Max(index, 0), names);
            if (EditorGUI.EndChangeCheck())
            {
                language = VRCamLanguages.All[index];
                EditorPrefs.SetInt(LanguagePref, (int)language);
                result = null;
            }
            EditorGUILayout.LabelField(
                T(
                    "The language of the camera's menu inside VRChat. It can be changed here at any time; upload the avatar again to see the change.",
                    "Es el idioma del menú de la cámara dentro de VRChat. Se puede cambiar aquí en cualquier momento; para ver el cambio hay que volver a subir el avatar.",
                    "VRChat内で表示されるカメラのメニューの言語です。ここでいつでも変更できます。変更を反映するには、アバターを再アップロードしてください。"),
                wrapped);
            EditorGUILayout.Space(8f);

            // ---- What the project needs ----
            if (!VRCamInstaller.HasVrcSdk)
            {
                EditorGUILayout.HelpBox(
                    T(
                        "This project does not have the VRChat SDK for avatars. Create or open an avatar project with the VRChat Creator Companion.",
                        "Este proyecto no tiene el SDK de VRChat para avatares. Cree o abra un proyecto de avatares con VRChat Creator Companion.",
                        "このプロジェクトにはVRChatのアバター用SDKがありません。VRChat Creator Companionでアバタープロジェクトを作成するか、開いてください。"),
                    MessageType.Error);
                return;
            }
            if (!VRCamInstaller.HasVrcFury)
            {
                EditorGUILayout.HelpBox(
                    T(
                        "Nitro Cam needs VRCFury, and this project does not have it. Add it to the project with the VRChat Creator Companion and open this window again.",
                        "Nitro Cam necesita VRCFury y este proyecto no lo tiene. Agréguelo al proyecto con VRChat Creator Companion y vuelva a abrir esta ventana.",
                        "Nitro CamにはVRCFuryが必要ですが、このプロジェクトには入っていません。VRChat Creator Companionでプロジェクトに追加してから、このウィンドウを開き直してください。"),
                    MessageType.Error);
                if (GUILayout.Button(T("How to install VRCFury (opens the browser)", "Cómo instalar VRCFury (abre el navegador)", "VRCFuryの導入方法（ブラウザーが開きます）")))
                {
                    Application.OpenURL(VrcFuryPage);
                }
                return;
            }
            if (VRCamInstaller.LoadPrefab() == null)
            {
                EditorGUILayout.HelpBox(
                    string.Format(
                        T(
                            "The Nitro Cam prefab was not found ({0}). Import the Nitro Cam package again.",
                            "No se encontró el prefab de Nitro Cam ({0}). Importe otra vez el paquete de Nitro Cam.",
                            "Nitro Camのプレハブが見つかりません（{0}）。Nitro Camのパッケージをもう一度インポートしてください。"),
                        VRCamInstaller.PrefabPath),
                    MessageType.Error);
                return;
            }

            // ---- Avatar ----
            var avatars = VRCamInstaller.Avatars();
            if (avatars.Count == 0)
            {
                EditorGUILayout.HelpBox(
                    T(
                        "There is no avatar in the open scenes. Open the scene of your avatar, or drag the avatar into the scene.",
                        "No hay ningún avatar en las escenas abiertas. Abra la escena de su avatar o arrastre el avatar a la escena.",
                        "開いているシーンにアバターがありません。アバターのシーンを開くか、アバターをシーンにドラッグしてください。"),
                    MessageType.Info);
                return;
            }
            int chosen = Mathf.Max(avatars.IndexOf(avatar), 0);
            EditorGUI.BeginChangeCheck();
            chosen = EditorGUILayout.Popup(T("Avatar", "Avatar", "アバター"), chosen, Names(avatars));
            if (EditorGUI.EndChangeCheck())
            {
                result = null;
            }
            avatar = avatars[chosen];

            // ---- State of that avatar ----
            var installed = VRCamInstaller.FindInstalled(avatar);
            var current = VRCamInstaller.Language(installed);
            string state;
            if (installed == null)
            {
                state = T("Nitro Cam is not on this avatar yet.", "Nitro Cam todavía no está en este avatar.", "このアバターにはまだNitro Camがありません。");
            }
            else if (current == null)
            {
                state = T(
                    "Nitro Cam is already on this avatar, but its menus were changed by hand. The button leaves only the chosen language.",
                    "Nitro Cam ya está en este avatar, pero sus menús se cambiaron a mano. El botón deja solo el idioma elegido.",
                    "このアバターにはすでにNitro Camがありますが、メニューが手動で変更されています。ボタンを押すと、選んだ言語だけが残ります。");
            }
            else
            {
                state = string.Format(
                    T("Nitro Cam is already on this avatar. Menu language: {0}.", "Nitro Cam ya está en este avatar. Idioma del menú: {0}.", "このアバターにはすでにNitro Camがあります。メニューの言語: {0}。"),
                    VRCamLanguages.NativeName(current.Value));
            }
            EditorGUILayout.Space(4f);
            EditorGUILayout.LabelField(state, wrapped);
            EditorGUILayout.Space(8f);

            if (Application.isPlaying)
            {
                EditorGUILayout.HelpBox(
                    T("Leave Play mode to install: what changes in Play mode is lost.", "Salga del modo de reproducción para instalar: lo que cambia en ese modo se pierde.", "導入するには再生モードを終了してください。再生モード中の変更は保存されません。"),
                    MessageType.Warning);
            }

            // ---- Button ----
            string label = installed == null
                ? T("Install", "Instalar", "導入する")
                : T("Change the menu language", "Cambiar el idioma del menú", "メニューの言語を変更");
            bool nothingToDo = installed != null && current == language;
            using (new EditorGUI.DisabledScope(Application.isPlaying || nothingToDo))
            {
                if (GUILayout.Button(label, GUILayout.Height(32f)))
                {
                    Run(installed == null);
                }
            }

            // ---- Back into the hands ----
            if (installed != null)
            {
                EditorGUILayout.Space(4f);
                using (new EditorGUI.DisabledScope(Application.isPlaying))
                {
                    if (GUILayout.Button(T("Place it in the hands again", "Volver a colocarla en las manos", "手の位置に置き直す")))
                    {
                        Replace(installed);
                    }
                }
                EditorGUILayout.LabelField(
                    T(
                        "Puts the phone back in each hand and the pen at the tip of each index finger, from the bones of the avatar. What was moved by hand is lost.",
                        "Vuelve a poner el teléfono en cada mano y el lápiz en la punta de cada índice, a partir de los huesos del avatar. Lo que se movió a mano se pierde.",
                        "アバターのボーンをもとに、スマートフォンを両手に、ペンを両手の人差し指の先に置き直します。手動で動かした位置は失われます。"),
                    wrapped);
            }

            if (!string.IsNullOrEmpty(result))
            {
                EditorGUILayout.Space(6f);
                EditorGUILayout.HelpBox(result, resultType);
            }
        }

        void Replace(GameObject prop)
        {
            try
            {
                int placed = VRCamInstaller.PlaceInHands(avatar, prop, true);
                if (placed == 0)
                {
                    result = T(
                        "It could not be placed: the avatar has no humanoid skeleton with hands.",
                        "No se pudo colocar: el avatar no tiene un esqueleto humanoide con manos.",
                        "置き直せませんでした。アバターに手のあるヒューマノイドのボーンがありません。");
                    resultType = MessageType.Warning;
                    return;
                }
                result = T(
                    "The phone and the pens are back in the hands. Check them in the scene.",
                    "El teléfono y los lápices volvieron a las manos. Compruébelos en la escena.",
                    "スマートフォンとペンを手の位置に置き直しました。シーンで確認してください。");
                resultType = MessageType.Info;
            }
            catch (Exception problem)
            {
                Debug.LogException(problem);
                result = string.Format(T("It could not be done: {0}", "No se pudo hacer: {0}", "実行できませんでした: {0}"), problem.Message);
                resultType = MessageType.Error;
            }
        }

        void Run(bool fresh)
        {
            try
            {
                var prop = VRCamInstaller.Install(avatar, language);
                string name = VRCamLanguages.NativeName(language);
                if (fresh)
                {
                    Selection.activeGameObject = prop;
                    EditorGUIUtility.PingObject(prop);
                    result = string.Format(
                        T(
                            "Nitro Cam was added to “{0}”. Menu language: {1}.\n\nThe phone was placed in each hand (Anchor-R, Anchor-L) and a touch pen at the tip of each index finger (Stylus-L, Stylus-R). What is shown in the scene marks where they will be; move those four objects if your avatar needs it.",
                            "Nitro Cam se agregó a «{0}». Idioma del menú: {1}.\n\nEl teléfono quedó en cada mano (Anchor-R, Anchor-L) y un lápiz táctil en la punta de cada índice (Stylus-L, Stylus-R). Lo que se ve en la escena marca dónde quedarán; mueva esos cuatro objetos si su avatar lo necesita.",
                            "「{0}」にNitro Camを追加しました。メニューの言語: {1}。\n\nスマートフォンを両手（Anchor-R、Anchor-L）に、タッチペンを両手の人差し指の先（Stylus-L、Stylus-R）に配置しました。シーンに表示されるものが位置の目安です。アバターに合わせて、この4つのオブジェクトを動かしてください。"),
                        avatar.name,
                        name);
                }
                else
                {
                    result = string.Format(
                        T(
                            "The menu of “{0}” is now in {1}. Upload the avatar again to see it in VRChat.",
                            "El menú de «{0}» ahora está en {1}. Vuelva a subir el avatar para verlo en VRChat.",
                            "「{0}」のメニューの言語を{1}に変更しました。VRChatで反映するには、アバターを再アップロードしてください。"),
                        avatar.name,
                        name);
                }
                resultType = MessageType.Info;
            }
            catch (Exception problem)
            {
                Debug.LogException(problem);
                result = string.Format(T("It could not be done: {0}", "No se pudo hacer: {0}", "実行できませんでした: {0}"), problem.Message);
                resultType = MessageType.Error;
            }
        }
    }
}
