package app.vrcam.phone.space

import android.view.Surface
import org.junit.Assert.assertEquals
import org.junit.Test
import kotlin.math.cos
import kotlin.math.sin

class GripTest {
    /** Where up is along the phone, in landscape with its top edge at the left, after turning it that much to the right. */
    private fun up(degrees: Double, back: Double = 0.0, size: Double = 1.0): V3 {
        val (a, b) = Math.toRadians(degrees) to Math.toRadians(back)
        return V3(-sin(a) * cos(b), cos(a) * cos(b), sin(b)) * size
    }

    @Test
    fun `standing up on a phone that stands nothing has to turn`() {
        val screen = Grip.screen(Surface.ROTATION_0, Axes.Tall)
        assertEquals(1, screen)
        // Its top edge is what was at the left.
        val held = Grip.held(up(90.0), 0)
        assertEquals(3, held)
        assertEquals(0, (held + screen) % 4)
        // The accelerometer says the same: standing, it pushes along the long side.
        assertEquals(3, Grip.held(Axes.Tall.force(floatArrayOf(0f, 9.8f, 0f)), 0))
        assertEquals(0, Grip.held(Axes.Tall.force(floatArrayOf(9.8f, 0f, 0f)), 3))
    }

    @Test
    fun `a screen that followed the phone would have nothing to turn either`() {
        // Android names the turn of what is drawn, that is the opposite of the one of the phone.
        for ((rotation, degrees) in listOf(Surface.ROTATION_90 to 0.0, Surface.ROTATION_0 to 90.0, Surface.ROTATION_270 to 180.0, Surface.ROTATION_180 to 270.0)) {
            assertEquals("$degrees", 0, (Grip.held(up(degrees), 1) + Grip.screen(rotation, Axes.Tall)) % 4)
        }
    }

    @Test
    fun `a small tilt and looking at the floor change nothing`() {
        assertEquals(3, Grip.held(up(45.0), 3))
        assertEquals(3, Grip.held(up(36.0), 3))
        assertEquals(0, Grip.held(up(30.0), 3))
        assertEquals("the other way", 0, Grip.held(up(330.0), 3))
        assertEquals(3, Grip.held(up(0.0, back = 75.0), 3))
        assertEquals("in m/s²", 3, Grip.held(up(0.0, back = 75.0, size = 9.8), 3))
        assertEquals(0, Grip.held(up(0.0, back = 40.0, size = 9.8), 3))
    }

    @Test
    fun `what is touched on the screen is the same point of the image`() {
        val standing = Grip.screen(Surface.ROTATION_0, Axes.Tall)
        // The top left corner of a phone that stands is the bottom left one of the image, that lies.
        assertEquals(0f to 1f, Grip.toImage(0f, 0f, standing))
        assertEquals(0f to 0f, Grip.toImage(1f, 0f, standing))
        assertEquals(1f to 1f, Grip.toImage(0f, 1f, standing))
        for (screen in 0..3) {
            val (x, y) = Grip.toImage(0.25f, 0.125f, screen)
            assertEquals("$screen", 0.25f to 0.125f, Grip.toScreen(x, y, screen))
        }
    }
}
