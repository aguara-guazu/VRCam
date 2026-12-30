package app.vrcam.phone.space

import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

/**
 * For how long each image takes light, and how much it is amplified. Left alone,
 * a camera prefers images without noise, which take long: the hand blurs them.
 * The engine does not mind the noise.
 */
class Exposure(private val limits: Limits, private val frame: Long = 33_333_333L) {
    /** Nanoseconds, and the sensitivity as ISO says it. */
    class Limits(val shortest: Long, val longest: Long, val least: Int, val most: Int)

    var time = 0L
        private set
    var gain = 0
        private set

    /** It takes all the usable light there is, and it is not enough. */
    val short get() = time >= longest && gain >= min(LOUDEST, limits.most)

    /** Motion can make a shorter exposure worth more than a brighter blur. */
    private var motionLimit = maximum
    private val maximum get() = min(min(LONGEST, limits.longest), frame).coerceAtLeast(limits.shortest)
    private val longest get() = min(maximum, motionLimit)

    /** Images in a row that would bear more time than they get, and the least that one of them would. */
    private var calm = 0
    private var bearable = 0L

    /** Images that were asked for before the last change, and are still to come. */
    private var wait = 0

    /** The lamps go off a hundred times a second, or a hundred and twenty: in a whole cycle they always give the same. */
    private var cycle = CYCLE_50

    /** Begins with what the camera chose alone. */
    fun begin(time: Long, gain: Int) = share(time.toDouble() * gain)

    fun flicker(sixty: Boolean) {
        cycle = if (sixty) CYCLE_60 else CYCLE_50
    }

    /**
     * Keeps the smear from a turn to a few pixels: `spin` is the fastest it turned
     * since the last image, and `focal` is in pixels of what the engine sees. The
     * total light is preserved with gain when the sensor allows it. Says whether a
     * new request is needed.
     *
     * A hand that shakes stops at each end: the time gets shorter at once, and
     * longer only after a while without the need. Otherwise nearly every image
     * would ask the camera for a change, that comes when it is no longer true.
     */
    fun moving(spin: Double, focal: Double): Boolean {
        val wanted = if (spin > 0.05 && focal > 1.0) (BLUR / (spin * focal) * 1.0e9).toLong() else maximum
        val options = (MOTION_STEPS.asList() + maximum).map { it.coerceIn(limits.shortest, maximum) }.distinct().sorted()
        val limit = options.lastOrNull { it <= wanted.coerceAtLeast(limits.shortest) } ?: options.first()
        if (limit > motionLimit) {
            bearable = if (calm == 0) limit else min(bearable, limit)
            if (++calm < CALM / frame) return false
            return limit(bearable)
        }
        return limit(limit)
    }

    private fun limit(limit: Long): Boolean {
        calm = 0
        if (limit == motionLimit) return false
        val light = time.toDouble() * gain
        motionLimit = limit
        if (time == 0L || gain == 0) return false
        val before = time to gain
        share(light)
        return before != (time to gain)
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
        // Up to a lamp cycle, only time; then amplifying; and at last, blurring.
        val steps = listOf(min(cycle, longest), longest).map { it.coerceIn(limits.shortest, longest) }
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
        /** Pixels of angular smear that direct matching still resolves cheaply. */
        const val BLUR = 6.0
        /** Nanoseconds without a fast turn until the images take their time again. */
        const val CALM = 200_000_000L
        val MOTION_STEPS = longArrayOf(1_000_000L, 2_000_000L, 4_000_000L, 8_000_000L, 10_000_000L, 16_000_000L, 20_000_000L)
    }
}
