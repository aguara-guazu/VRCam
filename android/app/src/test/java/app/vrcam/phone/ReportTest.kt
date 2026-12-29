package app.vrcam.phone

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test

class ReportTest {
    private fun calibration(text: String) = Calibration.of(JSONObject("{$text}"))

    @Test
    fun `the camera looks for the code to use it and to learn where it is`() {
        fun looks(how: String, state: String) = calibration(""""how":"$how","state":"$state"""").looking
        assertEquals(listOf(true, true, false), listOf("code", "learn", "device").map { looks(it, "moving") })
        assertEquals(listOf(false, false), listOf("code", "learn").map { looks(it, "done") })
    }

    @Test
    fun `after what the code cannot do comes a controller`() {
        fun next(text: String) = calibration(text).next
        assertEquals("learn", next(""""how":"learn","state":"failed","why":"not_seen""""))
        assertEquals("device", next(""""how":"code","state":"failed","why":"moved_code""""))
        assertEquals("device", next(""""how":"code","state":"done","same":true"""))
    }

    @Test
    fun `the code comes first only for a phone that does not know where it is`() {
        fun best(place: String, code: Boolean) = Status.of(JSONObject("""{"place":"$place","code":$code}""")).best
        assertEquals(listOf("code", "device", "device"), listOf(best("near", true), best("near", false), best("exact", true)))
    }
}
