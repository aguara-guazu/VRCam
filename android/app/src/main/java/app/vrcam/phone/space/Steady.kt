package app.vrcam.phone.space

import app.vrcam.phone.link.Tracking

/**
 * A camera that follows the hand without its shaking, as if it hung from it by
 * a spring: loose while they are together, and firmer the farther behind it is.
 * What trembles hardly reaches it; what moves on purpose takes it along, and it
 * stops where the phone stops, without going beyond.
 *
 * Its speeds are those of the camera and not of the hand: the companion goes
 * ahead with them, and with the ones of the hand the shaking would be back.
 *
 * The two firmnesses were chosen with recordings of phones in real hands: the
 * shaking is left at a quarter, and a pan of 60 degrees a second is followed
 * some 9 degrees behind.
 */
class Steady {
    private var last: Motion? = null
    @Volatile private var anew = true

    /** The next one is taken as it comes. It may be said from any thread. */
    fun forget() {
        anew = true
    }

    fun follow(hand: Motion): Motion {
        val from = last.takeUnless { anew }
        anew = false
        val passed = if (from == null) 0.0 else hand.time - from.time
        val now = when {
            from == null || passed !in 0.0..PAUSE -> hand
            passed == 0.0 -> from
            else -> step(from, hand, passed)
        }
        last = now
        return now
    }

    private fun step(from: Motion, hand: Motion, passed: Double): Motion {
        val turning = pull(from.turning, (from.pose.turn.inverse() * hand.pose.turn).vector(), TURN, passed)
        val turn = (from.pose.turn * Quat.of(turning * passed)).normalized()
        val behind = hand.pose.at - from.pose.at
        // Without the place there is nothing to follow; and nobody leaps: the phone found out that it was somewhere else.
        val placed = hand.tracking == Tracking.Full && from.tracking == Tracking.Full && behind.length < LEAP
        val velocity = if (placed) pull(from.velocity, behind, PLACE, passed) else hand.velocity
        val at = if (placed) from.pose.at + velocity * passed else hand.pose.at
        return Motion(hand.time, Pose(at, turn), velocity, turning, hand.tracking)
    }

    /** The new speed. It counts with where it takes it: however long a step is, it does not go beyond. */
    private fun pull(speed: V3, off: V3, firmer: Double, passed: Double): V3 {
        val firm = (LOOSE + firmer * off.length).coerceAtMost(FIRMEST) * passed
        return (speed + off * (firm * firm / passed)) * (1 / (1 + 2 * firm + firm * firm))
    }

    private companion object {
        /** How firm it is with both together, in turns of the spring: radians per second. */
        const val LOOSE = 3.5

        /** What each radian and each meter behind adds to it. */
        const val TURN = 40.0
        const val PLACE = 160.0
        const val FIRMEST = 60.0

        /** Seconds without knowing of the hand: it starts again. */
        const val PAUSE = 0.25

        /** Meters. */
        const val LEAP = 0.6
    }
}
