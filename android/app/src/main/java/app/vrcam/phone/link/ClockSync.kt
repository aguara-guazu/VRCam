package app.vrcam.phone.link

import kotlin.math.abs

/**
 * What has to be added to the clock of the phone to get the one of the
 * computer. Of the last answers, the one that took the least says it best:
 * whatever a message waits on its way is an error.
 */
class ClockSync {
    private class Sample(val got: Long, val trip: Long, val offset: Long)

    private val samples = ArrayDeque<Sample>()
    private var told: Long? = null

    /** The shortest round trip of late, in nanoseconds. */
    var trip: Long? = null
        private set

    /**
     * An answer: when the question left and when the answer came, by the clock
     * of the phone, and when the computer got it and answered, by its own.
     * Returns the offset if it has to be told again.
     */
    fun pong(sent: Long, arrived: Long, answered: Long, got: Long): Long? {
        val trip = (got - sent) - (answered - arrived)
        if (got < sent || answered < arrived || trip < 0) return null
        samples.addLast(Sample(got, trip, ((arrived - sent) + (answered - got)) / 2))
        // The two clocks do not run exactly alike: old answers are forgotten.
        while (samples.size > MOST || got - samples.first().got > MEMORY) samples.removeFirst()
        val best = samples.minBy { it.trip + (got - it.got) / DRIFT }
        this.trip = best.trip
        if (told?.let { abs(it - best.offset) < ENOUGH } == true) return null
        told = best.offset
        return best.offset
    }

    private companion object {
        const val MOST = 200
        const val MEMORY = 20_000_000_000L
        /** Two clocks may part by one second in this many. */
        const val DRIFT = 20_000L
        const val ENOUGH = 150_000L
    }
}
