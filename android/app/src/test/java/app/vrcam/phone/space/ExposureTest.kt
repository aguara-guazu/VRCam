package app.vrcam.phone.space

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.sin

class ExposureTest {
    private val limits = Exposure.Limits(20_000, 200_000_000, 50, 3200)

    /** How light an image comes out in a room, as a camera does it. */
    private fun light(room: Double, e: Exposure) = 255 * (room * e.time * e.gain / 1.0e9).coerceIn(0.0, 1.0).pow(1 / 2.2)

    private fun settle(room: Double, e: Exposure): Double {
        var seen = light(room, e)
        // The images already on their way are still as before.
        val late = ArrayDeque(List(4) { seen })
        repeat(300) {
            late.addLast(light(room, e))
            seen = late.removeFirst()
            e.seen(seen)
        }
        return light(room, e)
    }

    @Test
    fun `in a room with light it takes little time`() {
        val e = Exposure(limits)
        // What a camera would choose at night with the lamps on.
        e.begin(33_000_000, 400)
        assertEquals(10_000_000, e.time)
        assertEquals(1320, e.gain)
        assertTrue(settle(0.08, e) in 70.0..140.0)
        assertTrue(e.time <= 10_000_000)
        assertFalse(e.short)
    }

    @Test
    fun `it finds the light from anywhere`() {
        for (room in listOf(0.03, 0.3, 3.0, 100.0)) {
            val e = Exposure(limits)
            e.begin(1_000_000, 100)
            val light = settle(room, e)
            assertTrue("room $room light $light", light in 60.0..150.0)
        }
    }

    @Test
    fun `in the dark it gives all it has and stays still`() {
        val e = Exposure(limits)
        e.begin(33_000_000, 3200)
        settle(1.0e-5, e)
        assertTrue(e.short)
        assertFalse(e.seen(3.0))
        assertEquals(20_000_000, e.time)
        assertEquals(3200, e.gain)
    }

    @Test
    fun `with lamps of sixty hertz it takes whole cycles`() {
        val e = Exposure(limits)
        e.flicker(true)
        e.begin(16_000_000, 200)
        assertEquals(8_333_333, e.time)
    }

    @Test
    fun `a fast turn trades exposure for gain before it smears`() {
        val e = Exposure(limits)
        e.begin(10_000_000, 400)
        assertTrue(e.moving(5.0, 500.0))
        assertEquals(2_000_000, e.time)
        assertEquals(2000, e.gain)
        // It only goes back once the turn is over for a while.
        repeat(5) { assertFalse(e.moving(0.0, 500.0)) }
        assertTrue(e.moving(0.0, 500.0))
        assertEquals(10_000_000, e.time)
        assertEquals(400, e.gain)
    }

    @Test
    fun `a shaking hand does not keep the camera changing`() {
        val e = Exposure(limits, 16_666_666)
        e.begin(10_000_000, 400)
        // Five turns a second, that stop at each end.
        val changes = (0 until 300).count { e.moving(8 * abs(sin(PI * 5 * it / 60)), 500.0) }
        assertTrue("$changes changes", changes <= 4)
        assertTrue(e.time <= 2_000_000)
    }

    @Test
    fun `after a turn it takes what the last images would bear`() {
        val e = Exposure(limits)
        e.begin(10_000_000, 400)
        assertTrue(e.moving(5.0, 500.0))
        // Slower, though not still.
        val spins = listOf(0.1, 2.5, 0.1, 0.1, 0.1, 0.1)
        assertEquals(listOf(false, false, false, false, false, true), spins.map { e.moving(it, 500.0) })
        assertEquals(4_000_000, e.time)
    }

    @Test
    fun `sixty frames a second cap every exposure to its frame`() {
        val e = Exposure(limits, 16_666_666)
        e.begin(100_000_000, 3200)
        settle(1.0e-5, e)
        assertTrue(e.time <= 16_666_666)
    }
}
