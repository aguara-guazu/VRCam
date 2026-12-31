// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.

using UnityEngine;

namespace VRCam.EditorTools
{
    // The languages of the camera's menu inside VRChat.
    public enum VRCamLanguage
    {
        English = 0,
        Spanish = 1,
        Japanese = 2,
    }

    // VRChat stores the text of an avatar's menu when the avatar is uploaded, so
    // the language is chosen in Unity. The prop carries one menu per language,
    // each in a child of its own, and only the chosen child reaches the avatar.
    public static class VRCamLanguages
    {
        public static readonly VRCamLanguage[] All = { VRCamLanguage.English, VRCamLanguage.Spanish, VRCamLanguage.Japanese };

        // The one the prefab is generated with, and the one of a prop that was
        // dragged onto an avatar without going through the installation window.
        public const VRCamLanguage Default = VRCamLanguage.English;

        // The same codes the companion app and its installer use.
        public static string Code(VRCamLanguage language)
        {
            switch (language)
            {
                case VRCamLanguage.Spanish: return "es";
                case VRCamLanguage.Japanese: return "ja";
                default: return "en";
            }
        }

        public static string NativeName(VRCamLanguage language)
        {
            switch (language)
            {
                case VRCamLanguage.Spanish: return "Español";
                case VRCamLanguage.Japanese: return "日本語";
                default: return "English";
            }
        }

        // Child of the prop that carries the menu in that language.
        public static string MenuObject(VRCamLanguage language)
        {
            return "Menu-" + Code(language).ToUpperInvariant();
        }

        // The language of the Unity editor's system, if it is one of the three.
        public static VRCamLanguage FromSystem()
        {
            switch (Application.systemLanguage)
            {
                case SystemLanguage.Spanish: return VRCamLanguage.Spanish;
                case SystemLanguage.Japanese: return VRCamLanguage.Japanese;
                default: return Default;
            }
        }

        public static string Pick(VRCamLanguage language, string english, string spanish, string japanese)
        {
            switch (language)
            {
                case VRCamLanguage.Spanish: return spanish;
                case VRCamLanguage.Japanese: return japanese;
                default: return english;
            }
        }

        // Leaves a menu child as chosen or as discarded. VRChat's tools and
        // VRCFury remove the objects tagged EditorOnly before building the
        // avatar, so a discarded menu never reaches it. Turning the object off
        // changes nothing in the avatar: it only shows the choice in the hierarchy.
        public static void Mark(GameObject holder, bool chosen)
        {
            holder.tag = chosen ? "Untagged" : "EditorOnly";
            holder.SetActive(chosen);
        }
    }
}
