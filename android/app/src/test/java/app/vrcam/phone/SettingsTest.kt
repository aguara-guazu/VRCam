package app.vrcam.phone

import app.vrcam.phone.ui.Knob
import org.junit.Assert.assertEquals
import org.junit.Test

/** What the phone and the screen of the camera in the game tell each other. */
class SettingsTest {
    private val choices = Settings.Choices(timer = 10, grid = true, level = true)

    @Test
    fun `only what is different is changed in the game`() {
        assertEquals(mapOf("Timer" to 3, "UiGrid" to true, "UiDisp" to 1), choices.inGame(emptyMap()))
        assertEquals(mapOf("Timer" to 3), choices.inGame(mapOf("Timer" to 0, "UiGrid" to true, "UiDisp" to 1)))
        assertEquals(emptyMap<String, Any>(), choices.inGame(mapOf("Timer" to 3, "UiGrid" to true, "UiDisp" to 1)))
    }

    @Test
    fun `without the level a clean image stays clean`() {
        val flat = choices.copy(level = false)
        assertEquals(mapOf("Timer" to 3, "UiGrid" to true, "UiDisp" to 0), flat.inGame(mapOf("UiDisp" to 1)))
        assertEquals(null, flat.inGame(mapOf("UiDisp" to 2))["UiDisp"])
    }

    @Test
    fun `what is changed in the game is changed here`() {
        assertEquals(Settings.Choices(timer = 30, grid = false, level = false), choices.with(mapOf("Timer" to 5, "UiGrid" to false, "UiDisp" to 0)))
        // Neither what says nothing of it nor a value that does not exist.
        assertEquals(choices, choices.with(mapOf("Zoom" to 0.5, "Timer" to 9)))
        for (change in listOf(choices, choices.copy(timer = 0, level = false))) assertEquals(change, choices.with(change.inGame(emptyMap())))
    }

    @Test
    fun `each knob is the one the slider of the game moves`() {
        // VRCamSpec.SliderTargets
        val order = listOf("Zoom", "Shutter", "Aperture", "ISO", "EVComp", "Focus", "SceneEV")
        assertEquals(order, Knob.entries.filter { it.target != null }.sortedBy { it.target }.map { it.param })
    }
}
