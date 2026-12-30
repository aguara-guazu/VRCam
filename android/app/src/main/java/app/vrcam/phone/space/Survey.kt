package app.vrcam.phone.space

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min

/**
 * How well the phone got to know the room: how far around it looked and how
 * much it moved. With both, there is something to recognize the room by.
 */
class Survey {
    private var heading: Double? = null
    private var turned = 0.0
    private var left = 0.0
    private var right = 0.0
    private var low = V3(1e9, 1e9, 1e9)
    private var high = V3(-1e9, -1e9, -1e9)
    private var lastTurn: Quat? = null
    private var axes = V3.ZERO

    /** From 0 to 1. */
    val around get() = ((right - left) / ENOUGH_AROUND).coerceIn(0.0, 1.0)

    /** Where what is left to look at is nearer: -1 at the left, 1 at the right. */
    var side = 1
        private set

    /** From 0 to 1: all camera/IMU axes were excited enough to calibrate them. */
    val excited get() = (min(min(axes.x, axes.y), axes.z) / ENOUGH_AXIS).coerceIn(0.0, 1.0)

    /** From 0 to 1. */
    val moved get() = if (high.x < low.x) 0.0 else ((high - low).length / ENOUGH_MOVED).coerceIn(0.0, 1.0)

    fun seen(pose: Pose) {
        lastTurn?.let {
            val by = (it.inverse() * pose.turn).vector()
            // A relocalization may correct the room at once; it is not motion
            // that can teach the camera/IMU calibration.
            if (by.length <= STEP) axes += V3(abs(by.x), abs(by.y), abs(by.z))
        }
        lastTurn = pose.turn
        low = V3(min(low.x, pose.at.x), min(low.y, pose.at.y), min(low.z, pose.at.z))
        high = V3(max(high.x, pose.at.x), max(high.y, pose.at.y), max(high.z, pose.at.z))
        val ahead = pose.turn.rotate(V3.FORWARD)
        // Straight up or down it looks nowhere around.
        if (hypot(ahead.x, ahead.z) < 0.4) return
        val now = atan2(ahead.x, ahead.z)
        heading?.let { turned += wrap(now - it) }
        heading = now
        left = min(left, turned)
        right = max(right, turned)
        val (toRight, toLeft) = right - turned to turned - left
        if (abs(toRight - toLeft) > TURNED_BACK) side = if (toRight < toLeft) 1 else -1
    }

    fun reset() {
        heading = null
        turned = 0.0
        left = 0.0
        right = 0.0
        low = V3(1e9, 1e9, 1e9)
        high = V3(-1e9, -1e9, -1e9)
        side = 1
        lastTurn = null
        axes = V3.ZERO
    }

    private fun wrap(angle: Double): Double {
        val a = angle.mod(2 * PI)
        return if (a > PI) a - 2 * PI else a
    }

    private companion object {
        /**
         * Radians: a whole turn, but for what is seen of the beginning when it ends. It
         * is by coming back to it that the errors of the way are found out and shared.
         */
        const val ENOUGH_AROUND = 6.0
        /** Radians to the other side that are not only the hand. */
        const val TURNED_BACK = 0.15
        /** Meters. */
        const val ENOUGH_MOVED = 0.45
        /** Radians accumulated around every local axis. */
        const val ENOUGH_AXIS = 0.35
        /** A larger change between images is a correction, not a smooth scan. */
        const val STEP = 0.12
    }
}
