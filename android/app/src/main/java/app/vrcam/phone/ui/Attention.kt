package app.vrcam.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.vrcam.phone.Ar
import app.vrcam.phone.Phone
import app.vrcam.phone.R
import app.vrcam.phone.Screen
import app.vrcam.phone.link.LinkState
import app.vrcam.phone.space.RoomTracker
import app.vrcam.phone.space.Trouble
import kotlinx.coroutines.delay

/**
 * Something the user should know or do. The screen of the camera in the game says it
 * too, by its number (`UiSay`): MESSAGES in tools/dev/make-labels.py. The ones without
 * it are of when there is no camera in the game that could say them.
 */
class Attention(val title: String, val text: String? = null, val action: String? = null, val say: Int = 0, val onAction: () -> Unit = {})

/** Whether `key` has been the same for a while. */
@Composable
fun lasting(key: Any?, milliseconds: Long): Boolean {
    var late by remember(key) { mutableStateOf(false) }
    LaunchedEffect(key) {
        delay(milliseconds)
        late = true
    }
    return late
}

fun words(trouble: Trouble) = when (trouble) {
    Trouble.Dark -> R.string.trouble_dark
    Trouble.Fast -> R.string.trouble_fast
    Trouble.Plain -> R.string.trouble_plain
    Trouble.Camera -> R.string.trouble_camera
    Trouble.Starting -> R.string.trouble_starting
    Trouble.Still -> R.string.trouble_still
    Trouble.Aside -> R.string.trouble_aside
    Trouble.Searching -> R.string.trouble_searching
    Trouble.Failed -> R.string.trouble_failed
}

/** Its place in MESSAGES. */
private fun number(trouble: Trouble) = when (trouble) {
    Trouble.Dark -> 1
    Trouble.Fast -> 2
    Trouble.Plain -> 3
    Trouble.Camera -> 4
    Trouble.Starting -> 5
    Trouble.Still -> 6
    Trouble.Aside -> 7
    Trouble.Searching -> 8
    Trouble.Failed -> 10
}

/** The first thing that keeps the phone from being the camera, in the order they have to be solved. */
@Composable
fun attention(phone: Phone, act: Act): Attention? {
    val link by phone.link.collectAsState()
    val status by phone.status.collectAsState()
    val released by phone.released.collectAsState()
    val tracker by phone.tracker.collectAsState()
    val permitted by phone.permitted.collectAsState()
    val ar by phone.ar.collectAsState()
    val live by phone.live.collectAsState()
    val showing by phone.portal.showing.collectAsState()

    val searching = lasting(link, 5000)
    val still = lasting(listOf(status?.mode, status?.game), 3000)
    val troubled = lasting(tracker.trouble, 1200)
    val strange = lasting(tracker.trouble, 8000)
    val turnsOnly = tracker.trouble == Trouble.Failed
    val heard = lasting(turnsOnly, 12_000)
    val told by phone.heard.collectAsState()
    val again = status?.again == true && live != null && showing
    LaunchedEffect(again) {
        if (!again) return@LaunchedEffect
        delay(12_000)
        phone.heard()
    }
    val now = status

    @Composable
    fun of(title: Int, text: Int? = null, action: Int? = null, say: Int = 0, onAction: () -> Unit = {}) =
        Attention(stringResource(title), text?.let { stringResource(it) }, action?.let { stringResource(it) }, say, onAction)

    return when {
        link == LinkState.Refused -> of(R.string.link_refused, action = R.string.link_again) { phone.go(Screen.Connect) }
        link != LinkState.Connected || now == null -> of(R.string.link_searching, if (searching) R.string.link_help else null)
        released -> of(R.string.camera_released, action = R.string.camera_take, onAction = phone::takeBack)
        now.problem != null -> Attention(stringResource(R.string.no_image, now.problem))
        now.game == "closed" -> of(R.string.game_closed)
        now.game == "minimized" -> of(R.string.game_minimized, R.string.game_minimized_text, say = 14)
        now.game != "ok" || !now.on -> when {
            !still -> of(R.string.camera_taking)
            now.camera == false -> of(R.string.camera_off, action = R.string.camera_on) { phone.set("On", true) }
            now.silent && now.camera != null -> of(R.string.camera_old, R.string.camera_old_text)
            now.game == "hidden" -> of(R.string.game_hidden, R.string.game_hidden_text)
            else -> of(R.string.camera_taking)
        }
        live == null || !showing -> of(R.string.camera_taking, say = 15)
        !permitted -> of(R.string.connect_permission_title, R.string.prepare_install_text, R.string.connect_allow, onAction = act::askCamera)
        ar == Ar.Missing -> of(R.string.prepare_install_title, R.string.prepare_install_text, R.string.prepare_install, onAction = act::installAr)
        // The furniture moved, or it is another room.
        tracker.trouble == Trouble.Searching && strange -> of(words(Trouble.Searching), action = R.string.trouble_learn, say = 9) { phone.go(Screen.Prepare) }
        // Nothing can be done about it: it is said once.
        turnsOnly -> if (troubled && !heard) of(words(Trouble.Failed), say = number(Trouble.Failed)) else null
        tracker.trouble != null && troubled -> tracker.trouble!!.let { of(words(it), say = number(it)) }
        // Without a room to recognize, the place in the game would only be good for today.
        now.headset && tracker.learning == RoomTracker.Learning.Going -> of(R.string.not_learned, action = R.string.not_learned_do, say = 11) { phone.go(Screen.Prepare) }
        now.headset && !now.exact && ar.sees -> of(R.string.not_placed, action = R.string.not_placed_do, say = 12) { phone.go(Screen.Place) }
        again && !told -> of(R.string.placed_again, R.string.placed_again_text, R.string.not_placed_do, 13) { phone.go(Screen.Place) }
        else -> null
    }
}

@Composable
fun Banner(what: Attention, modifier: Modifier = Modifier) {
    Row(
        modifier
            .widthIn(max = 460.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(Ink.Panel.copy(alpha = 0.92f))
            .border(1.dp, Ink.Line, RoundedCornerShape(12.dp))
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 16.dp, end = if (what.action == null) 16.dp else 6.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f, fill = false).padding(vertical = 10.dp)) {
            Words(what.title, style = Type.Head)
            if (what.text != null) Words(what.text, style = Type.Small, color = Ink.Muted)
        }
        if (what.action != null) {
            Box(
                Modifier.clip(RoundedCornerShape(8.dp)).clickable(role = Role.Button, onClick = what.onAction).heightIn(min = 48.dp).padding(horizontal = 14.dp),
                Alignment.Center,
            ) { Words(what.action, style = Type.Head, color = Ink.Accent, lines = 1) }
        }
    }
}
