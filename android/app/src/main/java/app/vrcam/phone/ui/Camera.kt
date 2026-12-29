package app.vrcam.phone.ui

import android.graphics.Rect
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import app.vrcam.phone.Settings.Companion.TIMERS
import kotlin.math.roundToInt

/** Degrees the signs are turned to be read upright, by the shortest way. */
@Composable
fun upright(phone: Phone): Float {
    val quarters by phone.upright.collectAsState()
    var goal by remember { mutableFloatStateOf(quarters * 90f) }
    LaunchedEffect(quarters) {
        val off = (quarters * 90f - goal).mod(360f)
        goal += if (off > 180) off - 360 else off
    }
    val turn by animateFloatAsState(goal, tween(260), label = "turn")
    return turn
}

/** The phone is the camera. */
@Composable
fun CameraScreen(phone: Phone, act: Act, onSettings: () -> Unit, onPhotos: () -> Unit) {
    val choices by phone.settings.choices.collectAsState()
    val status by phone.status.collectAsState()
    val turn = upright(phone)
    val quarters by phone.upright.collectAsState()
    var knob by rememberSaveable { mutableStateOf<Knob?>(null) }
    var stick by rememberSaveable { mutableStateOf<Boolean?>(null) }
    // With a headset, the place of the phone is what counts.
    val loose = status?.run { on && !exact } == true
    val sticky = loose && stick ?: (status?.headset == false)
    val attention = attention(phone, act)
    BackHandler(knob != null) { knob = null }
    // What is open here is what the slider moves in the game, and the other way round.
    val on = status?.on == true
    LaunchedEffect(knob, on) { if (on) knob?.target?.let { phone.show("UiTarget", it) } }
    val target = (phone.values.collectAsState().value["UiTarget"] as? Number)?.toInt()
    LaunchedEffect(target) { if (on && knob?.target != null) Knob.entries.firstOrNull { it.target == target }?.let { knob = it } }

    Row(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).padding(horizontal = 6.dp)) {
        val less = @Composable { SettingsRail(phone, knob, turn, onSettings, { knob = it }) }
        val more = @Composable { ShutterRail(phone, turn, loose, sticky, { stick = !sticky }, onPhotos) }
        if (choices.left) more() else less()
        Column(Modifier.weight(1f).fillMaxHeight(), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.weight(1f).padding(top = 6.dp), Alignment.Center) {
                Box(
                    Modifier.aspectRatio(1.5f).onGloballyPositioned {
                        val at = it.boundsInWindow()
                        phone.portal.frame = Rect(at.left.roundToInt(), at.top.roundToInt(), at.right.roundToInt(), at.bottom.roundToInt())
                    },
                ) {
                    Touch(phone)
                    if (choices.grid) Grid()
                    if (attention == null) {
                        if (choices.level) Level(phone)
                        FocusFrame(phone)
                    }
                    Curtain(phone)
                    Count(phone, turn)
                    Upright(quarters) {
                        // They would be one over the other.
                        androidx.compose.animation.AnimatedVisibility(sticky && knob == null, Modifier.align(Alignment.BottomStart).padding(12.dp), fadeIn(), fadeOut()) {
                            Stick(phone)
                        }
                        if (attention != null) Banner(attention, Modifier.align(Alignment.TopCenter).padding(12.dp))
                        knob?.let { KnobPanel(phone, it, Modifier.align(Alignment.BottomCenter)) }
                    }
                }
            }
            InfoLine(phone, knob, turn, { knob = it })
        }
        if (choices.left) less() else more()
    }
}

@Composable
private fun SettingsRail(phone: Phone, knob: Knob?, turn: Float, onSettings: () -> Unit, onKnob: (Knob?) -> Unit) {
    val now = now(phone)
    val choices by phone.settings.choices.collectAsState()
    Column(Modifier.width(56.dp).fillMaxHeight().padding(vertical = 8.dp), Arrangement.SpaceBetween, Alignment.CenterHorizontally) {
        RoundButton(R.drawable.ic_settings, stringResource(R.string.settings), turn = turn, onClick = onSettings)
        RoundButton(stringResource(R.string.mode), turn = turn, on = knob == Knob.Mode, onClick = { onKnob(Knob.Mode.takeIf { knob != it }) }) {
            Words(now.text(Knob.Mode), style = Type.Large, color = it)
        }
        RoundButton(
            stringResource(R.string.self_timer), turn = turn, on = choices.timer > 0,
            onClick = { phone.prefer { copy(timer = TIMERS[(TIMERS.indexOf(timer) + 1) % TIMERS.size]) } },
        ) {
            if (choices.timer == 0) Sign(R.drawable.ic_timer_off, color = it) else Words("${choices.timer}\"", style = Type.Head, color = it)
        }
        RoundButton(R.drawable.ic_selfie, stringResource(R.string.selfie), turn = turn, on = now.flag("Selfie")) { phone.set("Selfie", !now.flag("Selfie")) }
        RoundButton(R.drawable.ic_peaking, stringResource(R.string.peaking), turn = turn, on = now.flag("Peaking")) { phone.set("Peaking", !now.flag("Peaking")) }
    }
}

@Composable
private fun ShutterRail(phone: Phone, turn: Float, loose: Boolean, sticky: Boolean, onStick: () -> Unit, onPhotos: () -> Unit) {
    Column(Modifier.width(100.dp).fillMaxHeight().padding(vertical = 8.dp), Arrangement.SpaceBetween, Alignment.CenterHorizontally) {
        Row(Modifier.size(100.dp, 72.dp), Arrangement.Center, Alignment.CenterVertically) {
            if (loose) {
                RoundButton(R.drawable.ic_center, stringResource(R.string.recenter), turn = turn, onClick = phone::recenter)
                RoundButton(R.drawable.ic_move, stringResource(R.string.stick), turn = turn, on = sticky, onClick = onStick)
            }
        }
        Shutter(phone)
        LastPhoto(phone, turn, onPhotos)
    }
}

/** Touching it focuses; letting go of it shoots; sliding the finger out of it does neither. */
@Composable
private fun Shutter(phone: Phone) {
    val live by phone.live.collectAsState()
    val counting by phone.counting.collectAsState()
    var held by remember { mutableStateOf(false) }
    val name = stringResource(R.string.shoot)
    val size by animateFloatAsState(if (held) 0.88f else 1f, tween(90), label = "size")
    val ring by animateColorAsState(if (live?.locked == true) Ink.Good else Ink.Text, label = "ring")
    val face by animateColorAsState(if (counting != null) Ink.Accent else Ink.Text, label = "face")
    Box(
        Modifier
            .size(84.dp)
            .semantics {
                contentDescription = name
                role = Role.Button
                onClick { phone.shoot(); true }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown().consume()
                    held = true
                    phone.half(true)
                    val up = waitForUpOrCancellation()
                    held = false
                    if (up != null) {
                        up.consume()
                        phone.shoot()
                    } else {
                        phone.half(false)
                    }
                }
            }
            .drawBehind {
                val line = 3.5.dp.toPx()
                drawCircle(ring, this.size.width / 2 - line, style = Stroke(line))
                drawCircle(face, (this.size.width / 2 - 3 * line) * size)
            },
    )
}

@Composable
private fun LastPhoto(phone: Phone, turn: Float, onOpen: () -> Unit) {
    val shots by phone.shots.collectAsState()
    val reading by phone.reading.collectAsState()
    val name = stringResource(R.string.last_photo)
    val busy = stringResource(R.string.reading)
    Ring(
        reading ?: 0f,
        Modifier
            .size(72.dp)
            .graphicsLayer { alpha = if (reading == null && shots.isEmpty()) 0f else 1f }
            .semantics { if (reading != null) stateDescription = busy },
        width = 3.dp, rest = if (reading == null) Color.Transparent else Ink.Line,
    ) {
        val small = shots.firstOrNull()?.small
        AnimatedVisibility(small != null, enter = fadeIn(), exit = fadeOut()) {
            if (small == null) return@AnimatedVisibility
            Image(
                small.asImageBitmap(), name,
                Modifier
                    .size(52.dp)
                    .graphicsLayer { rotationZ = turn }
                    .clip(RoundedCornerShape(10.dp))
                    .border(1.dp, Ink.Line, RoundedCornerShape(10.dp))
                    .clickable(role = Role.Button, onClick = onOpen),
                contentScale = ContentScale.Crop,
            )
        }
    }
}
