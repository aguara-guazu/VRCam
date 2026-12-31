package app.vrcam.phone.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.vrcam.phone.Live
import app.vrcam.phone.Notation
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * What can be changed under the image, one at a time. `open` is its number in what is
 * open on the screen, here and in the game (`UiOpen`, VRCamSpec.Dials and OpenMode).
 */
enum class Knob(@param:StringRes val title: Int, val param: String, val open: Int?, val scale: Scale) {
    Mode(R.string.mode, "Mode", 7, Scale(3, emptyList())),
    // "1/1000" and the next ones need more room.
    Shutter(R.string.shutter_speed, "Shutter", 2, every(Notation.shutters, 16.dp)),
    Aperture(R.string.aperture, "Aperture", 3, every(Notation.apertures)),
    Iso(R.string.iso, "ISO", 4, every(Notation.isos)),
    Bias(R.string.compensation, "EVComp", 5, every(List(19) { Notation.stops((it - 9) / 3f) })),
    Zoom(R.string.zoom, "Zoom", 1, Scale(
        60, listOf(16, 20, 24, 28, 35, 50, 70, 85, 105, 135, 200).map { Notation.zoom(it.toFloat()) * 60 to "$it" }, stops = false,
    )),
    Focus(R.string.focus, "Focus", 6, Scale(
        100, listOf(0.25f to "0.25 m", 0.3f to "0.3", 0.4f to "0.4", 0.5f to "0.5", 0.7f to "0.7", 1f to "1 m", 1.5f to "1.5", 2f to "2", 4f to "4", 10f to "10")
            .map { (meters, text) -> (1 - 1 / (4 * meters)) * 100 to text } + (100f to "∞"), stops = false,
    )),
    /** In the settings. */
    Light(R.string.scene_light, "SceneEV", null, every(List(37) { "${4 + it / 3}" })),
}

/** A notch for each value, with the whole stops written. */
private fun every(values: List<String>, gap: Dp = 13.dp) =
    Scale(values.size - 1, values.withIndex().filter { it.index % 3 == 0 }.map { it.index.toFloat() to it.value }, gap = gap)

/**
 * The settings of the camera as they are now, wherever each one comes from. The
 * game may not have said one yet: then it is the one the camera shows.
 */
class Now(private val values: Map<String, Any>, private val live: Live?) {
    fun flag(name: String) = values[name] as? Boolean ?: when (name) {
        "AutoISO" -> live?.autoIso == true
        "Selfie" -> live?.selfie == true
        else -> false
    }

    val mode = (values["Mode"] as? Number)?.toInt() ?: live?.mode ?: 1
    val af = (values["AFMode"] as? Number)?.toInt() ?: live?.af ?: 0
    private val shutterAuto = mode == 0 || mode == 1
    private val apertureAuto = mode == 0 || mode == 2
    private val isoAuto = flag("AutoISO")

    fun auto(knob: Knob) = when (knob) {
        Knob.Shutter -> shutterAuto
        Knob.Aperture -> apertureAuto
        Knob.Iso -> isoAuto
        Knob.Focus -> af != 2
        else -> false
    }

    /** In notches of its dial. */
    fun at(knob: Knob): Float {
        val said = (values[knob.param] as? Number)?.toFloat()?.times(knob.scale.steps)
        if (said != null && !(auto(knob) && live != null)) return if (knob.scale.stops) said.roundToInt().toFloat() else said
        return when (knob) {
            Knob.Mode -> mode.toFloat()
            Knob.Shutter -> live?.shutter?.toFloat() ?: 36f
            Knob.Aperture -> (live?.aperture ?: 12) - 3f
            Knob.Iso -> live?.iso?.toFloat() ?: 3f
            Knob.Bias -> (live?.bias ?: 0f) * 3 + 9
            Knob.Zoom -> Notation.zoom(live?.focal ?: 50f) * knob.scale.steps
            // The distance the camera found, on the scale of the hand.
            Knob.Focus -> ((1 - 1 / (4 * (live?.focus ?: 0.5f).coerceAtLeast(0.25f))) * 100).coerceIn(0f, 100f)
            Knob.Light -> 24f
        }
    }

    fun text(knob: Knob): String {
        val i = at(knob).roundToInt()
        return when (knob) {
            Knob.Mode -> "PASM"[mode.coerceIn(0, 3)].toString()
            Knob.Shutter -> Notation.shutter(i)
            Knob.Aperture -> "f/" + Notation.aperture(i + 3)
            Knob.Iso -> "ISO " + Notation.iso(i)
            // By hand there is nothing to compensate: it says how far it is.
            Knob.Bias -> Notation.stops(if (metered) live?.meter ?: 0f else (i - 9) / 3f)
            Knob.Zoom -> Notation.millimeters(Notation.focal(at(knob) / knob.scale.steps)) + " mm"
            Knob.Focus -> if (auto(knob)) Notation.distance(live?.focus ?: Float.NaN) else Notation.distance(Notation.focused(at(knob) / knob.scale.steps))
            Knob.Light -> "%.1f EV".format(java.util.Locale.ROOT, 4 + i / 3f)
        }
    }

    /** Everything is by hand: the camera only measures. */
    val metered = mode == 3 && !isoAuto
    val wrong = metered && abs(live?.meter ?: 0f) >= 1

    /** The mode in which one of the two is, or is not, for the camera to decide. */
    fun modeWith(knob: Knob, auto: Boolean): Int {
        val shutter = if (knob == Knob.Shutter) auto else shutterAuto
        val aperture = if (knob == Knob.Aperture) auto else apertureAuto
        return if (shutter && aperture) 0 else if (shutter) 1 else if (aperture) 2 else 3
    }
}

/** Leaves a value for the camera to decide, or takes it from where the camera has it. */
private fun Phone.leave(knob: Knob, auto: Boolean, now: Now) {
    if (!auto) set(knob.param, now.at(knob) / knob.scale.steps)
    when (knob) {
        Knob.Shutter, Knob.Aperture -> set("Mode", now.modeWith(knob, auto))
        Knob.Iso -> set("AutoISO", auto)
        Knob.Focus -> set("AFMode", if (auto) 0 else 2)
        else -> {}
    }
}

@Composable
fun now(phone: Phone): Now {
    val values by phone.values.collectAsState()
    val live by phone.live.collectAsState()
    return Now(values, live)
}

/** The line under the image, along the short side of the phone: what the photo will be taken with. */
@Composable
fun InfoLine(phone: Phone, chosen: Knob?, turn: Float, onChoose: (Knob?) -> Unit, modifier: Modifier = Modifier) {
    val now = now(phone)
    // With the phone lying down what it says goes across the line: "ISO 12800" has to fit in its height.
    val across = abs(sin(Math.toRadians(turn.toDouble()))) > 0.7
    val roomy = LocalWindowInfo.current.containerDpSize.width / LocalDensity.current.fontScale >= 400.dp
    Row(modifier.fillMaxWidth().height(64.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
        for (knob in listOf(Knob.Shutter, Knob.Aperture, Knob.Iso, Knob.Bias, Knob.Zoom, Knob.Focus)) {
            val name = stringResource(knob.title)
            val text = now.text(knob)
            val color = when {
                knob == chosen -> Ink.Accent
                knob == Knob.Bias && now.wrong -> Ink.Warn
                // Gray is what the camera decides; white, what was chosen.
                now.auto(knob) || knob == Knob.Bias && now.metered -> Ink.Muted
                else -> Ink.Text
            }
            Box(
                Modifier
                    .fillMaxHeight()
                    .widthIn(min = 52.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .clickable(role = Role.Button) { onChoose(knob.takeIf { it != chosen }) }
                    .semantics { contentDescription = "$name, $text" }
                    .padding(horizontal = 3.dp),
                Alignment.Center,
            ) { Words(text, Modifier.graphicsLayer { rotationZ = turn }, if (across || !roomy) Type.Small else Type.Value, color, lines = 1) }
        }
    }
}

/** The dial of what was touched, over the foot of the image. */
@Composable
fun KnobPanel(phone: Phone, knob: Knob, modifier: Modifier = Modifier) {
    val now = now(phone)
    Column(
        modifier
            .fillMaxWidth()
            .background(Brush.verticalGradient(listOf(Color.Transparent, Ink.Back.copy(alpha = 0.82f), Ink.Back.copy(alpha = 0.92f))))
            .padding(start = 20.dp, end = 20.dp, top = 28.dp, bottom = 6.dp),
        Arrangement.spacedBy(4.dp),
    ) {
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                val title = if (knob == Knob.Focus) listOf(R.string.af_single, R.string.af_continuous, R.string.af_manual)[now.af.coerceIn(0, 2)] else knob.title
                Words(stringResource(title), style = Type.Small, color = Ink.Muted)
                if (knob == Knob.Mode) {
                    Words(stringResource(listOf(R.string.mode_p, R.string.mode_a, R.string.mode_s, R.string.mode_m)[now.mode.coerceIn(0, 3)]), style = Type.Head)
                } else {
                    Words(now.text(knob), style = Type.Large, lines = 1)
                }
            }
            when (knob) {
                Knob.Mode -> Choice(listOf(0 to "P", 1 to "A", 2 to "S", 3 to "M"), now.mode) { phone.set("Mode", it) }
                Knob.Focus -> Choice(listOf(0 to "AF-S", 1 to "AF-C", 2 to "MF"), now.af) {
                    if (it == 2 && now.af != 2) phone.leave(knob, false, now) else phone.set("AFMode", it)
                }
                Knob.Shutter, Knob.Aperture, Knob.Iso -> Choice(listOf(true to stringResource(R.string.auto)), now.auto(knob)) {
                    phone.leave(knob, !now.auto(knob), now)
                }
                else -> {}
            }
        }
        if (knob != Knob.Mode && !(knob == Knob.Bias && now.metered)) {
            Dial(
                knob.scale, now.at(knob), stringResource(knob.title), now.text(knob),
                onNotch = phone.buzz::notch,
                onTurn = { to ->
                    // Turning it is already saying that it is by hand.
                    if (now.auto(knob)) phone.leave(knob, false, now)
                    phone.set(knob.param, to / knob.scale.steps)
                },
            )
        }
    }
}
