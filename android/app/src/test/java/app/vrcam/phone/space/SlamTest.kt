package app.vrcam.phone.space

import org.junit.Assert.assertEquals
import org.junit.Test
import kotlin.math.sqrt
import kotlin.random.Random

/** The space of the engine, right-handed with Z up, and the one of the app. */
class SlamTest {
    private val random = Random(7)

    /** Any turn, as the engine writes it, and what it does to something along the axes it turns. */
    private class Turn(val x: Double, val y: Double, val z: Double, val w: Double) {
        fun rotate(v: DoubleArray): DoubleArray {
            val (a, b, c) = v
            // t = 2 u × v; v + w t + u × t: in a right-handed space the formula is the same.
            val tx = 2 * (y * c - z * b)
            val ty = 2 * (z * a - x * c)
            val tz = 2 * (x * b - y * a)
            return doubleArrayOf(a + w * tx + y * tz - z * ty, b + w * ty + z * tx - x * tz, c + w * tz + x * ty - y * tx)
        }
    }

    private fun any(): Turn {
        val v = DoubleArray(4) { random.nextDouble(-1.0, 1.0) }
        val n = sqrt(v.sumOf { it * it })
        return Turn(v[0] / n, v[1] / n, v[2] / n, v[3] / n)
    }

    private fun same(a: V3, b: V3) = assertEquals("$a $b", 0.0, (a - b).length, 1.0e-6)

    /** What something along the axes of the phone is in the room has to be the same by both ways. */
    @Test
    fun `what the engine says of the phone is what the sensors say`() {
        for (axes in Axes.entries) repeat(20) {
            val turn = any()
            val v = FloatArray(3) { random.nextFloat() * 4 - 2 }
            val room = Slam.place(turn.rotate(DoubleArray(3) { v[it].toDouble() }), 0)
            val phone = Slam.turn(doubleArrayOf(9.0, turn.x, turn.y, turn.z, turn.w), 1, Slam.phone(axes))
            same(room, phone.rotate(axes.force(v)))
        }
    }

    /** The engine looks along Z, with X along the rows and Y down. */
    @Test
    fun `the camera looks where the engine says`() {
        repeat(20) {
            val turn = any()
            val camera = Slam.turn(doubleArrayOf(turn.x, turn.y, turn.z, turn.w), 0, Slam.CAMERA)
            same(Slam.place(turn.rotate(doubleArrayOf(0.0, 0.0, 1.0)), 0), camera.rotate(V3.FORWARD))
            same(Slam.place(turn.rotate(doubleArrayOf(1.0, 0.0, 0.0)), 0), camera.rotate(V3(1.0, 0.0, 0.0)))
            same(Slam.place(turn.rotate(doubleArrayOf(0.0, -1.0, 0.0)), 0), camera.rotate(V3.UP))
        }
    }

    /** Turning around an axis, the gyroscope says the same in both spaces. */
    @Test
    fun `a turn grows the way the gyroscope says`() {
        for (axes in Axes.entries) repeat(20) {
            val turn = any()
            val v = FloatArray(3) { random.nextFloat() * 2 - 1 }
            val dt = 1.0e-4
            val (x, y, z) = DoubleArray(3) { v[it] * dt / 2 }.toList()
            // turn * (1 + half of what it turns), as any quaternion.
            val next = Turn(
                turn.x + turn.w * x + turn.y * z - turn.z * y,
                turn.y + turn.w * y + turn.z * x - turn.x * z,
                turn.z + turn.w * z + turn.x * y - turn.y * x,
                turn.w - turn.x * x - turn.y * y - turn.z * z,
            )
            val before = Slam.turn(doubleArrayOf(turn.x, turn.y, turn.z, turn.w), 0, Slam.phone(axes))
            val after = Slam.turn(doubleArrayOf(next.x, next.y, next.z, next.w), 0, Slam.phone(axes))
            same(axes.turning(v), (before.inverse() * after).vector() * (1 / dt))
        }
    }
}
