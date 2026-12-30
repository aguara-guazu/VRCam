package app.vrcam.phone.video

import app.vrcam.phone.space.Cloud
import app.vrcam.phone.space.Marks
import app.vrcam.phone.space.Pose
import app.vrcam.phone.space.Quat
import app.vrcam.phone.space.RoomTracker.Learning
import app.vrcam.phone.space.V3
import kotlin.math.abs
import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MeshTest {
    /** An image of 640 by 480 that sees some 66 degrees. */
    private val lens = FloatArray(Cloud.LENS).also { floatArrayOf(0.77f, 1.03f, 0.5f, 0.5f, 0f, 0f, 0f, 0f, 1f).copyInto(it) }

    private fun marks(points: List<V3>, from: Pose = Pose(V3.ZERO, Quat.IDENTITY), firm: Boolean = true) = Marks(
        Cloud(points.flatMapIndexed { i, p -> listOf(if (firm) i or Int.MIN_VALUE else i, p.x.toFloat().toBits(), p.z.toFloat().toBits(), p.y.toFloat().toBits()) }.toIntArray(), lens),
        from, Learning.Going,
    )

    private fun FloatArray.faces() = toList().chunked(3 * Mesh.EACH).map { f -> f.chunked(Mesh.EACH).map { V3(it[0].toDouble(), it[1].toDouble(), it[2].toDouble()) } }
    private fun List<V3>.area() = (this[1] - this[0]).let { a -> (this[2] - this[0]).let { b -> abs(a.x * b.y - a.y * b.x) / 2 } }

    /** A wall of 3 by 2 meters, two away. */
    private fun wall(random: Random, count: Int = 300, away: Double = 2.0, half: Double = 1.5) = List(count) { V3(random.nextDouble(-half, half), random.nextDouble(-1.0, 1.0), away) }

    @Test
    fun `the triangles cover everything once and have no point inside of their circles`() {
        val random = Random(4)
        val (x, y) = DoubleArray(200) { random.nextDouble() } to DoubleArray(200) { random.nextDouble() }
        for ((a, b) in listOf(0.0 to 0.0, 1.0 to 0.0, 0.0 to 1.0, 1.0 to 1.0).withIndex().map { it }) {
            x[a] = b.first
            y[a] = b.second
        }
        val found = Mesh.triangles(x, y)
        fun point(i: Int) = V3(x[i], y[i], 0.0)
        assertEquals(1.0, found.sumOf { t -> t.map(::point).area() }, 0.002)
        for (t in found) {
            val (a, b, c) = t.map(::point)
            val twice = 2 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x))
            val (p, q) = (b - a) to (c - a)
            val at = V3((q.y * (p.x * p.x + p.y * p.y) - p.y * (q.x * q.x + q.y * q.y)) / twice, (p.x * (q.x * q.x + q.y * q.y) - q.x * (p.x * p.x + p.y * p.y)) / twice, 0.0)
            val inside = x.indices.count { it !in t && (point(it) - a - at).length < at.length * (1 - 1e-4) }
            assertEquals(0, inside)
        }
    }

    @Test
    fun `points in a row and few points make no trouble`() {
        assertEquals(0, Mesh.triangles(doubleArrayOf(0.0, 1.0), doubleArrayOf(0.0, 1.0)).size)
        val row = DoubleArray(20) { it.toDouble() }
        assertTrue(Mesh.triangles(row, DoubleArray(20)).size < 40)
        val same = Mesh.triangles(DoubleArray(6) { 1.0 }, DoubleArray(6) { 2.0 })
        assertTrue(same.size < 12)
    }

    @Test
    fun `a wall is covered, and only with what is known well`() {
        val points = wall(Random(1))
        val area = Mesh().take(marks(points), 1f).faces().sumOf { it.area() }
        // All of it, but for its edges: what is a little out of the image counts too.
        assertTrue("$area", area in 4.8..6.0)
        assertEquals(0, Mesh().take(marks(points, firm = false), 1f).size)
    }

    @Test
    fun `nothing goes from one thing to another that is behind it`() {
        val random = Random(2)
        val near = List(60) { V3(random.nextDouble(-0.3, 0.3), random.nextDouble(-0.3, 0.3), 1.0) }
        val faces = Mesh().take(marks(near + wall(random, 400, 3.0)), 1f).faces()
        val across = faces.count { f -> f.maxOf { it.z } - f.minOf { it.z } > 1 }
        assertEquals(0, across)
        assertTrue(faces.any { it[0].z < 2 } && faces.any { it[0].z > 2 })
        // Nor is the wall drawn through what hides it.
        assertEquals(0, faces.count { f -> f[0].z > 2 && f.all { abs(it.x) < 0.75 && abs(it.y) < 0.75 } })
    }

    @Test
    fun `what was scanned stays, and what stays is not new`() {
        val mesh = Mesh()
        val points = wall(Random(3), 600, half = 3.0)
        fun born(data: FloatArray) = data.toList().chunked(Mesh.EACH).map { it[8] }
        val first = mesh.take(marks(points), 1f)
        val again = mesh.take(marks(points), 5f)
        assertEquals(first.size, again.size)
        assertTrue(born(again).all { it < 2f })
        // Looking the other way there is nothing to put together, and nothing is lost.
        val turned = Pose(V3.ZERO, Quat(0.0, 1.0, 0.0, 0.0))
        assertEquals(first.size, mesh.take(marks(points, turned), 9f).size)
        // A step to a side shows more of it: only that is new, and some of what was at the edge.
        val more = mesh.take(marks(points, Pose(V3(1.2, 0.0, 0.0), Quat.IDENTITY)), 20f)
        val new = more.toList().chunked(3 * Mesh.EACH).filter { it[8] > 10f }
        assertTrue("${new.map { it[3] to it[4] }}", new.count { it[3] > 2f } > 5 && new.all { it[3] > 1.6f || abs(it[4]) > 0.75f })
        // Another map has nothing to do with this one.
        assertTrue(mesh.take(marks(wall(Random(9), 200, 4.0)), 30f).faces().all { f -> f.all { it.z > 3.9 } })
    }
}
