package app.vrcam.phone.space

import org.junit.Assert.assertTrue
import org.junit.Test

class AxesTest {
    @Test
    fun `the sensors and the pose turn the same way`() {
        val said = floatArrayOf(0.3f, -0.7f, 1.1f)
        val (x, y, z) = said.map { it.toDouble() }
        for (axes in Axes.entries) {
            // In Unity's space Z goes the other way: a direction changes there, and what turns, in the other two.
            val force = axes.toPhone.inverse().rotate(V3(x, y, -z))
            val turning = axes.toPhone.inverse().rotate(V3(-x, -y, z))
            assertTrue("$axes", (axes.force(said) - force).length < 1e-9 && (axes.turning(said) - turning).length < 1e-9)
        }
    }

    @Test
    fun `lying on its side a phone has the sky above`() {
        // Its top edge at the left: gravity pulls along the axis that goes to its right edge.
        val up = Axes.Tall.force(floatArrayOf(9.8f, 0f, 0f))
        assertTrue("$up", up.y > 9.7)
    }
}
