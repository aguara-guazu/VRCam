package app.vrcam.phone.space

import org.junit.Assert.assertEquals
import org.junit.Test

class PickTest {
    private fun pick(learning: Boolean, dim: Boolean, vararg known: Pair<String, Long>) = Tracker.pick("photos", "wide", learning, dim, known.toMap())

    @Test
    fun `a room is learned with the camera that sees the most, if there is light for it`() {
        assertEquals("wide", pick(learning = true, dim = false))
        assertEquals("wide", pick(learning = true, dim = false, "photos" to 5L))
        assertEquals("photos", pick(learning = true, dim = true, "wide" to 5L))
        assertEquals("wide", pick(learning = false, dim = false))
    }

    @Test
    fun `a room that is known goes on with the camera that knows it`() {
        assertEquals("photos", pick(learning = false, dim = false, "photos" to 5L))
        assertEquals("wide", pick(learning = false, dim = true, "wide" to 5L))
        assertEquals("wide", pick(learning = false, dim = false, "photos" to 5L, "wide" to 9L))
        assertEquals("photos", pick(learning = false, dim = true, "photos" to 5L, "wide" to 9L))
    }
}
