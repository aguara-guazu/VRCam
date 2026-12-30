package app.vrcam.phone.space

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LensTest {
    private fun chosen(sizes: List<Pair<Int, Int>>, slow: Set<Pair<Int, Int>> = emptySet()) = Lens.choose(sizes) { sizes[it] !in slow }?.let(sizes::get)

    @Test
    fun imagesShowTheWholeSensorAndAreNotLargerThanNeeded() {
        val usual = listOf(4000 to 3000, 4000 to 2252, 1920 to 1440, 1920 to 1080, 1440 to 1080, 1280 to 960, 1280 to 720, 960 to 720, 720 to 480, 640 to 480, 640 to 360, 320 to 240, 176 to 144)
        assertEquals(1280 to 960, chosen(usual))
        assertEquals("in any order", 1280 to 960, chosen(usual.reversed()))
        assertEquals("the next one that is enough", 1440 to 1080, chosen(usual - (1280 to 960)))
        // The large ones, not fast enough.
        assertEquals(640 to 480, chosen(usual, usual.filter { it.first > 1000 }.toSet()))
        assertEquals("none of that size", 960 to 720, chosen(listOf(4000 to 3000, 1920 to 1440, 960 to 720)))
    }

    @Test
    fun otherShapesAreBetterThanNothing() {
        assertEquals(1280 to 720, chosen(listOf(3840 to 2160, 1920 to 1080, 1280 to 720, 640 to 360)))
        // Almost of the shape of the sensor, for a size that has to be a multiple of 16.
        assertEquals(1296 to 976, chosen(listOf(1296 to 976, 1280 to 720)))
        assertNull(chosen(listOf(320 to 240, 176 to 144)))
        assertNull(chosen(emptyList()))
        assertNull(chosen(listOf(1280 to 960), setOf(1280 to 960)))
    }

    @Test
    fun nativeReductionIsAlwaysAWholeNumberOfHalves() {
        assertEquals(1, Lens.reduction(960))
        assertEquals(2, Lens.reduction(1280))
        assertEquals(2, Lens.reduction(1920))
        assertEquals(4, Lens.reduction(4000))
    }
}
