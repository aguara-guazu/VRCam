package app.vrcam.phone.ui

import app.vrcam.phone.space.RoomTracker.Learning
import app.vrcam.phone.space.TrackerState
import app.vrcam.phone.space.Trouble
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AskTest {
    private val going = TrackerState(moving = true, trouble = null, learning = Learning.Going)

    @Test
    fun `one thing is asked at a time, and not what is already done`() {
        val steps = listOf(
            going.copy(trouble = Trouble.Starting) to Ask.Still,
            going.copy(trouble = Trouble.Still) to Ask.Still,
            going.copy(trouble = Trouble.Aside) to Ask.Aside,
            going.copy(moved = 0.9f, around = 0.4f) to Ask.Aside,
            going.copy(moved = 1f, around = 0.4f) to Ask.Around,
            going.copy(moved = 1f, around = 1f, matched = 0.5f) to Ask.Swing,
            going.copy(moved = 1f, around = 0.4f, matched = 1f) to Ask.Around,
            going.copy(moved = 1f, around = 1f, matched = 1f) to Ask.Wait,
            // The room is another one for the survey once it is finished.
            going.copy(learning = Learning.Finishing, finished = 0.5f) to Ask.Wait,
            going.copy(learning = Learning.Known) to Ask.Done,
            going.copy(learning = null, moved = 1f, around = 1f, matched = 1f) to Ask.Done,
        )
        for ((state, wanted) in steps) assertEquals("$state", wanted, ask(state))
    }

    @Test
    fun `it can be ended before the whole turn, but not with too little`() {
        val some = going.copy(moved = 1f, around = 0.5f, matched = 1f)
        assertTrue(could(some))
        assertEquals(Ask.Around, ask(some))
        val others = listOf(some.copy(around = 0.3f), some.copy(moved = 0.9f), some.copy(matched = 0.9f), some.copy(around = 1f), some.copy(learning = Learning.Finishing), some.copy(learning = null))
        for (other in others) assertFalse("$other", could(other))
    }

    @Test
    fun `what is learned only grows`() {
        val steps = listOf(
            going, going.copy(moved = 0.5f), going.copy(moved = 1f, matched = 0.2f), going.copy(moved = 1f, around = 1f, matched = 1f),
            going.copy(learning = Learning.Finishing), going.copy(learning = Learning.Finishing, finished = 0.7f), going.copy(learning = Learning.Known),
        ).map(::learned)
        assertTrue("$steps", steps.zipWithNext().all { (a, b) -> b >= a - 1.0e-6f })
        assertEquals(0f, steps.first())
        assertEquals(1f, steps.last())
        assertEquals(1f, learned(going.copy(learning = null, moved = 1f, around = 1f, matched = 1f)), 1.0e-6f)
    }
}
