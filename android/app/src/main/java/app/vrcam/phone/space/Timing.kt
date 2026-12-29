package app.vrcam.phone.space

import kotlin.math.abs
import kotlin.math.max
import kotlin.math.sqrt

/**
 * How late the camera dates its images with respect to the motion sensors. Each
 * phone has its own delay. The turns the camera saw are compared with the ones
 * the gyroscope measured, moved in time by each possible delay: the right one
 * is the one that makes them match.
 */
class Timing {
    private class Turned(val time: Double, val rate: V3, val total: V3)

    /** What the gyroscope turned, added up, to know what it turned between any two moments. */
    private val gyro = ArrayDeque<Turned>()
    private val errors = DoubleArray(COUNT)
    private var weight = 0.0
    private var lastSeen: Pair<Double, Quat>? = null

    /** Between two images: from when to when, and how fast it turned. They wait for the sensors to get there. */
    private class Seen(val from: Double, val to: Double, val rate: V3)

    private val waiting = ArrayDeque<Seen>()

    /** Turns around each axis of the phone that were compared: tilting, turning and rolling. */
    private val covered = DoubleArray(3)

    /** Seconds to add to the time of an image to get the one of the sensors. */
    var delay = 0.0
        private set

    /** Typical difference between both, in radians per second. */
    var error = Double.NaN
        private set

    /** Whether there were enough turns to decide it, from 0 to 1. */
    val sure: Double
        get() {
            val sorted = covered.sorted()
            // Around two axes at least: a single one may be the bad one.
            return (sorted[1] / ENOUGH).coerceIn(0.0, 1.0)
        }

    fun imu(time: Double, rate: V3) {
        val last = gyro.lastOrNull()
        if (last != null && (time <= last.time || time - last.time > 0.1)) {
            if (time <= last.time) return
            gyro.clear()
        }
        val total = gyro.lastOrNull()?.let { it.total + (it.rate + rate) * ((time - it.time) / 2) } ?: V3.ZERO
        gyro.addLast(Turned(time, rate, total))
        while (time - gyro.first().time > 1.0) gyro.removeFirst()
        while (waiting.isNotEmpty() && waiting.first().to + FARTHEST < time) compare(waiting.removeFirst())
    }

    private fun total(time: Double): V3? {
        if (gyro.isEmpty() || time < gyro.first().time || time > gyro.last().time) return null
        var low = 0
        var high = gyro.size - 1
        while (high - low > 1) {
            val middle = (low + high) / 2
            if (gyro[middle].time <= time) low = middle else high = middle
        }
        val (a, b) = gyro[low] to gyro[high]
        val part = if (b.time > a.time) (time - a.time) / (b.time - a.time) else 0.0
        return a.total + (b.total - a.total) * part
    }

    /** An image: when it was taken, by its own clock, and how the phone was turned. */
    fun seen(time: Double, turn: Quat) {
        val last = lastSeen
        lastSeen = time to turn
        if (last == null) return
        val gap = time - last.first
        if (gap !in 0.005..0.12) return
        val rate = (last.second.inverse() * turn).vector() * (1.0 / gap)
        // Still it says nothing, and too fast the camera sees nothing.
        if (rate.length in 0.15..12.0) waiting.addLast(Seen(last.first, time, rate))
    }

    private fun compare(seen: Seen) {
        val gap = seen.to - seen.from
        val off = DoubleArray(COUNT) { i ->
            val a = total(seen.from + delayOf(i)) ?: return
            val b = total(seen.to + delayOf(i)) ?: return
            ((b - a) * (1.0 / gap) - seen.rate).let { it.dot(it) }
        }
        for (i in 0 until COUNT) errors[i] = errors[i] * KEEP + off[i]
        weight = weight * KEEP + 1.0
        covered[0] += abs(seen.rate.x) * gap
        covered[1] += abs(seen.rate.y) * gap
        covered[2] += abs(seen.rate.z) * gap
        settle()
    }

    private fun settle() {
        val best = errors.indices.minBy { errors[it] }
        error = sqrt(errors[best] / weight)
        val delay = if (best == 0 || best == COUNT - 1) {
            delayOf(best)
        } else {
            // Between the two closest ones, where the curve is lowest.
            val (a, b, c) = Triple(errors[best - 1], errors[best], errors[best + 1])
            val curve = max(a - 2 * b + c, 1.0e-12)
            delayOf(best) + STEP * 0.5 * (a - c) / curve
        }
        this.delay = delay
    }

    fun reset() {
        errors.fill(0.0)
        covered.fill(0.0)
        weight = 0.0
        delay = 0.0
        error = Double.NaN
        lastSeen = null
        waiting.clear()
    }

    private companion object {
        const val FARTHEST = 0.06
        const val STEP = 0.004
        const val COUNT = 31
        /** What was compared long ago counts less: 300 images. */
        const val KEEP = 1.0 - 1.0 / 300
        /** Radians. */
        const val ENOUGH = 2.5
        fun delayOf(i: Int) = -FARTHEST + i * STEP
    }
}
