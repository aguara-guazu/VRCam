package app.vrcam.phone.space

import app.vrcam.phone.link.Tracking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Random
import kotlin.math.PI
import kotlin.math.sin
import kotlin.math.sqrt

/** Someone who moves the phone around with their hands. */
private class Hand(private val fast: Double = 1.0) {
    fun pose(t: Double): Pose {
        fun wave(size: Double, pace: Double, start: Double) = size * sin(2 * PI * pace * fast * t + start)
        val at = V3(wave(0.25, 0.31, 0.0) + wave(0.04, 1.1, 1.0), 1.4 + wave(0.12, 0.43, 2.0), wave(0.2, 0.27, 0.7) + wave(0.03, 0.9, 0.2))
        val turn = Quat.of(V3(0.0, wave(0.6, 0.23, 0.4), 0.0)) * Quat.of(V3(wave(0.35, 0.37, 1.3), 0.0, 0.0)) * Quat.of(V3(0.0, 0.0, wave(0.3, 0.29, 0.0)))
        return Pose(at, turn.normalized())
    }

    fun turning(t: Double): V3 {
        val h = 1.0e-4
        return (pose(t - h).turn.inverse() * pose(t + h).turn).vector() * (1 / (2 * h))
    }

    fun force(t: Double): V3 {
        val h = 1.0e-3
        val push = (pose(t + h).at + pose(t - h).at - pose(t).at * 2.0) * (1 / (h * h))
        return pose(t).turn.inverse().rotate(push + V3.UP * 9.80665)
    }
}

private class Dice(seed: Long) {
    private val random = Random(seed)
    fun v(size: Double) = V3(random.nextGaussian() * size, random.nextGaussian() * size, random.nextGaussian() * size)
}

class FusionTest {
    private class Errors(val place: List<Double>, val turn: List<Double>) {
        fun typical(list: List<Double>) = sqrt(list.sumOf { it * it } / list.size)
    }

    /** The sensors at 200 per second and the camera at 30, which arrives late and dates its images with an error. */
    private fun play(fusion: Fusion, timing: Timing?, hand: Hand, seconds: Double, late: Double, delay: Double, judge: (Double) -> Boolean): Errors {
        val dice = Dice(5)
        val gyroBias = V3(0.02, -0.015, 0.01)
        val forceBias = V3(0.12, -0.08, 0.1)
        val place = mutableListOf<Double>()
        val turn = mutableListOf<Double>()
        var image = 0
        for (i in 0 until (seconds * 200).toInt()) {
            val t = 10 + i / 200.0
            val gyro = hand.turning(t) + gyroBias + dice.v(0.003)
            fusion.imu(t, gyro, hand.force(t) + forceBias + dice.v(0.04))
            timing?.imu(t, gyro)
            val taken = 10 + image / 30.0
            if (taken + late <= t) {
                image++
                val truth = hand.pose(taken)
                val seen = Pose(truth.at + dice.v(0.0004), (truth.turn * Quat.of(dice.v(0.0007))).normalized())
                timing?.seen(taken - delay, seen.turn)
                fusion.seen(taken - delay + (timing?.delay ?: 0.0), seen)
            }
            if (judge(t - 10)) {
                val now = fusion.now()!!
                assertEquals(Tracking.Full, now.tracking)
                place += (now.pose.at - hand.pose(t).at).length
                turn += now.pose.turn.angleTo(hand.pose(t).turn)
            }
        }
        return Errors(place, turn)
    }

    @Test
    fun `place and turn are those of now, although the camera is late`() {
        for (late in listOf(0.035, 0.07)) {
            val e = play(Fusion(), null, Hand(), 14.0, late, 0.0) { it > 5 }
            val mm = e.typical(e.place) * 1000
            val degrees = Math.toDegrees(e.typical(e.turn))
            println("late ${(late * 1000).toInt()} ms: %.2f mm (most %.2f), %.3f degrees (most %.3f)".format(mm, e.place.max() * 1000, degrees, Math.toDegrees(e.turn.max())))
            assertTrue("$mm mm", mm < 1.5 && e.place.max() < 0.005)
            assertTrue("$degrees degrees", degrees < 0.12 && e.turn.max() < Math.toRadians(0.5))
        }
    }

    @Test
    fun `delay of the camera is found while the phone turns`() {
        for (delay in listOf(-0.012, 0.0, 0.021)) {
            val timing = Timing()
            val e = play(Fusion(), timing, Hand(1.4), 14.0, 0.05, delay) { it > 9 }
            println("delay %.1f ms: found %.1f, sure %.2f, error %.3f rad/s, %.2f mm".format(delay * 1000, timing.delay * 1000, timing.sure, timing.error, e.typical(e.place) * 1000))
            assertEquals(delay, timing.delay, 0.0015)
            assertEquals(1.0, timing.sure, 0.0)
            assertTrue(e.typical(e.place) < 0.002)
        }
    }

    @Test
    fun `without the camera the phone still knows how it is turned`() {
        val fusion = Fusion()
        val hand = Hand()
        play(fusion, null, hand, 6.0, 0.05, 0.0) { false }
        val held = fusion.now()!!.pose.at
        // The hand goes on, and the camera is covered.
        for (i in 0 until 800) {
            val t = 16 + i / 200.0
            fusion.imu(t, hand.turning(t) + V3(0.02, -0.015, 0.01), hand.force(t))
        }
        val now = fusion.now()!!
        assertEquals(Tracking.Turning, now.tracking)
        val moved = (now.pose.at - held).length
        // A third of a second at the speed it had, and there it stays.
        assertTrue("$moved m", moved < 0.35)
        val off = Math.toDegrees(now.pose.turn.angleTo(hand.pose(20 - 1 / 200.0).turn))
        println("four seconds without the camera: %.2f degrees".format(off))
        assertTrue("$off degrees", off < 3.0)
        // It comes back: at once at its place.
        fusion.seen(19.95, hand.pose(19.95))
        assertEquals(Tracking.Full, fusion.now()!!.tracking)
        assertTrue((fusion.now()!!.pose.at - hand.pose(20.0).at).length < 0.05)
    }

    @Test
    fun `without a camera at all it starts upright`() {
        val fusion = Fusion()
        val tilted = Quat.of(V3(0.4, 0.0, 0.2))
        for (i in 0..400) fusion.imu(i / 200.0, V3.ZERO, tilted.inverse().rotate(V3.UP * 9.8))
        val now = fusion.now()!!
        assertEquals(Tracking.Turning, now.tracking)
        assertTrue((now.pose.turn.rotate(tilted.inverse().rotate(V3.UP)) - V3.UP).length < 1e-6)
    }

    @Test
    fun `what the gyroscope says at rest is learned on a table`() {
        val fusion = Fusion()
        val dice = Dice(2)
        val bias = V3(0.02, -0.03, 0.015)
        val up = Quat.of(V3(0.1, 0.0, 0.05)).inverse().rotate(V3.UP * 9.8)
        for (i in 0..500) fusion.imu(i / 200.0, bias + dice.v(0.002), up + dice.v(0.02))
        assertTrue((fusion.stillGyro - bias).length < 0.001)
        assertTrue(fusion.now()!!.turning.length < 0.02)
    }
}
