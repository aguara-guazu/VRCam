package app.vrcam.phone.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.animateOffsetAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import app.vrcam.phone.space.Grip
import app.vrcam.phone.space.V3
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

/** Touching the image: focus there, follow what is there, and the zoom with two fingers. */
@Composable
fun Touch(phone: Phone, modifier: Modifier = Modifier) {
    val now = now(phone)
    val byHand by rememberUpdatedState(now.af == 2)
    var zoom by remember { mutableFloatStateOf(0f) }
    Box(
        modifier
            .fillMaxSize()
            .pointerInput(Unit) {
                awaitEachGesture {
                    // The zoom starts from where the camera has it.
                    awaitFirstDown(requireUnconsumed = false)
                    zoom = phone.real("Zoom", 0.45f)
                }
            }
            .pointerInput(Unit) {
                detectTransformGestures { _, _, by, _ ->
                    if (by == 1f) return@detectTransformGestures
                    zoom = app.vrcam.phone.Notation.pinched(zoom, by)
                    phone.set("Zoom", zoom)
                }
            }
            .pointerInput(Unit) {
                fun focus(at: Offset, follow: Boolean) {
                    val (x, y) = Grip.toImage(at.x / size.width, at.y / size.height, phone.portal.quarters)
                    if (!byHand) phone.focus(x, y, follow)
                }
                detectTapGestures(onTap = { focus(it, false) }, onLongPress = { focus(it, true) })
            },
    )
}

@Composable
fun Grid(modifier: Modifier = Modifier) {
    Canvas(modifier.fillMaxSize()) {
        val color = Color.White.copy(alpha = 0.32f)
        for (part in listOf(1 / 3f, 2 / 3f)) {
            drawLine(color, Offset(size.width * part, 0f), Offset(size.width * part, size.height), 1.dp.toPx())
            drawLine(color, Offset(0f, size.height * part), Offset(size.width, size.height * part), 1.dp.toPx())
        }
    }
}

/** Where the camera focuses: green when it has it. */
@Composable
fun FocusFrame(phone: Phone, modifier: Modifier = Modifier) {
    val live = phone.live.collectAsState().value ?: return
    if (live.af == 2) return
    // A selfie is seen as in a mirror.
    val (x, y) = Grip.toScreen(if (live.selfie) 1 - live.x else live.x, live.y, phone.portal.quarters)
    val at by animateOffsetAsState(Offset(x, y), tween(if (live.following) 60 else 160), label = "at")
    val color by animateColorAsState(
        when {
            live.locked -> Ink.Good
            live.following && live.inSight -> Ink.Accent
            else -> Color.White.copy(alpha = 0.8f)
        },
        label = "color",
    )
    val tight by animateFloatAsState(if (live.locked) 0.86f else 1f, label = "tight")
    Canvas(modifier.fillMaxSize()) {
        val middle = Offset(at.x * size.width, at.y * size.height)
        val half = 26.dp.toPx() * tight
        val arm = 9.dp.toPx()
        for (x in listOf(-1f, 1f)) for (y in listOf(-1f, 1f)) {
            val corner = middle + Offset(x * half, y * half)
            drawLine(color, corner, corner - Offset(x * arm, 0f), 2.dp.toPx(), StrokeCap.Round)
            drawLine(color, corner, corner - Offset(0f, y * arm), 2.dp.toPx(), StrokeCap.Round)
        }
        if (live.following) drawCircle(color, 2.5.dp.toPx(), middle)
    }
}

/** The horizon, with respect to the closest side of the phone. */
@Composable
fun Level(phone: Phone, modifier: Modifier = Modifier) {
    var lean by remember { mutableFloatStateOf(Float.NaN) }
    var side by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(Unit) {
        while (true) {
            withFrameNanos {}
            val up = phone.motion?.pose?.turn?.inverse()?.rotate(V3.UP)
            // Straight down there is no horizon.
            if (up == null || hypot(up.x, up.y) < 0.35) {
                lean = Float.NaN
                continue
            }
            val angle = Math.toDegrees(atan2(up.x, up.y)).toFloat() + phone.portal.quarters * 90
            side = (angle / 90).roundToInt() * 90f
            lean = angle - side
        }
    }
    Canvas(modifier.fillMaxSize()) {
        if (lean.isNaN()) return@Canvas
        val good = abs(lean) < 0.6f
        val color = if (good) Ink.Good else Color.White.copy(alpha = 0.75f)
        val (near, far) = 34.dp.toPx() to 70.dp.toPx()
        val line = 1.5.dp.toPx()
        rotate(side) {
            for (x in listOf(-1f, 1f)) drawLine(color, center + Offset(x * (far + 6.dp.toPx()), 0f), center + Offset(x * (far + 16.dp.toPx()), 0f), line)
        }
        rotate(side + if (good) 0f else lean) {
            for (x in listOf(-1f, 1f)) drawLine(color, center + Offset(x * near, 0f), center + Offset(x * far, 0f), line)
        }
    }
}

/** The curtain of the shutter: a blink when the photo is taken. */
@Composable
fun Curtain(phone: Phone, modifier: Modifier = Modifier) {
    val exposing = phone.live.collectAsState().value?.exposing == true
    val dark = remember { Animatable(0f) }
    LaunchedEffect(exposing) {
        if (exposing) dark.snapTo(1f) else dark.animateTo(0f, tween(180))
    }
    Box(modifier.fillMaxSize().graphicsLayer { alpha = dark.value }.background(Ink.Back))
}

/** The seconds left for the self-timer. */
@Composable
fun Count(phone: Phone, turn: Float, modifier: Modifier = Modifier) {
    val left = phone.counting.collectAsState().value ?: return
    val size = remember(left) { Animatable(1.35f) }
    LaunchedEffect(left) { size.animateTo(1f, tween(350)) }
    Box(modifier.fillMaxSize(), Alignment.Center) {
        val letters = with(LocalDensity.current) { 96.dp.toSp() }
        Words(
            "$left",
            Modifier.graphicsLayer {
                rotationZ = turn
                scaleX = size.value
                scaleY = size.value
            },
            Type.Large.copy(fontSize = letters, lineHeight = letters), Color.White.copy(alpha = 0.92f),
        )
    }
}

/**
 * To go farther than the room: forward, back and to the sides, as seen from
 * the camera, and two buttons to go up and down.
 */
@Composable
fun Stick(phone: Phone, modifier: Modifier = Modifier) {
    var lean by remember { mutableStateOf(Offset.Zero) }
    var lift by remember { mutableFloatStateOf(0f) }
    val moving = lean != Offset.Zero || lift != 0f
    LaunchedEffect(moving) {
        while (moving) {
            // Slow near the middle.
            phone.travel(lean.x * abs(lean.x), lift, -lean.y * abs(lean.y))
            delay(40)
        }
        phone.travel(0f, 0f, 0f)
    }
    val name = stringResource(R.string.stick)
    Row(modifier, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Canvas(
            Modifier
                .size(112.dp)
                .semantics { contentDescription = name }
                .pointerInput(Unit) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        fun lean(to: Offset) {
                            val reach = size.width / 2f - KNOB.toPx()
                            val off = (to - Offset(size.width / 2f, size.height / 2f)) / reach
                            lean = if (off.getDistance() > 1) off / off.getDistance() else off
                        }
                        down.consume()
                        lean(down.position)
                        drag(down.id) {
                            it.consume()
                            lean(it.position)
                        }
                        lean = Offset.Zero
                    }
                },
        ) {
            drawCircle(Ink.Back.copy(alpha = 0.45f))
            drawCircle(Color.White.copy(alpha = 0.5f), size.width / 2 - 1.dp.toPx(), style = Stroke(1.5.dp.toPx()))
            drawCircle(if (lean == Offset.Zero) Color.White.copy(alpha = 0.85f) else Ink.Accent, KNOB.toPx(), center + lean * (size.width / 2 - KNOB.toPx()))
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Lift(R.string.up, 1f) { lift = it }
            Lift(R.string.down, -1f) { lift = it }
        }
    }
}

private val KNOB = 22.dp

@Composable
private fun Lift(label: Int, way: Float, onHold: (Float) -> Unit) {
    val name = stringResource(label)
    var held by remember { mutableStateOf(false) }
    Canvas(
        Modifier
            .size(48.dp)
            .clip(CircleShape)
            .semantics { contentDescription = name }
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown().consume()
                    held = true
                    onHold(way)
                    waitForUpOrCancellation()
                    held = false
                    onHold(0f)
                }
            },
    ) {
        drawCircle(Ink.Back.copy(alpha = 0.45f))
        val color = if (held) Ink.Accent else Color.White.copy(alpha = 0.85f)
        val arm = 7.dp.toPx()
        val tip = center - Offset(0f, way * arm / 2)
        for (x in listOf(-1f, 1f)) drawLine(color, tip, tip + Offset(x * arm, way * arm), 2.5.dp.toPx(), StrokeCap.Round)
    }
}
