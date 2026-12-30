package app.vrcam.phone.video

import app.vrcam.phone.space.Marks
import app.vrcam.phone.space.V3
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

/**
 * What was scanned of the room, as triangles between the points whose place is
 * known. The phone does not measure the depth of each pixel: what it knows is
 * where those points are, and what is between three that are near is taken to be
 * flat. What is in view is put together again each time, as it is seen from there;
 * what is not stays as it was, to be there when the phone looks back.
 */
internal class Mesh {
    private class Corner(val id: Int, val x: Double, val y: Double, val away: Double)
    private class Face(val a: Int, val b: Int, val c: Int, val born: Float)

    private var faces = emptyList<Face>()

    /** The points it was made with the last time: they go on being used, so that it does not change under who looks. */
    private var used = emptySet<Int>()

    val size get() = faces.size

    fun clear() {
        faces = emptyList()
        used = emptySet()
    }

    /** Three corners of each triangle, with [EACH] numbers: where it is; the middle and how far it gets from there; which corner it is; since when; one of its own from 0 to 1. */
    fun take(marks: Marks, now: Float): FloatArray {
        val cloud = marks.cloud
        val names = IntArray(cloud.size, cloud::number)
        fun point(id: Int): V3? = names.binarySearch(id).takeIf { it >= 0 }?.let { V3(cloud.x(it).toDouble(), cloud.y(it).toDouble(), cloud.z(it).toDouble()) }

        val back = marks.camera.turn.inverse()
        fun corner(id: Int, at: V3): Corner? {
            val p = back.rotate(at - marks.camera.at)
            return if (p.z < NEAREST) null else Corner(id, p.x / p.z, -p.y / p.z, p.length)
        }
        val lens = marks.cloud.lens
        val seen = names.indices.filter(cloud::firm).mapNotNull { i -> corner(names[i], point(names[i])!!) }
            .filter { it.x * lens[0] + lens[2] in -BEYOND..1 + BEYOND && it.y * lens[1] + lens[3] in -BEYOND..1 + BEYOND }
        val corners = spread(seen)
        used = corners.mapTo(HashSet()) { it.id }

        // What is out of view, or only a part of it is in it, stays.
        val inside = seen.mapTo(HashSet()) { it.id }
        val (gone, left) = faces.partition { it.a in inside && it.b in inside && it.c in inside }
        val stay = left.filter { f -> flat(point(f.a) ?: return@filter false, point(f.b) ?: return@filter false, point(f.c) ?: return@filter false, FARTHEST) }
        fun drawn(from: List<Face>) = from.mapNotNull { f -> listOf(f.a, f.b, f.c).map { id -> point(id)?.let { corner(id, it) } ?: return@mapNotNull null } to f.born }
        val (old, edge) = drawn(gone) to drawn(stay.filter { it.a in inside || it.b in inside || it.c in inside })
        val born = gone.associate { Triple(it.a, it.b, it.c) to it.born }

        val made = triangles(DoubleArray(corners.size) { corners[it].x }, DoubleArray(corners.size) { corners[it].y }).mapNotNull { t ->
            val three = t.map(corners::get)
            val (a, b, c) = three.sortedBy { it.id }
            val away = three.sumOf { it.away } / 3
            if (thin(three) || !flat(point(a.id)!!, point(b.id)!!, point(c.id)!!, away)) return@mapNotNull null
            val (x, y) = three.sumOf { it.x } / 3 to three.sumOf { it.y } / 3
            if (edge.any { (f, _) -> within(x, y, f) }) return@mapNotNull null
            // One that takes the place of another is not new for who looks.
            val since = born[Triple(a.id, b.id, c.id)] ?: old.filter { (f, _) -> within(x, y, f) }.minOfOrNull { it.second }
            Face(a.id, b.id, c.id, since ?: (now + own(a.id xor b.id xor c.id) * 0.3f))
        }
        faces = (made + stay).take(MOST)

        val data = FloatArray(faces.size * 3 * EACH)
        var at = 0
        for (f in faces) {
            val three = listOf(point(f.a)!!, point(f.b)!!, point(f.c)!!)
            val middle = (three[0] + three[1] + three[2]) * (1.0 / 3)
            val reach = three.maxOf { (it - middle).length }
            for ((i, p) in three.withIndex()) {
                for (v in doubleArrayOf(p.x, p.y, p.z, middle.x, middle.y, middle.z, reach, i.toDouble())) data[at++] = v.toFloat()
                data[at++] = f.born
                data[at++] = own(f.a xor f.b xor f.c)
            }
        }
        return data
    }

    /** Some of the points, about as far from each other in the image; and none that is behind something. */
    private fun spread(seen: List<Corner>): List<Corner> {
        fun cell(v: Double) = floor(v / GAP).toInt()
        fun around(c: Corner) = (-1..1).flatMap { i -> (-1..1).map { j -> cell(c.x) + i to cell(c.y) + j } }
        val nearest = HashMap<Pair<Int, Int>, Double>()
        for (c in seen) nearest.merge(cell(c.x) to cell(c.y), c.away, ::minOf)
        val kept = HashMap<Pair<Int, Int>, MutableList<Corner>>()
        val (before, others) = seen.partition { it.id in used }
        for (c in before + others) {
            val cells = around(c)
            if (c.away > cells.minOf { nearest[it] ?: c.away } * 1.35 + 0.1) continue
            val gap = if (c.id in used) GAP * 0.5 else GAP
            if (cells.any { at -> kept[at].orEmpty().any { (it.x - c.x) * (it.x - c.x) + (it.y - c.y) * (it.y - c.y) < gap * gap } }) continue
            kept.getOrPut(cell(c.x) to cell(c.y), ::mutableListOf) += c
        }
        return kept.values.flatten().sortedBy { it.id }
    }

    internal companion object {
        const val EACH = 10

        /** Meters in front of the camera. */
        const val NEAREST = 0.15

        /** Between points, in parts of their distance: about four degrees. */
        const val GAP = 0.075
        const val FARTHEST = 6.0

        /** What is put together around the image, in parts of it: where the net meets what was there before is never seen. */
        const val BEYOND = 0.3
        const val MOST = 4000

        private fun own(number: Int) = ((number * -0x61c88647) ushr 8) / 16777216f

        /** Three points that far may be of the same thing: from one thing to another behind it there is more. */
        private fun flat(a: V3, b: V3, c: V3, away: Double): Boolean {
            val most = min(0.15 + 0.35 * away, 1.6)
            return max(max((a - b).length, (b - c).length), (c - a).length) < most
        }

        /** As a splinter: it says little, and it is ugly. */
        private fun thin(f: List<Corner>): Boolean {
            val twice = abs((f[1].x - f[0].x) * (f[2].y - f[0].y) - (f[1].y - f[0].y) * (f[2].x - f[0].x))
            val longest = f.indices.maxOf { i -> f[(i + 1) % 3].let { b -> (b.x - f[i].x) * (b.x - f[i].x) + (b.y - f[i].y) * (b.y - f[i].y) } }
            return twice < 0.16 * longest
        }

        private fun within(x: Double, y: Double, f: List<Corner>): Boolean {
            fun side(a: Corner, b: Corner) = (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
            val (p, q, r) = Triple(side(f[0], f[1]), side(f[1], f[2]), side(f[2], f[0]))
            return p >= 0 && q >= 0 && r >= 0 || p <= 0 && q <= 0 && r <= 0
        }

        /**
         * Delaunay's: with no point inside of the circle of any triangle, they are as
         * wide as they can be. From left to right, a circle that was left behind is
         * not looked at again.
         */
        fun triangles(x: DoubleArray, y: DoubleArray): List<IntArray> {
            val n = x.size
            if (n < 3) return emptyList()
            val wide = max(x.max() - x.min(), y.max() - y.min()).coerceAtLeast(1.0e-6)
            val (midX, midY) = (x.max() + x.min()) / 2 to (y.max() + y.min()) / 2
            // One around everything, and a hair of disorder: points in a row have no circle.
            val px = DoubleArray(n) { x[it] + wide * 1.0e-6 * own(it * 2 + 1) } + doubleArrayOf(midX - 400 * wide, midX, midX + 400 * wide)
            val py = DoubleArray(n) { y[it] + wide * 1.0e-6 * own(it * 2 + 2) } + doubleArrayOf(midY - 200 * wide, midY + 400 * wide, midY - 200 * wide)

            class Round(val a: Int, val b: Int, val c: Int) {
                val cx: Double
                val cy: Double
                val r: Double

                init {
                    val (bx, by) = px[b] - px[a] to py[b] - py[a]
                    val (dx, dy) = px[c] - px[a] to py[c] - py[a]
                    val twice = 2 * (bx * dy - by * dx)
                    val (bb, dd) = bx * bx + by * by to dx * dx + dy * dy
                    val (ux, uy) = if (abs(twice) < 1.0e-18) 1.0e9 to 1.0e9 else (dy * bb - by * dd) / twice to (bx * dd - dx * bb) / twice
                    cx = px[a] + ux
                    cy = py[a] + uy
                    r = ux * ux + uy * uy
                }
            }

            var open = mutableListOf(Round(n, n + 1, n + 2))
            val done = mutableListOf<Round>()
            for (i in (0 until n).sortedBy { px[it] }) {
                val next = mutableListOf<Round>()
                val edges = HashMap<Pair<Int, Int>, Int>()
                for (t in open) {
                    val (dx, dy) = px[i] - t.cx to py[i] - t.cy
                    when {
                        dx > 0 && dx * dx > t.r -> done += t
                        dx * dx + dy * dy > t.r -> next += t
                        else -> for ((a, b) in listOf(t.a to t.b, t.b to t.c, t.c to t.a)) edges.merge(min(a, b) to max(a, b), 1, Int::plus)
                    }
                }
                // Around the hole that it leaves, each side only once.
                for ((side, times) in edges) if (times == 1) next += Round(side.first, side.second, i)
                open = next
            }
            return (done + open).filter { it.a < n && it.b < n && it.c < n }.map { intArrayOf(it.a, it.b, it.c) }
        }
    }
}
