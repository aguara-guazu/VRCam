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
    /** The logical camera device to open, and the physical sensor pinned inside it. */
    internal val device: String,
    internal val physical: String?,
    internal val requestKeys: Set<CaptureRequest.Key<*>>,
    internal val physicalRequestKeys: Set<CaptureRequest.Key<*>>,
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
    /** The fastest regular stream this sensor and size can sustain. */
    val fps: Int,
    val period: Long,
) {
    /** Maps belong to an exact physical sensor, while settings keep the logical id. */
    internal val room = physical?.let { "${device}p$it" } ?: id
    /** Degrees it sees along the long side. */
    val view get() = Math.toDegrees(2 * atan(size.width / 2.0 / focalX))

    /** Focal length of a camera without errors, in pixels of its images. */
    val focal get() = focalX

    /** The same, in pixels of the images as the engine gets them. */
    val focalSeen get() = focalX / times

    /** Whether what moves leaves a streak while the light comes in. */
    val streaks get() = !drawn

    override fun toString() = "camera $id, $size at $fps fps, focal %.1f %.1f, center %.1f %.1f, turned $degrees, at $at, rows %.3f, focus $focus, steady $steady".format(Locale.ROOT, focalX, focalY, centerX, centerY, rows)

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
            manager.cameraIdList.mapNotNull { device ->
                val logical = manager.getCameraCharacteristics(device)
                if (logical[CameraCharacteristics.LENS_FACING] != CameraMetadata.LENS_FACING_BACK) return@mapNotNull null
                // A logical stream may silently change lenses. A map and its
                // calibration only remain valid when the same physical sensor is
                // used for every frame, so pin the one closest to the default lens.
                val chosen = physical(manager, logical)
                val keys = logical.availableCaptureRequestKeys.toSet()
                // Phones whose cameras are not made of others may say nothing here.
                val physicalKeys = logical.availablePhysicalCameraRequestKeys.orEmpty().toSet()
                val deviceRates = logical[CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES].orEmpty().toList()
                chosen?.let { (physical, facts) -> of(device, device, physical, keys, physicalKeys, deviceRates, facts) }
                    ?: of(device, device, null, keys, physicalKeys, deviceRates, logical)
            }.distinctBy { (it.view / 8).toInt() }
        } catch (_: CameraAccessException) {
            emptyList()
        }

        /**
         * The one that sees the most. Beyond a point, what an image gains at its
         * edges it loses everywhere else, and no lens of a phone draws it well.
         */
        fun widest(lenses: List<Lens>) = lenses.filter { it.view < WIDEST && it.fps >= lenses.first().fps }.maxByOrNull { it.view } ?: lenses.first()

        private fun physical(manager: CameraManager, logical: CameraCharacteristics): Pair<String, CameraCharacteristics>? {
            val wanted = field(logical)
            return logical.physicalCameraIds
                .sorted()
                .map { it to manager.getCameraCharacteristics(it) }
                .filter { (_, c) -> c[CameraCharacteristics.LENS_FACING].let { it == null || it == CameraMetadata.LENS_FACING_BACK } }
                .minByOrNull { (_, c) -> if (wanted == null) 0.0 else abs((field(c) ?: wanted) - wanted) }
        }

        private fun field(c: CameraCharacteristics): Double? {
            val length = c[CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS]?.firstOrNull()?.toDouble() ?: return null
            val sensor = c[CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE] ?: return null
            return if (length > 0.0 && sensor.width > 0f) 2 * atan(sensor.width.toDouble() / 2.0 / length) else null
        }

        private fun of(
            id: String,
            device: String,
            physical: String?,
            requestKeys: Set<CaptureRequest.Key<*>>,
            physicalRequestKeys: Set<CaptureRequest.Key<*>>,
            deviceRates: List<Range<Int>>,
            c: CameraCharacteristics,
        ): Lens? {
            val able = c[CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES] ?: return null
            // Those of depth or of heat do not give images.
            if (CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE !in able) return null
            val streams = c[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP] ?: return null
            val sizes = streams.getOutputSizes(ImageFormat.YUV_420_888).orEmpty()
            val offered = c[CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES].orEmpty().toList()
            // A physical value is sent to both the physical and logical request;
            // only exact ranges accepted by both are safe to ask for.
            val rates = if (physical == null) offered else offered.filter { it in deviceRates }
            fun quick(i: Int, limit: Long): Boolean {
                val duration = streams.getOutputMinFrameDuration(ImageFormat.YUV_420_888, sizes[i])
                return duration == 0L || duration <= limit
            }
            val atSixty = if (rates.any { 60 in it }) choose(sizes.map { it.width to it.height }) { quick(it, 17_000_000L) } else null
            val fps = if (atSixty != null) 60 else 30
            val index = atSixty ?: choose(sizes.map { it.width to it.height }) { quick(it, 34_000_000L) } ?: return null
            val size = sizes[index]
            val minimum = streams.getOutputMinFrameDuration(ImageFormat.YUV_420_888, size).coerceAtLeast(0L)
            val period = max(1_000_000_000L / fps, minimum)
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
            val writable = requestKeys + if (physical == null) emptySet() else physicalRequestKeys
            val moves = nearest > 0f && CameraMetadata.CONTROL_AF_MODE_OFF in modes && CaptureRequest.CONTROL_AF_MODE in writable && CaptureRequest.LENS_FOCUS_DISTANCE in writable
            return Lens(
                id = id,
                device = device,
                physical = physical,
                requestKeys = requestKeys,
                physicalRequestKeys = physicalRequestKeys,
                size = size,
                times = reduction(size.width),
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
                exposure = limits(c, able, writable),
                rates = rates,
                fps = fps,
                period = period,
            )
        }

        /** The native engine reduces only by halves. */
        internal fun reduction(width: Int): Int {
            var times = 1
            while (width / (times * 2) >= 640) times *= 2
            return times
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

        private fun limits(c: CameraCharacteristics, able: IntArray, writable: Set<CaptureRequest.Key<*>>): Exposure.Limits? {
            if (CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_MANUAL_SENSOR !in able) return null
            val needed = setOf(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.SENSOR_EXPOSURE_TIME, CaptureRequest.SENSOR_SENSITIVITY, CaptureRequest.SENSOR_FRAME_DURATION)
            if (!writable.containsAll(needed)) return null
            val times = c[CameraCharacteristics.SENSOR_INFO_EXPOSURE_TIME_RANGE] ?: return null
            val gains = c[CameraCharacteristics.SENSOR_INFO_SENSITIVITY_RANGE] ?: return null
            return Exposure.Limits(times.lower, times.upper, gains.lower, gains.upper)
        }

        /** Degrees along the long side. */
        private const val WIDEST = 115.0

        /** Diopters: from some 60 centimeters to the end of the room everything is sharp enough. */
        private const val FOCUS = 0.8f
    }
}
