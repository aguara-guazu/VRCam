package app.vrcam.phone.ui

import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.vrcam.phone.Ar
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import app.vrcam.phone.Screen
import app.vrcam.phone.video.Portal
import kotlinx.coroutines.delay

@Composable
fun App(phone: Phone, act: Act) = Theme {
    val screen by phone.screen.collectAsState()
    val open by phone.open.collectAsState()
    val shots by phone.shots.collectAsState()
    // Only once it is needed: the app does not use it otherwise.
    val ar by phone.ar.collectAsState()
    val quarters by phone.upright.collectAsState()
    LaunchedEffect(ar) { if (ar == Ar.Checking) act.checkAr() }
    Box(Modifier.fillMaxSize().background(Ink.Back)) {
        Hole(phone.portal)
        AnimatedContent(screen, transitionSpec = { fadeIn(tween(220, 120)) togetherWith fadeOut(tween(120)) }, label = "screen") {
            // The camera is as its body is, with its signs turned; the rest is laid out as it is read.
            if (it == Screen.Camera) CameraScreen(phone, act) else Upright(quarters) { place ->
                when (it) {
                    Screen.Connect -> ConnectScreen(phone, act, place)
                    Screen.Prepare -> PrepareScreen(phone, act, place)
                    else -> PlaceScreen(phone, place, leaving = screen != it)
                }
            }
        }
        Upright(quarters) { place ->
            androidx.compose.animation.AnimatedVisibility(
                open == Phone.SETTINGS && screen == Screen.Camera, enter = slideInHorizontally { -it / 3 } + fadeIn(), exit = slideOutHorizontally { -it / 3 } + fadeOut(),
            ) { Preferences(phone, place) { phone.open(Phone.NOTHING) } }
        }
        // The camera in the game may have one to look at that never got here.
        AnimatedVisibility(open == Phone.PHOTOS && shots.isNotEmpty() && screen == Screen.Camera, enter = fadeIn(), exit = fadeOut()) {
            Viewer(phone, act) { phone.open(Phone.NOTHING) }
        }
        Upright(quarters) { place ->
            // Standing up, what is touched is at the bottom: over it, or away from it.
            val low = !place.standing || screen == Screen.Camera
            Said(phone, Modifier.align(if (low) Alignment.BottomCenter else Alignment.TopCenter).windowInsetsPadding(place.cutout).padding(16.dp, if (!low) 16.dp else if (place.standing) 172.dp else 64.dp))
            Offer(phone)
        }
    }
}

/** Where the portal draws, behind everything else. */
@Composable
private fun Hole(portal: Portal) = AndroidView(
    { context ->
        SurfaceView(context).apply {
            holder.addCallback(object : SurfaceHolder.Callback {
                private var drawing = false

                override fun surfaceCreated(holder: SurfaceHolder) = Unit

                override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                    if (drawing) portal.resize(width, height) else portal.attach(holder.surface, width, height)
                    drawing = true
                }

                override fun surfaceDestroyed(holder: SurfaceHolder) {
                    portal.detach()
                    drawing = false
                }
            })
        }
    },
    Modifier.fillMaxSize(),
)

/** Something that just happened, for a few seconds. */
@Composable
private fun Said(phone: Phone, modifier: Modifier) {
    val notice by phone.notice.collectAsState()
    var text by remember { mutableStateOf("") }
    val now = notice?.let {
        stringResource(
            when (it) {
                Phone.Notice.OtherCode -> R.string.notice_other_code
                Phone.Notice.NoCamera -> R.string.notice_no_camera
                Phone.Notice.NoArCore -> R.string.notice_no_arcore
                Phone.Notice.ArCoreFailed -> R.string.notice_arcore_failed
                Phone.Notice.NewVersion -> R.string.notice_new_version
                Phone.Notice.PhotoLost -> R.string.notice_photo_lost
                Phone.Notice.PhotoKept -> R.string.notice_photo_kept
                Phone.Notice.PhotoNotKept -> R.string.notice_photo_not_kept
            },
            phone.folder,
        )
    }
    LaunchedEffect(notice) {
        if (now == null) return@LaunchedEffect
        text = now
        delay(3500)
        phone.noticed()
    }
    AnimatedVisibility(notice != null, modifier, fadeIn(), fadeOut()) {
        Words(
            now ?: text,
            Modifier
                .background(Ink.Panel.copy(alpha = 0.95f), RoundedCornerShape(12.dp))
                .border(1.dp, Ink.Line, RoundedCornerShape(12.dp))
                .semantics { liveRegion = LiveRegionMode.Polite }
                .padding(horizontal = 18.dp, vertical = 12.dp),
        )
    }
}

/** A link from outside wants to connect the phone with a computer. */
@Composable
private fun Offer(phone: Phone) {
    val offered = phone.offered.collectAsState().value ?: return
    Box(
        Modifier.fillMaxSize().background(Ink.Back.copy(alpha = 0.7f)).clickable(remember { MutableInteractionSource() }, null) {},
        Alignment.Center,
    ) {
        Sheet(Modifier.padding(16.dp).widthIn(max = 460.dp)) {
            Words(stringResource(R.string.offer_title), style = Type.Title)
            Words(stringResource(R.string.offer_text, offered.addresses.firstOrNull().orEmpty()), color = Ink.Muted)
            Row(Modifier.padding(top = 8.dp), Arrangement.spacedBy(12.dp)) {
                WideButton(stringResource(R.string.offer_yes), main = true) { phone.pair(offered) }
                WideButton(stringResource(R.string.cancel)) { phone.offer(null) }
            }
        }
    }
}
