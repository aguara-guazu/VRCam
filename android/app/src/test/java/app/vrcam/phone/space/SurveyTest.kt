package app.vrcam.phone.space

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.PI

class SurveyTest {
    private fun looking(degrees: Double, at: V3 = V3(0.0, 0.0, 0.0)) =
        Pose(at, Quat.of(V3.UP * (degrees * PI / 180)))

    @Test
    fun `looking to both sides counts what was seen and not the way back`() {
        val survey = Survey()
        // It begins looking backward, where the angle jumps from one end to the other.
        for (a in 0..70) survey.seen(looking(180.0 + a))
        val half = survey.around
        for (a in 70 downTo 0) survey.seen(looking(180.0 + a))
        assertEquals(half, survey.around, 1e-9)
        for (a in 0..70) survey.seen(looking(180.0 - a))
        assertTrue("$half ${survey.around}", half in 0.45..0.55 && survey.around == 1.0)
        assertEquals(0.0, survey.moved, 0.0)
    }

    @Test
    fun `a step to a side is enough and looking at the floor does not count`() {
        val survey = Survey()
        for (i in 0..50) survey.seen(looking(0.0, V3(i * 0.01, 0.0, 0.0)))
        assertEquals(1.0, survey.moved, 0.0)
        val down = Quat.of(V3(PI / 2, 0.0, 0.0))
        for (a in 0..360) survey.seen(Pose(V3.ZERO, Quat.of(V3.UP * (a * PI / 180)) * down))
        assertEquals(0.0, survey.around, 1e-9)
        survey.reset()
        assertEquals(0.0, survey.moved, 0.0)
    }

    @Test
    fun `calibration needs smooth turns around every axis`() {
        val survey = Survey()
        var turn = Quat.IDENTITY
        survey.seen(Pose(V3.ZERO, turn))
        for (axis in listOf(V3(1.0, 0.0, 0.0), V3(0.0, 1.0, 0.0), V3(0.0, 0.0, 1.0))) {
            repeat(8) {
                turn = (turn * Quat.of(axis * 0.05)).normalized()
                survey.seen(Pose(V3.ZERO, turn))
            }
        }
        assertEquals(1.0, survey.excited, 1e-9)
        survey.reset()
        assertEquals(0.0, survey.excited, 0.0)
    }
}
