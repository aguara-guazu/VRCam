package app.vrcam.phone.space

import app.vrcam.phone.link.Tracking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin
import kotlin.math.sqrt

/** The camera without the shaking of the hand. */
class SteadyTest {
    private val steady = Steady()

    /** What the companion does with what it is told: it goes ahead. */
    private fun Motion.ahead(time: Double = 0.06) = Pose(pose.at + velocity * time, (pose.turn * Quat.of(turning * time)).normalized())

    private fun hand(time: Double, tracking: Tracking = Tracking.Full, pose: (Double) -> Pose): Motion {
        val h = 1.0e-4
        val (before, after) = pose(time - h) to pose(time + h)
        return Motion(time, pose(time), (after.at - before.at) * (1 / (2 * h)), (before.turn.inverse() * after.turn).vector() * (1 / (2 * h)), tracking)
    }

    private fun play(seconds: Double, from: Double = 0.0, pose: (Double) -> Pose) =
        (0..(seconds * 200).toInt()).map { i -> hand(from + i / 200.0, pose = pose).let { it to steady.follow(it) } }

    private fun Pose.yaw() = Math.toDegrees(turn.rotate(V3.FORWARD).x)

    /** Degrees and meters per second that it goes from one side to the other. */
    private fun shaking(path: List<Pose>) = path.zipWithNext { a, b -> V3(a.turn.angleTo(b.turn), (b.at - a.at).length, 0.0) * 200.0 }
        .let { list -> sqrt(list.sumOf { it.x * it.x } / list.size) to sqrt(list.sumOf { it.y * it.y } / list.size) }

    @Test
    fun `the hand trembles and the camera does not`() {
        // Someone who holds it still: a slow sway and a fast tremor.
        val still = { t: Double ->
            fun wave(size: Double, pace: Double) = size * sin(2 * PI * pace * t)
            Pose(V3(wave(0.004, 1.3) + wave(0.0006, 9.0), 1.4 + wave(0.0005, 8.0), 0.3), Quat.of(V3(wave(0.004, 8.3), wave(0.012, 1.1) + wave(0.005, 9.1), wave(0.003, 7.0))))
        }
        val path = play(6.0, pose = still).drop(200)
        val (turn, place) = shaking(path.map { it.first.ahead() })
        val (less, lessPlace) = shaking(path.map { it.second.ahead() })
        println("shaking: $turn rad/s and $place m/s, steadied $less and $lessPlace")
        assertTrue("$less of $turn", less < turn / 5)
        assertTrue("$lessPlace of $place", lessPlace < place / 3)
    }

    @Test
    fun `a pan takes it along and it stops with it`() {
        // 60 degrees a second for a second.
        val speed = 60.0
        fun angle(t: Double) = speed * (t - 0.5).coerceIn(0.0, 1.0)
        val path = play(3.0) { t -> Pose(V3(0.0, 1.4, 0.0), Quat.of(V3(0.0, Math.toRadians(angle(t)), 0.0))) }
        val turned = path.map { (hand, camera) -> hand.time to Math.toDegrees(camera.pose.turn.vector().y) }
        val behind = turned.maxOf { (t, a) -> angle(t) - a }
        assertTrue("$behind degrees behind", behind in 3.0..14.0)
        assertTrue("it went beyond", turned.maxOf { it.second } < speed + 0.5)
        // Without a leap: its speed changes little by little.
        val speeds = path.map { it.second.turning.y }.zipWithNext { a, b -> abs(b - a) * 200 }
        assertTrue("${speeds.max()} rad/s²", speeds.max() < 12)
        assertTrue("${turned.first { it.first >= 2.1 }}", abs(turned.first { it.first >= 2.1 }.second - speed) < 0.6)
    }

    @Test
    fun `it is where the phone is when it starts again`() {
        val away = Pose(V3(2.0, 1.0, -1.0), Quat.of(V3(0.0, 2.0, 0.0)))
        play(1.0) { Pose.IDENTITY }
        // The same moment again changes nothing.
        assertEquals(Pose.IDENTITY, steady.follow(hand(1.0) { away }).pose)
        // A pause, and another place from which it is measured.
        assertEquals(away, steady.follow(hand(1.5) { away }).pose)
        steady.forget()
        assertEquals(Pose.IDENTITY, steady.follow(hand(1.505) { Pose.IDENTITY }).pose)
        // It found out that it was somewhere else: the turn still goes smoothly.
        val now = steady.follow(hand(1.51) { away })
        assertEquals(away.at, now.pose.at)
        assertTrue(now.pose.turn.angleTo(Quat.IDENTITY) < 0.3)
        // Without the place, only the turn is followed.
        val blind = steady.follow(hand(1.515, Tracking.Turning) { Pose(V3.ZERO, away.turn) })
        assertEquals(V3.ZERO, blind.pose.at)
        assertEquals(Tracking.Turning, blind.tracking)
    }

    @Test
    fun `it does the same however often the sensors speak`() {
        val move = { t: Double -> Pose(V3(0.3 * sin(t * 2), 1.4, 0.0), Quat.of(V3(0.0, 0.5 * sin(t * 1.7), 0.0))) }
        val ends = listOf(100, 200, 280).map { rate ->
            val steady = Steady()
            (0..3 * rate).map { steady.follow(hand(it / rate.toDouble(), pose = move)) }.last().pose
        }
        for (end in ends) {
            assertTrue("${end.yaw()} ${ends[1].yaw()}", abs(end.yaw() - ends[1].yaw()) < 0.6)
            assertTrue((end.at - ends[1].at).length < 0.005)
        }
    }
}
