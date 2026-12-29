package app.vrcam.phone.space

import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

/**
 * For how long each image takes light, and how much it is amplified. Left alone,
 * a camera prefers images without noise, which take long: the hand blurs them.
 * The engine does not mind the noise.
 */
class Exposure(private val limits: Limits) {
    /** Nanoseconds, and the sensitivity as ISO says it. */
    class Limits(val shortest: Long, val longest: Long, val least: Int, val most: Int)

    var time = 0L
        private set
    var gain = 0
        private set

    /** It takes all the light there is, and it is not enough. */
    val short get() = time >= min(LONGEST, limits.longest) && gain >= min(LOUDEST, limits.most)

    /** Images that were asked for before the last change, and are still to come. */
    private var wait = 0

    /** The lamps go off a hundred times a second, or a hundred and twenty: in a whole cycle they always give the same. */
    private var cycle = CYCLE_50

    /** Begins with what the camera chose alone. */
    fun begin(time: Long, gain: Int) = share(time.toDouble() * gain)

    fun flicker(sixty: Boolean) {
        cycle = if (sixty) CYCLE_60 else CYCLE_50
    }

    /** How light an image came out, from 0 to 255. Whether what comes next has to change. */
    fun seen(light: Double): Boolean {
        if (wait > 0) {
            wait--
            return false
        }
        if (light in 70.0..140.0 || light < 70 && short) return false
        // What is seen grows much less than the light.
        val more = (WANTED / max(light, 1.0)).pow(2.2).coerceIn(0.3, 3.0)
        val (time, gain) = time to gain
        share(time.toDouble() * gain * more)
        if (time == this.time && gain == this.gain) return false
        wait = 6
        return true
    }

    private fun share(light: Double) {
        fun gain(time: Long) = (light / time).coerceIn(limits.least.toDouble(), min(LOUDEST, limits.most).toDouble()).toInt()
        // Up to a cycle, only time; then amplifying; and at last, blurring.
        val steps = listOf(cycle, LONGEST).map { it.coerceIn(limits.shortest, limits.longest) }
        val time = when {
            light <= steps[0].toDouble() * limits.least -> (light / limits.least).toLong()
            light <= steps[0].toDouble() * min(LOUDEST, limits.most) -> steps[0]
            else -> min(steps[1], (light / min(LOUDEST, limits.most)).toLong())
        }.coerceIn(limits.shortest, limits.longest)
        this.time = time
        gain = gain(time)
    }

    private companion object {
        const val WANTED = 105.0
        const val CYCLE_50 = 10_000_000L
        const val CYCLE_60 = 8_333_333L
        const val LONGEST = 20_000_000L
        const val LOUDEST = 6400
    }
}
