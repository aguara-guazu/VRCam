package app.vrcam.phone.space

import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Random
import kotlin.math.floor
import kotlin.math.hypot

class CodesTest {
    private val text = "vrcam://mark?i=BwcHBwcHBwc"

    /** The code as a camera sees it on a monitor, with its blur and its noise, and where its corners should be. */
    private fun photo(camera: Pose, side: Double, focal: Double): Pair<Gray, List<Pair<Double, Double>>> {
        val hints = mapOf(EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.L, EncodeHintType.MARGIN to 0, EncodeHintType.QR_VERSION to 2)
        val code = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 0, 0, hints)
        val n = code.width
        assertEquals(25, n)
        val module = side / n
        val (w, h) = 1280 to 720
        val back = camera.inverse()
        fun light(px: Double, py: Double): Double {
            // From the camera to the plane of the monitor, at Z = 0.
            val ray = camera.turn.rotate(V3((px - w / 2.0) / focal, (h / 2.0 - py) / focal, 1.0))
            val t = -camera.at.z / ray.z
            val hit = camera.at + ray * t
            val (mx, my) = floor((hit.x + side / 2) / module).toInt() to floor((side / 2 - hit.y) / module).toInt()
            val inside = mx in 0 until n && my in 0 until n
            return if (inside && code[mx, my]) 35.0 else if (mx in -4 until n + 4 && my in -4 until n + 4) 205.0 else 60.0
        }
        val random = Random(9)
        val data = ByteArray(w * h) { i ->
            val (x, y) = i % w to i / w
            var sum = 0.0
            for (a in 0..2) for (b in 0..2) sum += light(x + (a - 1) * 0.6 + 0.5, y + (b - 1) * 0.6 + 0.5)
            (sum / 9 + random.nextGaussian() * 3).toInt().coerceIn(0, 255).toByte()
        }
        val far = side / 2 - 3.5 * module
        val near = side / 2 - 6.5 * module
        val corners = listOf(V3(-far, far, 0.0), V3(far, far, 0.0), V3(-far, -far, 0.0), V3(near, -near, 0.0)).map {
            val p = back.apply(it)
            w / 2.0 + focal * p.x / p.z to h / 2.0 - focal * p.y / p.z
        }
        return Gray(w, h, data) to corners
    }

    @Test
    fun `corners of the mark are found to a fraction of a pixel`() {
        val views = listOf(
            Pose(V3(0.0, 0.0, -0.5), Quat.IDENTITY),
            Pose(V3(-0.22, 0.1, -0.45), Quat.of(V3(0.2, 0.42, 0.0))),
            Pose(V3(0.25, -0.12, -0.5), Quat.of(V3(-0.2, -0.45, 0.25))),
            Pose(V3(0.05, 0.2, -0.62), Quat.of(V3(0.3, -0.1, 0.0)) * Quat.of(V3(0.0, 0.0, 3.0))),
        )
        for ((i, camera) in views.withIndex()) {
            val (image, truth) = photo(camera, 0.15, 960.0)
            val started = System.nanoTime()
            val code = Codes.find(image)
            val ms = (System.nanoTime() - started) / 1e6
            assertNotNull("view $i", code)
            assertEquals(text, code!!.text)
            val off = truth.mapIndexed { c, (x, y) -> hypot(code.corners[2 * c] - x, code.corners[2 * c + 1] - y) }
            println("view $i: ${off.joinToString { "%.2f".format(it) }} px, %.0f ms".format(ms))
            assertTrue("view $i: $off", off.all { it.isNaN() || it < 0.5 } && off.take(3).none { it.isNaN() })
        }
    }

    @Test
    fun `an image without a code has nothing`() {
        val random = Random(1)
        assertNull(Codes.find(Gray(320, 240, ByteArray(320 * 240) { random.nextInt(256).toByte() })))
    }
}
