package app.vrcam.phone.space

import android.graphics.ImageFormat
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.os.Build
import android.util.Range
import android.util.Size
import java.util.Locale
import kotlin.math.abs
import kotlin.math.atan
import kotlin.math.max
import kotlin.math.min

/** A camera of the back of the phone, and how it is used to know where the phone is. */
class Lens(
    val id: String,
    /** Of the images it is asked for. */
    val size: Size,
    /** Those that go to the engine are this many times smaller. */
    private val times: Int,
    private val focalX: Double,
    private val focalY: Double,
    private val centerX: Double,
    private val centerY: Double,
    /** Degrees its images have to be turned to the right to be seen upright. */
    val degrees: Int,
    private val at: V3,
    /** The part of its rows that is in the images. */
    val rows: Double,
    /** Diopters where it stays focused, or nothing if it cannot be told. */
    val focus: Float?,
    val focusModes: IntArray,
    val steady: Boolean,
    /** The light it can take, or nothing if it decides that alone. */
    val exposure: Exposure.Limits?,
    val rates: List<Range<Int>>,
) {
    /** Degrees it sees along the long side. */
    val view get() = Math.toDegrees(2 * atan(size.width / 2.0 / focalX))

    /** Focal length of a camera without errors, in pixels of its images. */
    val focal get() = focalX

    /** Whether what moves leaves a streak while the light comes in. */
    val streaks get() = !drawn

    override fun toString() = "camera $id, $size, focal %.1f %.1f, center %.1f %.1f, turned $degrees, at $at, rows %.3f, focus $focus, steady $steady".format(Locale.ROOT, focalX, focalY, centerX, centerY, rows)

    fun facts(sweep: Double) = LensFacts(
        size.width / times, size.height / times, focalX / times, focalY / times,
        // For the engine, the center of the first pixel is 0.
        centerX / times - 0.5, centerY / times - 0.5, degrees, at.x, at.y, at.z, sweep,
    )

    companion object {
        /** The emulator draws each image in no time, whatever it says. */
        private val drawn = Build.HARDWARE == "ranchu"

        /** Those that can be used: first the one that takes the photos. */
        fun all(manager: CameraManager): List<Lens> = try {
            manager.cameraIdList.mapNotNull { id ->
                val facts = manager.getCameraCharacteristics(id)
                if (facts[CameraCharacteristics.LENS_FACING] == CameraMetadata.LENS_FACING_BACK) of(id, facts) else null
            }.distinctBy { (it.view / 8).toInt() }
        } catch (_: CameraAccessException) {
            emptyList()
        }

        private fun of(id: String, c: CameraCharacteristics): Lens? {
            val able = c[CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES] ?: return null
            // Those of depth or of heat do not give images.
            if (CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE !in able) return null
            val streams = c[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP] ?: return null
            val sizes = streams.getOutputSizes(ImageFormat.YUV_420_888).orEmpty()
            val size = sizes[choose(sizes.map { it.width to it.height }) {
                // Thirty a second, with some margin: some say 33.4 ms.
                streams.getOutputMinFrameDuration(ImageFormat.YUV_420_888, sizes[it]) <= 34_000_000L
            } ?: return null]
            val whole = c[CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE] ?: return null
            // What does not fit in the shape of the image is left out at both sides.
            val scale = max(size.width / whole.width().toDouble(), size.height / whole.height().toDouble())
            val measured = c[CameraCharacteristics.LENS_INTRINSIC_CALIBRATION]?.takeIf { it.size >= 4 && it[0] > 0f && it[1] > 0f }
            val focalX: Double
            val focalY: Double
            var (centerX, centerY) = size.width / 2.0 to size.height / 2.0
            if (measured != null) {
                val first = c[CameraCharacteristics.SENSOR_INFO_PRE_CORRECTION_ACTIVE_ARRAY_SIZE] ?: whole
                focalX = measured[0] * scale
                focalY = measured[1] * scale
                // Some give a center that is not in the image: the middle is better then.
                val (offX, offY) = measured[2] - first.width() / 2.0 to measured[3] - first.height() / 2.0
                if (abs(offX) < first.width() * 0.05 && abs(offY) < first.height() * 0.05) {
                    centerX += offX * scale
                    centerY += offY * scale
                }
            } else {
                val length = c[CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS]?.firstOrNull() ?: return null
                val physical = c[CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE] ?: return null
                val pixels = c[CameraCharacteristics.SENSOR_INFO_PIXEL_ARRAY_SIZE] ?: return null
                if (length <= 0f || physical.width <= 0f || physical.height <= 0f) return null
                // What the emulator says of its camera is not true: it is twice that.
                val times = if (drawn) 2 else 1
                focalX = length / physical.width * pixels.width * scale * times
                focalY = length / physical.height * pixels.height * scale * times
            }
            val nearest = c[CameraCharacteristics.LENS_INFO_MINIMUM_FOCUS_DISTANCE] ?: 0f
            val modes = c[CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES] ?: intArrayOf()
            val keys = c.availableCaptureRequestKeys
            val moves = nearest > 0f && CameraMetadata.CONTROL_AF_MODE_OFF in modes && CaptureRequest.LENS_FOCUS_DISTANCE in keys
            return Lens(
                id = id,
                size = size,
                times = max(1, size.width / 640),
                focalX = focalX,
                focalY = focalY,
                centerX = centerX,
                centerY = centerY,
                degrees = c[CameraCharacteristics.SENSOR_ORIENTATION] ?: 90,
                at = place(c),
                rows = min(1.0, size.height / scale / whole.height()),
                focus = if (moves) min(FOCUS, nearest) else null,
                focusModes = modes,
                steady = (c[CameraCharacteristics.LENS_INFO_AVAILABLE_OPTICAL_STABILIZATION] ?: intArrayOf()).any { it != CameraMetadata.LENS_OPTICAL_STABILIZATION_MODE_OFF },
                exposure = limits(c, able),
                rates = c[CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES].orEmpty().toList(),
            )
        }

        /**
         * The images are the better the larger, but what the engine takes is some
         * 640 pixels wide: twice that is enough, to see the code of the monitor too.
         * And the whole sensor is seen in the ones of its shape. The sizes are width
         * and height; what comes out is which of them.
         */
        internal fun choose(sizes: List<Pair<Int, Int>>, fast: (Int) -> Boolean): Int? {
            fun width(i: Int) = sizes[i].first
            fun square(i: Int) = abs(width(i) * 3 - sizes[i].second * 4) * 50 <= width(i) * 3
            val good = sizes.indices.filter { width(it) >= 640 && sizes[it].second >= 360 && fast(it) }
            val same = good.filter(::square).ifEmpty { good }
            return same.filter { width(it) in 1280..1700 }.minByOrNull(::width) ?: same.minByOrNull { abs(width(it) - 640) }
        }

        /** From the motion sensors: few phones say it. */
        private fun place(c: CameraCharacteristics): V3 {
            val from = c[CameraCharacteristics.LENS_POSE_TRANSLATION]
            val near = from != null && from.size == 3 && from.all { abs(it) < 0.2f }
            if (near && c[CameraCharacteristics.LENS_POSE_REFERENCE] == CameraMetadata.LENS_POSE_REFERENCE_GYROSCOPE) {
                return V3(from[0].toDouble(), from[1].toDouble(), from[2].toDouble())
            }
            // The cameras are near the top of the phone, and so is its board.
            return V3(0.0, 0.03, -0.004)
        }

        private fun limits(c: CameraCharacteristics, able: IntArray): Exposure.Limits? {
            if (CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_MANUAL_SENSOR !in able) return null
            val times = c[CameraCharacteristics.SENSOR_INFO_EXPOSURE_TIME_RANGE] ?: return null
            val gains = c[CameraCharacteristics.SENSOR_INFO_SENSITIVITY_RANGE] ?: return null
            return Exposure.Limits(times.lower, times.upper, gains.lower, gains.upper)
        }

        /** Diopters: from some 60 centimeters to the end of the room everything is sharp enough. */
        private const val FOCUS = 0.8f
    }
}
