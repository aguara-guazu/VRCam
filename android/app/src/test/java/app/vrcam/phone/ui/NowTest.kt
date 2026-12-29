package app.vrcam.phone.ui

import app.vrcam.phone.Live
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NowTest {
    /** 1/500 s, f/8, ISO 400, +1 EV, 85 mm, focused at 2 m, in aperture priority. */
    private val live = Live.of(
        JSONObject("""{"shutter":42,"aperture":18,"iso":9,"focal":85,"focus":2,"bias":1,"mode":1,"af":0,"auto_iso":true,"selfie":true}"""),
    )

    @Test
    fun `what the game did not say is what the camera shows`() {
        val now = Now(emptyMap(), live)
        val shown = Knob.entries.filter { it != Knob.Light }.map { now.text(it) }
        assertEquals(listOf("A", "1/500", "f/8.0", "ISO 400", "+1.0", "85 mm", "2.0 m"), shown)
        assertTrue(now.auto(Knob.Iso) && now.flag("Selfie") && !now.flag("Peaking"))
    }

    @Test
    fun `what somebody chose is shown at once and what the camera decides is not touched`() {
        // The camera still says the ones of before.
        val now = Now(mapOf("Aperture" to 1.0, "Shutter" to 0.0, "AutoISO" to false, "ISO" to 0.0, "Zoom" to 0.0), live)
        assertEquals(listOf("f/22", "1/500", "ISO 50", "16 mm"), listOf(Knob.Aperture, Knob.Shutter, Knob.Iso, Knob.Zoom).map { now.text(it) })
    }

    @Test
    fun `there is something to show before anything is known`() {
        val now = Now(emptyMap(), null)
        assertEquals(listOf("A", "1/125", "f/4.0", "ISO 100", "±0", "50 mm"), Knob.entries.take(6).map { now.text(it) })
    }

    @Test
    fun `leaving something to the camera changes the mode`() {
        fun modes(mode: Int) = Now(mapOf("Mode" to mode), live).let { now ->
            listOf(Knob.Shutter, Knob.Aperture).flatMap { listOf(now.modeWith(it, true), now.modeWith(it, false)) }
        }
        // P, A, S and M.
        assertEquals(listOf(0, 2, 0, 1), modes(0))
        assertEquals(listOf(1, 3, 0, 1), modes(1))
        assertEquals(listOf(0, 2, 2, 3), modes(2))
        assertEquals(listOf(1, 3, 2, 3), modes(3))
    }

    @Test
    fun `by hand it says how far the light is`() {
        val dark = live.copy(meter = -2f)
        assertTrue(Now(mapOf("Mode" to 3, "AutoISO" to false), dark).run { metered && wrong && text(Knob.Bias) == "−2.0" })
        assertFalse(Now(mapOf("Mode" to 3, "AutoISO" to true), dark).metered)
    }
}
