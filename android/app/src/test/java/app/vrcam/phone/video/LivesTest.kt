package app.vrcam.phone.video

import app.vrcam.phone.space.Cloud
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LivesTest {
    /** Points with a number, whether they are firm, and a place. */
    private fun cloud(vararg points: Triple<Int, Boolean, Float>) = Cloud(
        points.flatMap { (number, firm, x) -> listOf(if (firm) number or Int.MIN_VALUE else number, x.toBits(), 2f.toBits(), 3f.toBits()) }.toIntArray(),
        FloatArray(Cloud.LENS),
    )

    private fun Lives.one(i: Int) = data.slice(i * Lives.EACH until (i + 1) * Lives.EACH)

    @Test
    fun `a point has the axes of the app`() {
        val cloud = cloud(Triple(5, true, 1f), Triple(8, false, -1f))
        assertEquals(listOf(1f, 3f, 2f), listOf(cloud.x(0), cloud.y(0), cloud.z(0)))
        assertEquals(listOf(5, 8), (0..1).map(cloud::number))
        assertEquals(listOf(true, false), (0..1).map(cloud::firm))
    }

    @Test
    fun `each point keeps since when it is there`() {
        val lives = Lives()
        lives.take(cloud(Triple(2, false, 0f), Triple(5, false, 0f), Triple(9, true, 0f)), 1f)
        val (a, b, c) = (0..2).map { lives.one(it) }
        assertEquals(Lives.NEVER, b[4])
        assertTrue(c[4] >= c[3])
        // One is gone, another one is new, and one moved a little and is fixed now.
        lives.take(cloud(Triple(5, true, 0.5f), Triple(9, true, 0f), Triple(11, false, 0f)), 4f)
        assertEquals(3, lives.size)
        assertEquals(b[3], lives.one(0)[3])
        assertEquals(0.5f, lives.one(0)[0])
        assertTrue(lives.one(0)[4] in 4f..4.5f)
        assertEquals(c, lives.one(1))
        assertTrue(lives.one(2)[3] >= 4f && a[3] < 2f)
    }

    @Test
    fun `what was fixed does not go back`() {
        val lives = Lives()
        lives.take(cloud(Triple(3, true, 0f)), 1f)
        val since = lives.one(0)[4]
        lives.take(cloud(Triple(3, false, 0f)), 2f)
        assertEquals(since, lives.one(0)[4])
        lives.clear()
        lives.take(cloud(Triple(3, false, 0f)), 3f)
        assertEquals(Lives.NEVER, lives.one(0)[4])
    }
}
