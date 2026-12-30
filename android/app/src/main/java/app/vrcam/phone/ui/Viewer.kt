package app.vrcam.phone.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import app.vrcam.phone.Shot

/** The photos of today, the last one first. */
@Composable
fun Viewer(phone: Phone, act: Act, onClose: () -> Unit) {
    BackHandler(onBack = onClose)
    val shots by phone.shots.collectAsState()
    if (shots.isEmpty()) {
        LaunchedEffect(Unit) { onClose() }
        return
    }
    val pages = rememberPagerState { shots.size }
    var close by remember { mutableStateOf(false) }
    val quarters by phone.upright.collectAsState()
    val shot = shots[pages.settledPage.coerceIn(shots.indices)]
    // Whole, it weighs some megabytes: only the ones that are looked at.
    LaunchedEffect(shot.number, shot.available) { phone.fetch(shot.number) }

    // A photo taken with the phone standing up is seen whole without turning it.
    Upright(quarters, Modifier.background(Ink.Back).windowInsetsPadding(WindowInsets.displayCutout)) { place ->
        val standing = place.standing
        val about = @Composable { modifier: Modifier ->
            Column(modifier) {
                Words(shot.caption, style = Type.Value, lines = 1)
                val state = when {
                    !shot.available -> stringResource(R.string.photo_waiting)
                    shot.whole == null -> stringResource(R.string.photo_coming)
                    shot.kept != null -> "${shot.width} × ${shot.height} · ${stringResource(R.string.photo_saved)}"
                    else -> "${shot.width} × ${shot.height}"
                }
                Words(state, style = Type.Small, color = Ink.Muted, lines = 1)
            }
        }
        val shade = listOf(Ink.Back.copy(alpha = 0.8f), Color.Transparent)
        HorizontalPager(pages, Modifier.fillMaxSize(), key = { shots[it].number }, userScrollEnabled = !close) { page ->
            Photo(shots[page], page == pages.settledPage, standing) { close = it }
        }
        Row(
            Modifier
                .align(Alignment.TopCenter)
                .fillMaxWidth()
                .background(Brush.verticalGradient(shade))
                .padding(horizontal = 12.dp, vertical = 8.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            RoundButton(R.drawable.ic_back, stringResource(R.string.back), onClick = onClose)
            // Between the buttons there is only room for it with the phone lying down.
            if (standing) Spacer(Modifier.weight(1f)) else about(Modifier.weight(1f))
            if (shot.whole != null) {
                if (shot.kept == null) {
                    RoundButton(R.drawable.ic_save, stringResource(R.string.photo_save)) { phone.keep(shot.number) {} }
                } else {
                    Sign(R.drawable.ic_check, Modifier.padding(13.dp), color = Ink.Good)
                }
                RoundButton(R.drawable.ic_share, stringResource(R.string.photo_share)) { phone.share(shot.number, act::open) }
            }
        }
        if (standing) {
            about(
                Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .background(Brush.verticalGradient(shade.reversed()))
                    .padding(horizontal = 24.dp, vertical = 16.dp),
            )
        }
    }
}

/** Two fingers bring it closer, and two touches; then it is dragged. */
@Composable
private fun Photo(shot: Shot, current: Boolean, standing: Boolean, onClose: (Boolean) -> Unit) {
    var size by remember(shot.number, standing) { mutableFloatStateOf(1f) }
    var at by remember(shot.number, standing) { mutableStateOf(Offset.Zero) }
    LaunchedEffect(current) {
        if (!current) {
            size = 1f
            at = Offset.Zero
        }
    }
    LaunchedEffect(size > 1f, current) { if (current) onClose(size > 1f) }
    val picture = shot.whole ?: shot.small
    Box(
        Modifier
            .fillMaxSize()
            .clipToBounds()
            .pointerInput(shot.number, standing) {
                awaitEachGesture {
                    val middle = Offset(this.size.width / 2f, this.size.height / 2f)
                    fun put(scale: Float, to: Offset) {
                        val reach = middle * (scale - 1)
                        size = scale
                        at = Offset(to.x.coerceIn(-reach.x, reach.x), to.y.coerceIn(-reach.y, reach.y))
                    }
                    awaitFirstDown(requireUnconsumed = false)
                    do {
                        val event = awaitPointerEvent()
                        val fingers = event.changes.count { it.pressed }
                        if (fingers > 1 || size > 1f) {
                            val scale = (size * event.calculateZoom()).coerceIn(1f, 8f)
                            val center = event.calculateCentroid(useCurrent = true)
                            val from = if (center == Offset.Unspecified) Offset.Zero else center - middle
                            // What is between the fingers stays there.
                            put(scale, from - (from - at) * (scale / size) + event.calculatePan())
                            event.changes.forEach { it.consume() }
                        }
                    } while (event.changes.any { it.pressed })
                }
            }
            .pointerInput(shot.number, standing) {
                detectTapGestures(onDoubleTap = {
                    val middle = Offset(this.size.width / 2f, this.size.height / 2f)
                    if (size > 1f) {
                        size = 1f
                        at = Offset.Zero
                    } else {
                        size = 3f
                        at = (middle - it) * 2f
                    }
                })
            },
        Alignment.Center,
    ) {
        if (picture != null) {
            Image(
                picture.asImageBitmap(), shot.caption,
                Modifier.fillMaxSize().graphicsLayer {
                    scaleX = size
                    scaleY = size
                    translationX = at.x
                    translationY = at.y
                },
                contentScale = ContentScale.Fit,
            )
        }
    }
}
