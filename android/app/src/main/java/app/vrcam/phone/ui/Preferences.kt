package app.vrcam.phone.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.vrcam.phone.BuildConfig
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import app.vrcam.phone.Screen
import app.vrcam.phone.Updates
import app.vrcam.phone.link.LinkState
import kotlin.math.abs
import kotlin.math.roundToInt

/** The settings, over the image: at the left, or the whole screen with the phone standing up. */
@Composable
fun Preferences(phone: Phone, place: Place, onClose: () -> Unit) {
    var licenses by remember { mutableStateOf(false) }
    BackHandler { if (licenses) licenses = false else onClose() }
    Row(Modifier.fillMaxSize()) {
        Column(
            Modifier
                .fillMaxHeight()
                .background(Ink.Panel)
                .windowInsetsPadding(if (place.standing) place.cutout else place.cutout.only(WindowInsetsSides.Left))
                .then(if (place.standing) Modifier.fillMaxWidth() else Modifier.width(420.dp)),
        ) {
            Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 8.dp, top = 8.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                Words(stringResource(if (licenses) R.string.licenses else R.string.settings), Modifier.semantics { heading() }, Type.Title)
                RoundButton(if (licenses) R.drawable.ic_back else R.drawable.ic_close, stringResource(if (licenses) R.string.back else R.string.close)) {
                    if (licenses) licenses = false else onClose()
                }
            }
            val scroll = rememberScrollState()
            // The licenses are read from their top, and the settings are where they were.
            val reading = rememberScrollState()
            Together(phone, scroll, !licenses)
            Column(Modifier.verticalScroll(if (licenses) reading else scroll).padding(start = 24.dp, end = 24.dp, bottom = 24.dp)) {
                if (licenses) Licenses() else Options(phone, onClose) { licenses = true }
            }
        }
        // Touching outside closes it.
        Box(Modifier.weight(1f).fillMaxHeight().background(Ink.Back.copy(alpha = 0.45f)).clickable(remember { MutableInteractionSource() }, null, onClick = onClose))
    }
}

/** They are scrolled at once here and on the screen of the camera in the game: their first parts are the same. */
@Composable
private fun Together(phone: Phone, scroll: ScrollState, same: Boolean) {
    val density = LocalDensity.current.density
    val asked by phone.scrolled.collectAsState()
    var going by remember { mutableStateOf(false) }
    LaunchedEffect(asked) {
        if (!same || abs(scroll.value / density - asked) < 1f) return@LaunchedEffect
        going = true
        try {
            // They come one after the other, some in a second.
            scroll.animateScrollTo((asked * density).roundToInt(), tween(80, easing = LinearEasing))
        } finally {
            going = false
        }
    }
    LaunchedEffect(same) { if (same) snapshotFlow { scroll.value }.collect { if (!going) phone.scrolledTo(it / density) } }
}

@Composable
private fun Part(title: Int, content: @Composable () -> Unit) {
    Words(stringResource(title), Modifier.padding(top = 20.dp, bottom = 4.dp).semantics { heading() }, Type.Small, Ink.Accent)
    content()
}

@Composable
private fun Go(text: String, detail: String? = null, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp),
        Arrangement.SpaceBetween, Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(vertical = 6.dp)) {
            Words(text)
            if (detail != null) Words(detail, style = Type.Small, color = Ink.Muted)
        }
        Sign(R.drawable.ic_next, size = 20.dp, color = Ink.Muted)
    }
}

@Composable
private fun Options(phone: Phone, onClose: () -> Unit, onLicenses: () -> Unit) {
    val choices by phone.settings.choices.collectAsState()
    val status by phone.status.collectAsState()
    val live by phone.live.collectAsState()
    val link by phone.link.collectAsState()
    val computer by phone.computer.collectAsState()
    val values by phone.values.collectAsState()
    val now = now(phone)
    var sure by remember { mutableStateOf(false) }

    /** Times that the version was touched. */
    var touched by rememberSaveable { mutableIntStateOf(0) }

    @Composable
    fun InGame(text: Int, name: String) = SwitchRow(stringResource(text), now.flag(name)) { phone.set(name, it) }

    Part(R.string.settings_image) {
        SwitchRow(stringResource(R.string.grid), choices.grid) { phone.prefer { copy(grid = it) } }
        SwitchRow(stringResource(R.string.level), choices.level) { phone.prefer { copy(level = it) } }
        InGame(R.string.peaking, "Peaking")
    }
    Part(R.string.settings_camera) {
        SwitchRow(stringResource(R.string.steady), choices.steady) { phone.prefer { copy(steady = it) } }
        SwitchRow(stringResource(R.string.touch_in_game), choices.touch) { phone.prefer { copy(touch = it) } }
        InGame(R.string.power, "On")
        InGame(R.string.center_spot, "AFSpot")
        InGame(R.string.silent, "Silent")
        InGame(R.string.desktop_view, "Monitor")
        Words(stringResource(R.string.near), Modifier.padding(top = 10.dp, bottom = 8.dp))
        // By the value of `Near` (VRCamSpec.Near).
        val near = listOf(0 to stringResource(R.string.near_off), 1 to "5 cm", 2 to "10 cm", 3 to "20 cm")
        Choice(near, (values["Near"] as? Number)?.toInt(), even = true) { phone.set("Near", it) }
        Words(stringResource(R.string.photo_size), Modifier.padding(top = 10.dp, bottom = 8.dp))
        val sizes = listOf(0 to stringResource(R.string.auto), 1 to "1620", 2 to "2160", 3 to "2700", 4 to "3240", 5 to "3840")
        Choice(sizes, (values["Sensor"] as? Number)?.toInt(), even = true) { phone.set("Sensor", it) }
        Row(Modifier.fillMaxWidth().padding(top = 14.dp), Arrangement.SpaceBetween) {
            Words(stringResource(R.string.scene_light))
            Words(now.text(Knob.Light), style = Type.Value, color = Ink.Muted)
        }
        Dial(Knob.Light.scale, now.at(Knob.Light), stringResource(R.string.scene_light), now.text(Knob.Light), phone.buzz::notch, { phone.set("SceneEV", it / Knob.Light.scale.steps) })
    }
    Part(R.string.settings_phone) {
        SwitchRow(stringResource(R.string.volume_shoots), choices.buttons) { phone.prefer { copy(buttons = it) } }
        SwitchRow(stringResource(R.string.shutter_left), choices.left) { phone.prefer { copy(left = it) } }
        SwitchRow(stringResource(R.string.vibration), choices.vibrate) { phone.prefer { copy(vibrate = it) } }
        SwitchRow(stringResource(R.string.keep_photos), choices.keep) { phone.prefer { copy(keep = it) } }
        // Who made it, here and on the screen of the camera in the game. The license asks to keep it.
        InGame(R.string.credits, "Credits")
    }
    Part(R.string.settings_place) {
        val place = when (status?.place) {
            "exact" -> if (status?.again == true) R.string.placed_again else R.string.place_exact
            "near" -> R.string.place_near
            "free" -> R.string.place_free
            else -> R.string.place_none
        }
        Go(stringResource(R.string.place_again), stringResource(place)) {
            onClose()
            phone.go(Screen.Place)
        }
        Go(stringResource(R.string.learn_room)) {
            onClose()
            phone.go(Screen.Prepare)
        }
    }
    Part(R.string.settings_computer) {
        val connected = link == LinkState.Connected
        Words(if (connected) stringResource(R.string.computer_connected, computer?.name.orEmpty()) else stringResource(R.string.computer_not_connected), Modifier.padding(top = 6.dp))
        live?.let { l ->
            // What the companion measures up to the image of the game, the way here, and what the phone takes to show it.
            val delay = (l.latency ?: 0) + ((phone.trip ?: 0.0) / 2 + phone.portal.delay).roundToInt()
            if (connected && l.latency != null) Words(stringResource(R.string.numbers, delay, l.fps), style = Type.Small.copy(fontFeatureSettings = "tnum"), color = Ink.Muted)
        }
        if (!sure) {
            WideButton(stringResource(R.string.forget), Modifier.padding(top = 12.dp)) { sure = true }
        } else {
            Words(stringResource(R.string.forget_sure), Modifier.padding(top = 12.dp), color = Ink.Warn)
            Row(Modifier.padding(top = 8.dp), Arrangement.spacedBy(12.dp)) {
                WideButton(stringResource(R.string.forget), main = true) {
                    onClose()
                    phone.forget()
                }
                WideButton(stringResource(R.string.cancel)) { sure = false }
            }
        }
    }
    Part(R.string.settings_about) {
        Words(stringResource(R.string.project_page, BuildConfig.VERSION_NAME), Modifier.clickable(remember { MutableInteractionSource() }, null) { touched++ }.padding(vertical = 6.dp))
        Words(stringResource(R.string.credits_by))
        Words(stringResource(R.string.credits_at), Modifier.padding(bottom = 6.dp), Type.Small, Ink.Muted)
        Update(phone)
        SwitchRow(stringResource(R.string.updates_alone), choices.updates) { phone.settings.change { copy(updates = it) } }
        Words(stringResource(R.string.arcore_notice), Modifier.padding(top = 6.dp), Type.Small, Ink.Muted)
        Go(stringResource(R.string.licenses), onClick = onLicenses)
    }
    // Nobody should need these: they are for a phone where what is chosen alone does not work.
    if (touched >= 7 || choices.arcore || choices.lens != null) Part(R.string.settings_advanced) {
        val lenses = remember { phone.lenses }
        if (!choices.arcore && lenses.size > 1) {
            Words(stringResource(R.string.room_camera), Modifier.padding(top = 10.dp, bottom = 8.dp))
            // How much each one sees.
            Choice(listOf(null to stringResource(R.string.room_camera_auto)) + lenses.map { it.id to "${it.view.roundToInt()}°" }, choices.lens, onChoose = phone::lookWith)
        }
        SwitchRow(stringResource(R.string.use_arcore), choices.arcore, onChange = phone::useArCore)
        Words(stringResource(R.string.use_arcore_text), style = Type.Small, color = Ink.Muted)
        if (BuildConfig.DEBUG) {
            val recording by phone.recording.collectAsState()
            SwitchRow("Development: keep what the camera and the sensors see", recording, onChange = phone::record)
        }
    }
}

/** The version that is there to install, or how to look for one. */
@Composable
private fun Update(phone: Phone) {
    val updates = phone.updates
    when (val state = updates.state.collectAsState().value) {
        is Updates.State.Found -> Go(stringResource(R.string.update_to, state.release.version), stringResource(R.string.update_text)) { updates.install(state.release) }
        is Updates.State.Bringing -> Words(stringResource(R.string.update_bringing, (state.progress * 100).roundToInt()), Modifier.padding(vertical = 12.dp), color = Ink.Muted)
        is Updates.State.Installing -> Words(stringResource(R.string.update_installing), Modifier.padding(vertical = 12.dp), color = Ink.Muted)
        Updates.State.Looking -> Words(stringResource(R.string.update_looking), Modifier.padding(vertical = 12.dp), color = Ink.Muted)
        Updates.State.Current -> Go(stringResource(R.string.update_look), stringResource(R.string.update_current)) { updates.look() }
        is Updates.State.Failed -> {
            val release = state.release
            val text = stringResource(if (release != null) R.string.update_failed else R.string.update_unknown)
            Go(stringResource(R.string.update_look), text) { if (release != null) updates.install(release) else updates.look() }
        }
        Updates.State.Idle -> Go(stringResource(R.string.update_look)) { updates.look() }
    }
}

@Composable
private fun Licenses() {
    val resources = LocalResources.current
    val texts = remember {
        listOf(
            "Nitro Cam" to R.raw.license_vrcam,
            "Kotlin, kotlinx.coroutines, AndroidX, Jetpack Compose, ZXing, Rust, nalgebra, simba, approx, num, typenum, matrixmultiply, rawpointer, paste, wide, safe_arch, bytemuck, jni-sys" to R.raw.license_apache,
            "Lucide" to R.raw.license_lucide,
        ).map { (name, file) -> name to resources.openRawResource(file).bufferedReader().use { it.readText() } }
    }
    for ((name, text) in texts) {
        Words(name, Modifier.padding(top = 20.dp, bottom = 8.dp), Type.Head)
        Words(text, style = Type.Small, color = Ink.Muted)
    }
}
