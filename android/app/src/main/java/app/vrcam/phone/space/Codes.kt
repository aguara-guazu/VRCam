package app.vrcam.phone.space

import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.hypot

/** An image of the camera, as the sensor reads it: brightness, one byte per pixel. */
class Gray(val width: Int, val height: Int, val data: ByteArray)

/** A code found in an image. */
class Code(
    val text: String,
    /**
     * x and y of the centers of the finder patterns (top left, top right,
     * bottom left) and of the alignment one, or NaN if it was not found.
     */
    val corners: FloatArray,
)

/** Finds and reads QR codes. */
object Codes {
    private val hints = mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE), DecodeHintType.TRY_HARDER to true)

    fun find(image: Gray): Code? {
        val source = PlanarYUVLuminanceSource(image.data, image.width, image.height, 0, 0, image.width, image.height, false)
        val result = try {
            QRCodeReader().decode(BinaryBitmap(HybridBinarizer(source)), hints)
        } catch (_: ReaderException) {
            return null
        }
        // ZXing's order: bottom left, top left, top right, alignment. The
        // corners are where the center of a pixel has a half: 0.5 is the first one.
        val points = result.resultPoints
        if (points.size < 3) return null
        val corners = FloatArray(8) { Float.NaN }
        listOf(1, 2, 0, 3).forEachIndexed { to, from ->
            points.getOrNull(from)?.let {
                corners[2 * to] = it.x
                corners[2 * to + 1] = it.y
            }
        }
        val code = Code(result.text, corners)
        sharpen(image, code, result.numBits)
        return code
    }

    /**
     * The library finds the patterns to about half a pixel. The middle of each
     * one is a dark square inside a white ring: where its weight lies says it
     * much better.
     */
    private fun sharpen(image: Gray, code: Code, bits: Int) {
        val c = code.corners
        val across = modules(code, bits) - 7
        if (across <= 0) return
        // One module along each side of the code, in pixels.
        val (rightX, rightY) = (c[2] - c[0]) / across to (c[3] - c[1]) / across
        val (downX, downY) = (c[4] - c[0]) / across to (c[5] - c[1]) / across
        if (hypot(rightX, rightY) < 2.0f || hypot(downX, downY) < 2.0f) return
        for (corner in 0 until 4) {
            // The dark square is 3 modules wide with a ring of 1; the one of
            // the alignment pattern, 1 module.
            val (dark, reach) = if (corner < 3) 1.5f to 2.4f else 0.5f to 1.4f
            var x = c[2 * corner]
            var y = c[2 * corner + 1]
            if (x.isNaN()) continue
            val (startX, startY) = x to y
            var good = true
            repeat(3) {
                val at = weigh(image, x, y, rightX, rightY, downX, downY, dark, reach)
                if (at == null) good = false else { x = at.first; y = at.second }
            }
            if (good && hypot(x - startX, y - startY) < hypot(rightX, rightY)) {
                c[2 * corner] = x
                c[2 * corner + 1] = y
            }
        }
    }

    /** The center of what is dark around a point, no farther than `reach` modules. */
    private fun weigh(
        image: Gray, x: Float, y: Float, rightX: Float, rightY: Float, downX: Float, downY: Float, dark: Float, reach: Float,
    ): Pair<Float, Float>? {
        fun light(u: Float, v: Float) = image.at(x + u * rightX + v * downX, y + u * rightY + v * downY)
        // How dark is dark here, and how light the ring around it.
        val black = light(0f, 0f) ?: return null
        val ring = (dark + reach) / 2 + 0.05f
        var white = 0f
        for ((u, v) in listOf(-1f to 0f, 1f to 0f, 0f to -1f, 0f to 1f)) white += (light(u * ring, v * ring) ?: return null) / 4
        if (white - black < 25f) return null
        var (sum, sumU, sumV) = Triple(0f, 0f, 0f)
        val steps = 24
        for (i in -steps..steps) for (j in -steps..steps) {
            val (u, v) = reach * i / steps to reach * j / steps
            // The next ring of the pattern is dark too: what is near it does not count.
            if (maxOf(abs(u), abs(v)) > ring) continue
            val weight = ((white - (light(u, v) ?: return null)) / (white - black)).coerceIn(0f, 1f)
            sum += weight
            sumU += weight * u
            sumV += weight * v
        }
        if (sum < 1f) return null
        val (u, v) = sumU / sum to sumV / sum
        return x + u * rightX + v * downX to y + u * rightY + v * downY
    }

    /** Brightness between pixels. */
    private fun Gray.at(x: Float, y: Float): Float? {
        val (px, py) = x - 0.5f to y - 0.5f
        val (left, top) = floor(px).toInt() to floor(py).toInt()
        if (left < 0 || top < 0 || left + 1 >= width || top + 1 >= height) return null
        val (fx, fy) = px - left to py - top
        fun p(dx: Int, dy: Int) = (data[(top + dy) * width + left + dx].toInt() and 0xFF).toFloat()
        return (p(0, 0) * (1 - fx) + p(1, 0) * fx) * (1 - fy) + (p(0, 1) * (1 - fx) + p(1, 1) * fx) * fy
    }

    /** Modules per side: the version comes from how much fits in it, with the lowest correction. */
    private fun modules(code: Code, bits: Int): Int {
        // Bytes of data of versions 1 to 10 at level L.
        val sizes = intArrayOf(19, 34, 55, 80, 108, 136, 156, 194, 232, 274)
        val needed = bits / 8
        val version = sizes.indexOfFirst { it >= needed } + 1
        return if (version <= 0) 0 else 17 + 4 * version
    }
}
