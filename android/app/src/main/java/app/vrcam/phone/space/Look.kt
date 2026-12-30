package app.vrcam.phone.space

import android.media.Image
import java.nio.ByteBuffer

/** An image of the camera of the phone. */
class Look(
    val gray: Gray,
    /** The two of the color, at half the size. */
    val blue: ByteArray,
    val red: ByteArray,
    /** Quarters of a turn to the right it needs to be seen upright with the phone in landscape. */
    val quarters: Int,
    /** Where it was taken from, if that is known. */
    val from: From?,
    /** What is known of the room, if it is known where in it this was taken. */
    val marks: Marks? = null,
) {
    class From(
        val timeNs: Long,
        /** The camera, along the rows and the columns of the image, in the space of the phone. */
        val camera: Pose,
        val focalX: Float,
        val focalY: Float,
        val centerX: Float,
        val centerY: Float,
        /** Puts pixels where a camera without errors would see them, if this one has some that are known. */
        val straighten: (pixels: FloatArray) -> Unit = {},
    )

    companion object {
        /** Copies what the camera gives, so that it can be given back at once. */
        fun of(image: Image, quarters: Int, from: From?, marks: Marks? = null): Look {
            val (width, height) = image.width to image.height
            val (y, u, v) = image.planes
            val gray = plane(y.buffer, y.rowStride, y.pixelStride, width, height)
            val blue = plane(u.buffer, u.rowStride, u.pixelStride, width / 2, height / 2)
            val red = plane(v.buffer, v.rowStride, v.pixelStride, width / 2, height / 2)
            return Look(Gray(width, height, gray), blue, red, quarters, from, marks)
        }

        private fun plane(from: ByteBuffer, rowStride: Int, pixelStride: Int, width: Int, height: Int): ByteArray {
            val out = ByteArray(width * height)
            val row = ByteArray((width - 1) * pixelStride + 1)
            for (y in 0 until height) {
                from.position(y * rowStride)
                if (pixelStride == 1) {
                    from.get(out, y * width, width)
                } else {
                    from.get(row, 0, row.size)
                    val start = y * width
                    for (x in 0 until width) out[start + x] = row[x * pixelStride]
                }
            }
            return out
        }
    }
}
