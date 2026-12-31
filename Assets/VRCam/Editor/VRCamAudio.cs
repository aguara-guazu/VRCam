// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.

using System;
using System.IO;
using UnityEngine;

namespace VRCam.EditorTools
{
    // Sounds of the prop, synthesized: this way the package does not depend on other people's recordings.
    internal static class VRCamAudio
    {
        const int Rate = 44100;

        // Focus confirmation: two short tones.
        public static byte[] Beep()
        {
            var samples = new float[Seconds(0.17f)];
            Tone(samples, 0.000f, 0.055f, 3900f, 0.30f);
            Tone(samples, 0.100f, 0.055f, 3900f, 0.30f);
            return Wav(samples);
        }

        // Shutter: opening and closing, with the low thump of the mirror.
        public static byte[] Shutter()
        {
            var samples = new float[Seconds(Spec.FullTime - 0.01f)];
            var random = new System.Random(4321);
            Burst(samples, random, 0.000f, 0.0045f, 0.75f);
            Thump(samples, 0.000f, 170f, 0.018f, 0.55f);
            Burst(samples, random, 0.052f, 0.0060f, 0.60f);
            Thump(samples, 0.052f, 120f, 0.022f, 0.45f);
            LowPass(samples, 0.55f);
            return Wav(samples);
        }

        // Self-timer: one short, dry tick. Shorter than the time its object
        // stays on (Spec.LampOn).
        public static byte[] Tick()
        {
            var samples = new float[Seconds(Spec.LampOn * 0.5f)];
            Tone(samples, 0.000f, Spec.LampOn * 0.4f, 2400f, 0.32f);
            return Wav(samples);
        }

        static int Seconds(float seconds)
        {
            return Mathf.CeilToInt(seconds * Rate);
        }

        static void Tone(float[] samples, float start, float length, float hertz, float level)
        {
            int from = Seconds(start);
            int count = Seconds(length);
            for (int i = 0; i < count && from + i < samples.Length; i++)
            {
                float t = i / (float)Rate;
                // Smooth fade-in and fade-out so that it does not click.
                float envelope = Mathf.Clamp01(t / 0.004f) * Mathf.Clamp01((length - t) / 0.008f);
                samples[from + i] += Mathf.Sin(2f * Mathf.PI * hertz * t) * envelope * level;
            }
        }

        static void Burst(float[] samples, System.Random random, float start, float decay, float level)
        {
            int from = Seconds(start);
            for (int i = 0; from + i < samples.Length; i++)
            {
                float t = i / (float)Rate;
                float envelope = Mathf.Exp(-t / decay);
                if (envelope < 0.001f)
                {
                    break;
                }
                samples[from + i] += ((float)random.NextDouble() * 2f - 1f) * envelope * level;
            }
        }

        static void Thump(float[] samples, float start, float hertz, float decay, float level)
        {
            int from = Seconds(start);
            for (int i = 0; from + i < samples.Length; i++)
            {
                float t = i / (float)Rate;
                float envelope = Mathf.Exp(-t / decay);
                if (envelope < 0.001f)
                {
                    break;
                }
                samples[from + i] += Mathf.Sin(2f * Mathf.PI * hertz * t) * envelope * level;
            }
        }

        static void LowPass(float[] samples, float amount)
        {
            float previous = 0f;
            for (int i = 0; i < samples.Length; i++)
            {
                previous = Mathf.Lerp(samples[i], previous, amount);
                samples[i] = previous;
            }
        }

        // 16-bit PCM WAV, mono.
        static byte[] Wav(float[] samples)
        {
            // The last milliseconds fade to zero so that the cut is not heard.
            int fade = Math.Min(Seconds(0.003f), samples.Length);
            for (int i = 0; i < fade; i++)
            {
                samples[samples.Length - 1 - i] *= i / (float)fade;
            }
            using (var stream = new MemoryStream())
            using (var writer = new BinaryWriter(stream))
            {
                int dataBytes = samples.Length * 2;
                writer.Write(new[] { 'R', 'I', 'F', 'F' });
                writer.Write(36 + dataBytes);
                writer.Write(new[] { 'W', 'A', 'V', 'E' });
                writer.Write(new[] { 'f', 'm', 't', ' ' });
                writer.Write(16);
                writer.Write((short)1);
                writer.Write((short)1);
                writer.Write(Rate);
                writer.Write(Rate * 2);
                writer.Write((short)2);
                writer.Write((short)16);
                writer.Write(new[] { 'd', 'a', 't', 'a' });
                writer.Write(dataBytes);
                foreach (var sample in samples)
                {
                    writer.Write((short)Mathf.RoundToInt(Mathf.Clamp(sample, -1f, 1f) * 32767f));
                }
                writer.Flush();
                return stream.ToArray();
            }
        }
    }
}
