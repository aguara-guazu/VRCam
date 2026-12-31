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
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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

/**
 * The phone is the camera. Everything is fixed to its body, as in the camera of any phone, and
 * only the signs turn: standing up, the shutter is at the foot; lying down, at one end.
 */
@Composable
fun CameraScreen(phone: Phone, act: Act) {
    val choices by phone.settings.choices.collectAsState()
    val status by phone.status.collectAsState()
    val turn = upright(phone)
    val quarters by phone.upright.collectAsState()
    val open by phone.open.collectAsState()
    val knob = Knob.entries.firstOrNull { it.open == open }
    val turnTo = { to: Knob? -> phone.open(to?.open ?: Phone.NOTHING) }
    var stick by rememberSaveable { mutableStateOf<Boolean?>(null) }
    // With a headset, the place of the phone is what counts.
    val loose = status?.run { on && !exact } == true
    val sticky = loose && stick ?: (status?.headset == false)
    val attention = attention(phone, act)
    val now = now(phone)
    BackHandler(knob != null) { turnTo(null) }
    // The camera in the game shows on its screen what is seen here.
    val on = status?.on == true
    val say = attention?.say ?: 0
    LaunchedEffect(on, quarters) { if (on) phone.show("UiTurn", quarters + 1) }
    LaunchedEffect(on, say) { if (on) phone.show("UiSay", say) }
    val moves = if (!loose) 0 else if (sticky) MOVE_STICK else MOVE_BUTTONS
    LaunchedEffect(on, moves) { if (on) phone.show("UiMove", moves) }
    val asked = (phone.values.collectAsState().value["UiMove"] as? Number)?.toInt()
    LaunchedEffect(asked) {
        if (!loose || asked == moves) return@LaunchedEffect
        when (asked) {
            MOVE_BUTTONS, MOVE_STICK -> stick = asked == MOVE_STICK
            MOVE_CENTER -> {
                phone.recenter()
                phone.show("UiMove", moves)
            }
        }
    }

    Column(
        Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Vertical)).padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        val less = @Composable { SettingsRail(phone, knob, turn, { phone.open(Phone.SETTINGS) }, turnTo) }
        val more = @Composable { ShutterRail(phone, turn, loose, sticky, { stick = !sticky }, { phone.open(Phone.PHOTOS) }) }
        // Lying down with its top edge at the left, the foot is at the right: who asked for the button at the left has it at the other end.
        val swapped = choices.left && quarters == 1
        if (swapped) more() else less()
        Box(Modifier.weight(1f), Alignment.Center) {
            Box(
                Modifier.aspectRatio(1 / 1.5f).onGloballyPositioned {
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
                    // Who made it, if that was asked and there is nothing else to say.
                    val credits = Attention(stringResource(R.string.credits_by), stringResource(R.string.credits_at)).takeIf { now.flag("Credits") }
                    (attention ?: credits)?.let { Banner(it, Modifier.align(Alignment.TopCenter).padding(12.dp)) }
                    knob?.let { KnobPanel(phone, it, Modifier.align(Alignment.BottomCenter)) }
                }
            }
        }
        InfoLine(phone, knob, turn, turnTo)
        if (swapped) less() else more()
    }
}

/** What moves the camera without a headset, for the one in the game (`UiMove`): VRCamSpec.MoveCenter. */
private const val MOVE_BUTTONS = 1
private const val MOVE_STICK = 2
private const val MOVE_CENTER = 3

@Composable
private fun SettingsRail(phone: Phone, knob: Knob?, turn: Float, onSettings: () -> Unit, onKnob: (Knob?) -> Unit) {
    val now = now(phone)
    val choices by phone.settings.choices.collectAsState()
    Row(Modifier.fillMaxWidth().height(52.dp).padding(horizontal = 8.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        RoundButton(R.drawable.ic_peaking, stringResource(R.string.peaking), turn = turn, on = now.flag("Peaking")) { phone.set("Peaking", !now.flag("Peaking")) }
        RoundButton(R.drawable.ic_selfie, stringResource(R.string.selfie), turn = turn, on = now.flag("Selfie")) { phone.set("Selfie", !now.flag("Selfie")) }
        RoundButton(
            stringResource(R.string.self_timer), turn = turn, on = choices.timer > 0,
            onClick = { phone.prefer { copy(timer = TIMERS[(TIMERS.indexOf(timer) + 1) % TIMERS.size]) } },
        ) {
            if (choices.timer == 0) Sign(R.drawable.ic_timer_off, color = it) else Words("${choices.timer}\"", style = Type.Head, color = it)
        }
        RoundButton(stringResource(R.string.mode), turn = turn, on = knob == Knob.Mode, onClick = { onKnob(Knob.Mode.takeIf { knob != it }) }) {
            Words(now.text(Knob.Mode), style = Type.Large, color = it)
        }
        RoundButton(R.drawable.ic_settings, stringResource(R.string.settings), turn = turn, onClick = onSettings)
    }
}

@Composable
private fun ShutterRail(phone: Phone, turn: Float, loose: Boolean, sticky: Boolean, onStick: () -> Unit, onPhotos: () -> Unit) {
    Row(Modifier.fillMaxWidth().height(100.dp).padding(horizontal = 12.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Box(Modifier.size(100.dp, 72.dp), Alignment.Center) { LastPhoto(phone, turn, onPhotos) }
        Shutter(phone)
        Row(Modifier.size(100.dp, 72.dp), Arrangement.Center, Alignment.CenterVertically) {
            if (loose) {
                RoundButton(R.drawable.ic_move, stringResource(R.string.stick), turn = turn, on = sticky, onClick = onStick)
                RoundButton(R.drawable.ic_center, stringResource(R.string.recenter), turn = turn, onClick = phone::recenter)
            }
        }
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
