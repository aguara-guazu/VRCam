package app.vrcam.phone

import org.junit.Assert.assertEquals
import org.junit.Test

class NotationTest {
    @Test
    fun `each list has the steps of the prop`() {
        assertEquals(listOf(54, 24, 33), listOf(Notation.shutters, Notation.apertures, Notation.isos).map { it.size - 1 })
        assertEquals(listOf("1/125", "f/2.8", "ISO 800"), listOf(Notation.shutter(36), "f/" + Notation.aperture(9), "ISO " + Notation.iso(12)))
    }

    @Test
    fun `the zoom goes and comes back`() {
        for (focal in listOf(16f, 24f, 50f, 135f, 200f)) assertEquals(focal, Notation.focal(Notation.zoom(focal)), 0.01f)
        // Two fingers twice as far apart.
        assertEquals(100f, Notation.focal(Notation.pinched(Notation.zoom(50f), 2f)), 0.01f)
        assertEquals(1f, Notation.pinched(Notation.zoom(150f), 2f))
    }

    @Test
    fun `stops and distances are written as on a camera`() {
        assertEquals(listOf("±0", "+0.3", "+0.7", "−1.0", "−2.3"), listOf(0f, 0.33f, 0.67f, -1f, -2.33f).map(Notation::stops))
        assertEquals(listOf("0.3 m", "2.5 m", "12 m", "∞", "∞"), listOf(0.3f, 2.5f, 12f, 400f, Float.NaN).map(Notation::distance))
        assertEquals(listOf(0.25f, 0.5f, Float.POSITIVE_INFINITY), listOf(0f, 0.5f, 1f).map(Notation::focused))
    }
}
