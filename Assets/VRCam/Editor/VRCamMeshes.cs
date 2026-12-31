// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.

using System.Collections.Generic;
using System.IO;
using UnityEditor;
using UnityEngine;

namespace VRCam.EditorTools
{
    // Meshes of the prop: the body (a phone, baked from its model), the touch
    // pen, the lamp of the self-timer, the screen and the processing quad.
    internal static class VRCamMeshes
    {
        // Pen colors: a 3 x 1 texture, and each part points to its own cell.
        public const int PaletteSize = 3;
        public const int ColPen = 0;
        public const int ColBand = 1;
        public const int ColTip = 2;

        public static readonly Color32[] Palette =
        {
            new Color32(34, 34, 37, 255),      // barrel
            new Color32(255, 140, 13, 255),    // band, the orange of the screen
            new Color32(222, 222, 226, 255),   // tip
        };

        sealed class Writer
        {
            readonly List<Vector3> vertices = new List<Vector3>();
            readonly List<Vector3> normals = new List<Vector3>();
            readonly List<Vector2> uvs = new List<Vector2>();
            readonly List<int> triangles = new List<int>();

            static Vector2 Swatch(int color)
            {
                return new Vector2((color + 0.5f) / PaletteSize, 0.5f);
            }

            int Add(Vector3 position, Vector3 normal, int color)
            {
                vertices.Add(position);
                normals.Add(normal.normalized);
                uvs.Add(Swatch(color));
                return vertices.Count - 1;
            }

            // Orders the triangle so that its visible face points toward `outward`.
            void Triangle(int a, int b, int c, Vector3 outward)
            {
                var facing = Vector3.Cross(vertices[b] - vertices[a], vertices[c] - vertices[a]);
                if (Vector3.Dot(facing, outward) < 0f)
                {
                    var swap = b;
                    b = c;
                    c = swap;
                }
                triangles.Add(a);
                triangles.Add(b);
                triangles.Add(c);
            }

            void Quad(Vector3 a, Vector3 b, Vector3 c, Vector3 d, Vector3 normal, int color)
            {
                int i = Add(a, normal, color);
                Add(b, normal, color);
                Add(c, normal, color);
                Add(d, normal, color);
                Triangle(i, i + 1, i + 2, normal);
                Triangle(i, i + 2, i + 3, normal);
            }

            public void Box(Vector3 center, Vector3 size, int color)
            {
                var half = size * 0.5f;
                for (int axis = 0; axis < 3; axis++)
                {
                    for (int sign = -1; sign <= 1; sign += 2)
                    {
                        var normal = Vector3.zero;
                        normal[axis] = sign;
                        var u = Vector3.zero;
                        var v = Vector3.zero;
                        u[(axis + 1) % 3] = half[(axis + 1) % 3];
                        v[(axis + 2) % 3] = half[(axis + 2) % 3];
                        var face = center + normal * half[axis];
                        Quad(face - u - v, face + u - v, face + u + v, face - u + v, normal, color);
                    }
                }
            }

            // Cylinder (or truncated cone) from `start` along `axis`.
            public void Cylinder(Vector3 start, Vector3 axis, float length, float radiusStart, float radiusEnd, int segments, int color, bool capStart, bool capEnd)
            {
                axis.Normalize();
                var side = Mathf.Abs(axis.y) > 0.9f ? Vector3.right : Vector3.up;
                var u = Vector3.Cross(axis, side).normalized;
                var v = Vector3.Cross(axis, u).normalized;
                var end = start + axis * length;
                int first = vertices.Count;
                for (int s = 0; s <= segments; s++)
                {
                    float angle = s * Mathf.PI * 2f / segments;
                    var radial = u * Mathf.Cos(angle) + v * Mathf.Sin(angle);
                    Add(start + radial * radiusStart, radial, color);
                    Add(end + radial * radiusEnd, radial, color);
                }
                for (int s = 0; s < segments; s++)
                {
                    int a = first + s * 2;
                    var outward = normals[a] + normals[a + 2];
                    Triangle(a, a + 1, a + 3, outward);
                    Triangle(a, a + 3, a + 2, outward);
                }
                if (capStart)
                {
                    Cap(start, -axis, u, v, radiusStart, segments, color);
                }
                if (capEnd)
                {
                    Cap(end, axis, u, v, radiusEnd, segments, color);
                }
            }

            void Cap(Vector3 center, Vector3 normal, Vector3 u, Vector3 v, float radius, int segments, int color)
            {
                int middle = Add(center, normal, color);
                for (int s = 0; s <= segments; s++)
                {
                    float angle = s * Mathf.PI * 2f / segments;
                    Add(center + (u * Mathf.Cos(angle) + v * Mathf.Sin(angle)) * radius, normal, color);
                }
                for (int s = 0; s < segments; s++)
                {
                    Triangle(middle, middle + 1 + s, middle + 2 + s, normal);
                }
            }

            public Mesh ToMesh(string name)
            {
                var mesh = new Mesh { name = name };
                mesh.SetVertices(vertices);
                mesh.SetNormals(normals);
                mesh.SetUVs(0, uvs);
                mesh.SetTriangles(triangles, 0);
                mesh.RecalculateBounds();
                mesh.RecalculateTangents();
                return mesh;
            }
        }

        // Body: the phone of Models/, with whatever place, turn and scale the
        // importer gave it already applied, so that the prefab needs no more than
        // a mesh. It is generated like the rest: changing the model and
        // rebuilding is enough.
        public static Mesh Body()
        {
            var model = AssetDatabase.LoadAssetAtPath<GameObject>(Spec.PhoneModel);
            if (model == null)
            {
                throw new FileNotFoundException("The model of the phone is missing.", Spec.PhoneModel);
            }
            var vertices = new List<Vector3>();
            var normals = new List<Vector3>();
            var tangents = new List<Vector4>();
            var uvs = new List<Vector2>();
            var triangles = new List<int>();
            foreach (var filter in model.GetComponentsInChildren<MeshFilter>(true))
            {
                var source = filter.sharedMesh;
                if (source == null)
                {
                    continue;
                }
                var matrix = filter.transform.localToWorldMatrix;
                var normalMatrix = matrix.inverse.transpose;
                bool mirrored = matrix.determinant < 0f;
                int first = vertices.Count;
                var positions = source.vertices;
                var sourceNormals = source.normals;
                var sourceTangents = source.tangents;
                var sourceUvs = source.uv;
                for (int i = 0; i < positions.Length; i++)
                {
                    vertices.Add(matrix.MultiplyPoint3x4(positions[i]));
                    normals.Add(i < sourceNormals.Length ? normalMatrix.MultiplyVector(sourceNormals[i]).normalized : Vector3.back);
                    uvs.Add(i < sourceUvs.Length ? sourceUvs[i] : Vector2.zero);
                    if (i < sourceTangents.Length)
                    {
                        Vector3 t = matrix.MultiplyVector(sourceTangents[i]).normalized;
                        tangents.Add(new Vector4(t.x, t.y, t.z, mirrored ? -sourceTangents[i].w : sourceTangents[i].w));
                    }
                }
                var indices = source.triangles;
                for (int i = 0; i < indices.Length; i += 3)
                {
                    triangles.Add(first + indices[i]);
                    triangles.Add(first + indices[mirrored ? i + 2 : i + 1]);
                    triangles.Add(first + indices[mirrored ? i + 1 : i + 2]);
                }
            }
            var mesh = new Mesh { name = "GEO-VRCam-Body" };
            mesh.SetVertices(vertices);
            mesh.SetNormals(normals);
            mesh.SetUVs(0, uvs);
            mesh.SetTriangles(triangles, 0);
            if (tangents.Count == vertices.Count)
            {
                mesh.SetTangents(tangents);
            }
            else
            {
                mesh.RecalculateTangents();
            }
            mesh.RecalculateBounds();
            CheckBody(mesh);
            return mesh;
        }

        // The rest of the prop is placed from VRCamSpec: the screen on the flat
        // front, the lens on the camera island. A model that does not fit those
        // numbers would leave them floating, so it is refused here.
        static void CheckBody(Mesh mesh)
        {
            var bounds = mesh.bounds;
            float back = Spec.BodySize.z * 0.5f;
            bool size = Mathf.Abs(bounds.size.x - Spec.BodySize.x) < 0.001f && Mathf.Abs(bounds.size.y - Spec.BodySize.y) < 0.001f;
            bool centred = Mathf.Abs(bounds.center.x) < 0.0005f && Mathf.Abs(bounds.center.y) < 0.0005f;
            bool front = Mathf.Abs(bounds.min.z + back) < 0.0005f;
            bool island = Mathf.Abs(bounds.max.z - (back + Spec.IslandHeight)) < 0.0008f;
            // What stands out of the back is the island, and the lens is its centre.
            bool any = false;
            var raised = new Bounds();
            foreach (var vertex in mesh.vertices)
            {
                if (vertex.z < back + 0.0005f)
                {
                    continue;
                }
                if (any)
                {
                    raised.Encapsulate(vertex);
                }
                else
                {
                    raised = new Bounds(vertex, Vector3.zero);
                    any = true;
                }
            }
            bool placed = any && Mathf.Abs(raised.center.x - Spec.LensAxis.x) < 0.004f && Mathf.Abs(raised.center.y - Spec.LensAxis.y) < 0.004f;
            if (!(size && centred && front && island && placed))
            {
                throw new InvalidDataException(
                    "The model of the phone does not match VRCamSpec: size " + (bounds.size * 1000f).ToString("0.0") + " mm, centre " + (bounds.center * 1000f).ToString("0.0") +
                    " mm, front at " + (bounds.min.z * 1000f).ToString("0.00") + " mm, back at " + (bounds.max.z * 1000f).ToString("0.00") +
                    " mm, island around " + (any ? (raised.center * 1000f).ToString("0.0") : "nothing") + " mm.");
            }
        }

        // Touch pen: along +Z, the way the finger points. The origin is the tip
        // of the finger; the pen covers it and reaches a little beyond.
        public static Mesh Stylus()
        {
            var w = new Writer();
            const int sides = 10;
            w.Cylinder(new Vector3(0f, 0f, -0.014f), Vector3.forward, 0.004f, 0.0052f, 0.0052f, sides, ColBand, true, true);
            w.Cylinder(new Vector3(0f, 0f, -0.010f), Vector3.forward, 0.032f, 0.0042f, 0.0042f, sides, ColPen, false, false);
            w.Cylinder(new Vector3(0f, 0f, 0.022f), Vector3.forward, 0.009f, 0.0042f, 0.0018f, sides, ColPen, false, false);
            w.Cylinder(new Vector3(0f, 0f, 0.031f), Vector3.forward, Spec.PenTip + Spec.StylusTip - 0.031f, 0.0018f, 0.0012f, sides, ColTip, false, true);
            return w.ToMesh("GEO-VRCam-Stylus");
        }

        // Lamp of the self-timer: a low disc on the back, toward +Z. The
        // origin is its centre on the surface of the body.
        // The lamp of the self-timer, from the middle of its base. It is
        // part of the mesh of the screen (see Lcd).
        static Mesh Lamp()
        {
            var w = new Writer();
            w.Cylinder(Vector3.zero, Vector3.forward, Spec.LampHeight, Spec.LampRadius, Spec.LampRadius * 0.8f, 12, ColBand, false, true);
            return w.ToMesh("GEO-VRCam-Lamp");
        }

        // Screen: faces -Z, with the (0, 0) corner at the bottom left for whoever looks at it.
        // What the vertices of the lamp carry as texture coordinate, outside
        // the screen: by it the shader of the screen knows them.
        public static readonly Vector2 LampUv = new Vector2(2f, 0f);

        // The screen and, on the back of the phone, the lamp of the
        // self-timer: one mesh and one material for the two. The shader of
        // the screen draws the lamp while the animator lights it, and nothing
        // of it the rest of the time.
        public static Mesh Lcd()
        {
            var half = Spec.LcdSize * 0.5f;
            var mesh = new Mesh { name = "GEO-VRCam-LCD" };
            var vertices = new List<Vector3>
            {
                new Vector3(-half.x, -half.y, 0f),
                new Vector3(-half.x, half.y, 0f),
                new Vector3(half.x, half.y, 0f),
                new Vector3(half.x, -half.y, 0f),
            };
            var normals = new List<Vector3> { Vector3.back, Vector3.back, Vector3.back, Vector3.back };
            var uvs = new List<Vector2> { new Vector2(0f, 0f), new Vector2(0f, 1f), new Vector2(1f, 1f), new Vector2(1f, 0f) };
            var triangles = new List<int> { 0, 1, 2, 0, 2, 3 };

            var lamp = Lamp();
            int first = vertices.Count;
            var place = Spec.LampCentre - Spec.LcdCenter;
            foreach (var vertex in lamp.vertices)
            {
                vertices.Add(vertex + place);
                uvs.Add(LampUv);
            }
            normals.AddRange(lamp.normals);
            foreach (int index in lamp.triangles)
            {
                triangles.Add(first + index);
            }
            Object.DestroyImmediate(lamp);

            mesh.SetVertices(vertices);
            mesh.SetNormals(normals);
            mesh.SetUVs(0, uvs);
            mesh.SetTriangles(triangles, 0);
            mesh.RecalculateBounds();
            return mesh;
        }

        // The phone: one mesh in two parts, each with its material. The
        // first is the body and the second the screen with the lamp, placed
        // where they go on the body. One object draws them both.
        public static Mesh Phone()
        {
            var body = Body();
            var screen = Lcd();
            var vertices = new List<Vector3>(body.vertices);
            var normals = new List<Vector3>(body.normals);
            var tangents = new List<Vector4>(body.tangents);
            var uvs = new List<Vector2>(body.uv);
            int first = vertices.Count;
            foreach (var vertex in screen.vertices)
            {
                vertices.Add(vertex + Spec.LcdCenter);
                // The screen makes its own light: it has no use for a tangent.
                tangents.Add(new Vector4(1f, 0f, 0f, 1f));
            }
            normals.AddRange(screen.normals);
            uvs.AddRange(screen.uv);
            var bodyTriangles = body.triangles;
            var screenTriangles = screen.triangles;
            for (int i = 0; i < screenTriangles.Length; i++)
            {
                screenTriangles[i] += first;
            }
            Object.DestroyImmediate(body);
            Object.DestroyImmediate(screen);

            var mesh = new Mesh { name = "GEO-VRCam-Body" };
            mesh.SetVertices(vertices);
            mesh.SetNormals(normals);
            mesh.SetTangents(tangents);
            mesh.SetUVs(0, uvs);
            mesh.subMeshCount = 2;
            mesh.SetTriangles(bodyTriangles, 0);
            mesh.SetTriangles(screenTriangles, Spec.LcdSlot);
            mesh.RecalculateBounds();
            return mesh;
        }

        // Processing quad. The shader ignores the positions and draws it
        // full screen; what matters are the UVs and the bounds.
        public static Mesh Pipeline()
        {
            const float half = 0.01f;
            var mesh = new Mesh { name = "GEO-VRCam-Pipeline" };
            mesh.SetVertices(new List<Vector3>
            {
                new Vector3(-half, -half, 0f),
                new Vector3(-half, half, 0f),
                new Vector3(half, half, 0f),
                new Vector3(half, -half, 0f),
            });
            mesh.SetUVs(0, new List<Vector2> { new Vector2(0f, 0f), new Vector2(0f, 1f), new Vector2(1f, 1f), new Vector2(1f, 0f) });
            mesh.SetTriangles(new[] { 0, 1, 2, 0, 2, 3 }, 0);
            mesh.bounds = new Bounds(Vector3.zero, Vector3.one * Spec.PipelineBounds);
            return mesh;
        }

        public static Texture2D PaletteTexture()
        {
            var texture = new Texture2D(PaletteSize, 1, TextureFormat.RGBA32, false);
            texture.SetPixels32(Palette);
            texture.Apply();
            return texture;
        }
    }
}
