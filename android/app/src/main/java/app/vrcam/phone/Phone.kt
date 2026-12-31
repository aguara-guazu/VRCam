package app.vrcam.phone

import android.content.Context
import android.content.res.Configuration
import android.graphics.BitmapFactory
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.Surface
import app.vrcam.phone.link.CodeSeen
import app.vrcam.phone.link.FromCompanion
import app.vrcam.phone.link.Link
import app.vrcam.phone.link.LinkState
import app.vrcam.phone.link.Pairing
import app.vrcam.phone.link.Tracking
import app.vrcam.phone.link.Wire
import app.vrcam.phone.space.Axes
import app.vrcam.phone.space.Codes
import app.vrcam.phone.space.Grip
import app.vrcam.phone.space.Look
import app.vrcam.phone.space.Motion
import app.vrcam.phone.space.Plumb
import app.vrcam.phone.space.SensorClock
import app.vrcam.phone.space.Steady
import app.vrcam.phone.space.Tracker
import app.vrcam.phone.space.TrackerState
import app.vrcam.phone.space.V3
import app.vrcam.phone.space.Viewfinder
import app.vrcam.phone.video.Decoder
import app.vrcam.phone.video.Portal
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlin.math.abs
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

enum class Screen {
    /** Reads the code of the computer. */
    Connect,

    /** Learns the room and its own sensors. */
    Prepare,

    /** Joins its space with the one of the game. */
    Place,

    /** It is the camera. */
    Camera,
}

/** Whether ARCore can be used. */
enum class Ar {
    /** The app sees where the phone is without it. */
    Unneeded,
    Checking,
    Missing,
    Ready,
    Never;

    /** Something can tell where the phone is. */
    val sees get() = this == Unneeded || this == Ready
}

/**
 * The phone as the camera of the game: joins the link, the tracking and the
 * video, and keeps what the screens show. The screens call it from the main
 * thread; the rest arrives from the threads of each part.
 */
class Phone(private val context: Context) {
    val settings = Settings(context)
    val buzz = Buzz(context) { settings.choices.value.vibrate }
    private val vault = Vault(context)
    private val gallery = Gallery(context)
    private val main = Handler(Looper.getMainLooper())
    private val work = Executors.newSingleThreadExecutor { Thread(it, "work") }

    private fun <T> state(first: T) = MutableStateFlow(first)

    private val computerNow = state(vault.load())
    private val screenNow = state(first())
    private val linkNow = state<LinkState?>(null)
    private val statusNow = state<Status?>(null)
    private val valuesNow = state<Map<String, Any>>(emptyMap())
    private val liveNow = state<Live?>(null)
    private val trackerNow = state(TrackerState())
    private val calibrationNow = state<Calibration?>(null)
    private val shotsNow = state<List<Shot>>(emptyList())
    private val readingNow = state<Float?>(null)
    private val countingNow = state<Int?>(null)
    private val uprightNow = state(0)
    private val releasedNow = state(false)
    private val heardNow = state(false)
    private val noticeNow = state<Notice?>(null)
    private val arNow = state(Ar.Unneeded)
    private val permittedNow = state(false)
    private val offeredNow = state<Pairing?>(null)
    private val recordingNow = state(false)
    private val openNow = state(NOTHING)
    private val scrolledNow = state(0f)

    val computer = computerNow.asStateFlow()
    val screen = screenNow.asStateFlow()

    /** Nothing while there is no computer to look for. */
    val link = linkNow.asStateFlow()
    val status = statusNow.asStateFlow()

    /** The settings of the camera, by the names of the prop. */
    val values = valuesNow.asStateFlow()
    val live = liveNow.asStateFlow()
    val tracker = trackerNow.asStateFlow()
    val calibration = calibrationNow.asStateFlow()

    /** The last one first. */
    val shots = shotsNow.asStateFlow()

    /** Part of the last photo that was already read from the game. */
    val reading = readingNow.asStateFlow()

    /** Seconds left for the self-timer. */
    val counting = countingNow.asStateFlow()

    /** Quarters of a turn to the right that what is on the screen needs to be read upright, as the phone is held. */
    val upright = uprightNow.asStateFlow()

    /** The camera went back to the hand, from the menu of the game. */
    val released = releasedNow.asStateFlow()

    /** It was already said that the phone is where it was the last time: once is enough. */
    val heard = heardNow.asStateFlow()
    val notice = noticeNow.asStateFlow()
    val ar = arNow.asStateFlow()

    /** The user lets it use the camera of the phone. */
    val permitted = permittedNow.asStateFlow()

    /** A link from outside the app asks to connect with this computer. */
    val offered = offeredNow.asStateFlow()

    /** Everything the phone sees is being kept in it, for who develops the app. */
    val recording = recordingNow.asStateFlow()

    /**
     * What is open over the image: [SETTINGS], [PHOTOS] or the dial that has that number
     * (`Knob.open`). The same is open on the screen of the camera in the game (`UiOpen`).
     */
    val open = openNow.asStateFlow()

    /** How far the settings were scrolled in the game, in dp. */
    val scrolled = scrolledNow.asStateFlow()

    enum class Notice { OtherCode, NoCamera, NoArCore, ArCoreFailed, PhotoLost, PhotoKept, PhotoNotKept, NewVersion }

    val updates = Updates(context, CoroutineScope(SupervisorJob())) { noticeNow.value = Notice.NewVersion }

    private val axes = if (standsUp(context)) Axes.Tall else Axes.Wide
    private val plumb = Plumb(context, axes, ::leans)

    /** How it is held ([Grip]). Until that is known, as the screen is. */
    @Volatile private var held: Int? = null
    private val sensing = Tracker(context, axes, Sensing()).apply { settings.tuning?.let(::tune) }
    private var arSaid = Ar.Checking
    val hasSensors get() = sensing.hasSensors

    /** How the camera moves: as the phone, or without the shaking of the hand. */
    @Volatile private var steadied: Motion? = null
    val motion: Motion? get() = steadied ?: sensing.motion

    val portal = Portal { time -> motion?.turnAt(time * 1.0e-9) }

    @Volatile private var connection: Link? = null
    @Volatile private var decoder: Decoder? = null
    @Volatile private var space = 0L
    private var awake = false
    private var viewfinder: Viewfinder? = null

    /** Without it, the radio of the phone sleeps between one message and the next. */
    private val radio = context.getSystemService(WifiManager::class.java)
        .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "vrcam").apply { setReferenceCounted(false) }

    init {
        portal.onSurface = ::imagesGo
    }

    private fun first() = when {
        computerNow.value == null -> Screen.Connect
        !settings.choices.value.prepared -> Screen.Prepare
        else -> Screen.Camera
    }

    /** Milliseconds it takes to ask something to the computer and get the answer. */
    val trip get() = connection?.trip

    // ---- What the activity says ----

    fun wake(permitted: Boolean) {
        awake = true
        permittedNow.value = permitted
        radio.acquire()
        computerNow.value?.let(::look)
        arrange()
        if (settings.choices.value.updates) updates.glance()
    }

    fun sleep() {
        awake = false
        radio.release()
        stopCounting()
        sensing.tuning?.let { settings.tuning = it }
        arrange()
        connection?.close()
        connection = null
        linkNow.value = null
        statusNow.value = null
        liveNow.value = null
        calibrationNow.value = null
    }

    fun arIs(ar: Ar) {
        arSaid = ar
        if (ar == Ar.Never && settings.choices.value.arcore) {
            settings.change { copy(arcore = false) }
            noticeNow.value = Notice.NoArCore
        }
        arrange()
    }

    fun screenTurned(rotation: Int) {
        portal.quarters = Grip.screen(rotation, axes)
        held?.let { uprightNow.value = (it + portal.quarters).mod(4) }
    }

    private fun leans(up: V3) {
        // Joined with a controller it has to be rolled: what is read stays as it was.
        if (calibrationNow.value?.state == Calibration.State.Moving) return
        val now = Grip.held(up, held ?: (-portal.quarters).mod(4))
        held = now
        uprightNow.value = (now + portal.quarters).mod(4)
    }

    // ---- Moving between screens ----

    fun go(to: Screen) {
        if (to != Screen.Place) stopCalibration()
        if (screenNow.value == Screen.Prepare) sensing.leave()
        screenNow.value = to
        if (to == Screen.Prepare) trackerNow.value = TrackerState()
        arrange()
        if (to == Screen.Prepare) sensing.learn()
    }

    /** The room was seen enough. */
    fun learned() = sensing.finish()

    /** The cameras of the phone that can look at the room: some see more of it than others. */
    val lenses get() = sensing.lenses

    /** They are read from the computer, through the cable. Only for development. */
    fun record(on: Boolean) {
        recordingNow.value = on
        sensing.tapes = if (on) context.getExternalFilesDir("tapes") else null
    }

    /** Nothing: the phone chooses. */
    fun lookWith(lens: String?) = look { copy(lens = lens) }
    fun useArCore(on: Boolean) = look { copy(arcore = on) }

    /** What is new in this phone has to learn the room first. */
    private fun look(how: Settings.Choices.() -> Settings.Choices) {
        settings.change(how)
        arrange()
        if (!sensing.knows) go(Screen.Prepare)
    }

    /** What comes after a screen the first time. */
    fun next() = when (screenNow.value) {
        Screen.Connect -> go(if (settings.choices.value.prepared) Screen.Camera else Screen.Prepare)
        Screen.Prepare -> {
            settings.change { copy(prepared = true) }
            sensing.tuning?.let { settings.tuning = it }
            // Without a headset there is nothing to join it with.
            go(if (statusNow.value?.headset == true && arNow.value.sees) Screen.Place else Screen.Camera)
        }
        Screen.Place -> {
            settings.change { copy(placed = true) }
            go(Screen.Camera)
        }
        Screen.Camera -> {}
    }

    /** Each part works only while its screen needs it. */
    private fun arrange() {
        val screen = screenNow.value
        val permitted = permittedNow.value
        val scanning = awake && permitted && screen == Screen.Connect
        if (scanning && viewfinder == null) {
            viewfinder = Viewfinder(context, ::looked) { noticeNow.value = Notice.NoCamera }.also { it.start() }
        } else if (!scanning) {
            viewfinder?.stop()
            viewfinder = null
        }
        val sensed = awake && screen != Screen.Connect
        sensing.arcore = settings.choices.value.arcore
        sensing.lens = settings.choices.value.lens
        arNow.value = if (sensing.own) Ar.Unneeded else arSaid
        if (sensed) {
            sensing.start(permitted, arSaid == Ar.Ready)
        } else {
            sensing.pause()
            steadied = null
        }
        plumb.on = awake && !(sensed && hasSensors)
        val mark = calibrationNow.value?.looking == true
        sensing.looks = sensed && (screen == Screen.Prepare || screen == Screen.Place && mark)
        portal.marks = screen == Screen.Prepare
        portal.scene = when {
            screen == Screen.Camera -> Portal.Scene.Game
            scanning || sensing.looks -> Portal.Scene.Phone
            else -> Portal.Scene.Nothing
        }
        connection?.want()
    }

    // ---- The link ----

    /** Any page can open a link: the user says whether it is theirs. */
    fun offer(pairing: Pairing?) {
        if (pairing == null || !known(pairing)) offeredNow.value = pairing
    }

    private fun known(pairing: Pairing) = computerNow.value?.run {
        identity.key.contentEquals(pairing.identity.key) && port == pairing.port && addresses.containsAll(pairing.addresses)
    } == true

    fun pair(pairing: Pairing) {
        offeredNow.value = null
        val computer = Computer(pairing.identity, pairing.port, pairing.addresses, "")
        work.execute { vault.save(computer) }
        computerNow.value = computer
        connection?.close()
        connection = null
        linkNow.value = null
        if (screenNow.value != Screen.Connect) go(Screen.Connect)
        look(computer)
        buzz.done()
    }

    fun forget() {
        connection?.close()
        connection = null
        linkNow.value = null
        statusNow.value = null
        computerNow.value = null
        shotsNow.value = emptyList()
        work.execute { vault.clear() }
        go(Screen.Connect)
    }

    private fun look(computer: Computer) {
        if (connection != null || !awake) return
        val link = Link(computer.identity, computer.port, computer.addresses, SensorClock::now, Hearing(computer))
        connection = link
        link.start()
    }

    /** What this phone wants of the companion, whenever it changes and at every connection. */
    private fun Link.want() {
        val camera = awake && screenNow.value == Screen.Camera && !releasedNow.value
        // The screen of the camera in the game is this one: it speaks as this one does.
        val spanish = context.resources.configuration.locales[0].language == "es"
        tell("camera", "on" to camera, "touch" to settings.choices.value.touch, "spanish" to spanish)
        tell("video", "on" to (camera && decoder != null))
    }

    private inner class Hearing(private var computer: Computer) : Link.Listener {
        private val mine get() = connection.let { it != null && computerNow.value?.identity === computer.identity }

        override fun onState(state: LinkState) {
            main.post {
                if (!mine) return@post
                // "Refused" is worth reading: looking for it again does not erase it.
                if (state != LinkState.Searching || linkNow.value != LinkState.Refused) linkNow.value = state
                if (state != LinkState.Connected) {
                    statusNow.value = null
                    liveNow.value = null
                    countingNow.value = null
                    calibrationNow.update { it?.takeIf { c -> c.state != Calibration.State.Moving } }
                    read(null)
                }
            }
            if (state == LinkState.Connected) connection?.run {
                tell("hello", "model" to listOf(Build.MANUFACTURER.replaceFirstChar(Char::uppercase), Build.MODEL).distinct().joinToString(" "))
                if (space != 0L) tell("space", "id" to space)
                want()
            }
        }

        override fun onEvent(event: JSONObject) {
            main.post { if (mine) heard(event) }
        }

        override fun onVideo(video: FromCompanion.Video) {
            // With nowhere to show it, it was seen already.
            decoder?.push(video) ?: connection?.seen(video.number, video.number)
        }

        override fun onFile(number: Int, data: ByteArray) = arrived(number / 2, number % 2 == 1, data)

        override fun onFound(address: String) = keep { Computer(it.identity, it.port, listOf(address) + (it.addresses - address), it.name) }

        fun keep(change: (Computer) -> Computer) {
            main.post {
                if (!mine) return@post
                val new = change(computer)
                if (new.name == computer.name && new.addresses == computer.addresses) return@post
                computer = new
                computerNow.value = new
                work.execute { vault.save(new) }
            }
        }

        private fun heard(e: JSONObject) {
            when (e.optString("is")) {
                "welcome" -> {
                    keep { Computer(it.identity, it.port, it.addresses, e.optString("name")) }
                    if (screenNow.value == Screen.Connect) next()
                }
                "status" -> Status.of(e).let {
                    val before = statusNow.value?.on == true
                    statusNow.value = it
                    // What was chosen here counts from the start.
                    if (it.on && !before) mirror()
                    if (!it.again) heardNow.value = false
                }
                "values" -> e.optJSONObject("values")?.let { new ->
                    val news = new.keys().asSequence().associateWith(new::get)
                    changed(news)
                }
                "live" -> {
                    liveNow.value = Live.of(e)
                    peak()
                    tellDelay()
                }
                "buzz" -> if (e.optString("kind") == "shot") buzz.shot() else buzz.focused()
                "calibration" -> calibrated(Calibration.of(e))
                "released" -> {
                    releasedNow.value = true
                    connection?.want()
                }
                "photo" -> taken(e)
                "reading" -> {
                    read(if (e.isNull("progress")) null else e.optDouble("progress").toFloat().takeIf { it < 1f })
                    if (e.isNull("progress")) noticeNow.value = Notice.PhotoLost
                }
            }
        }
    }

    // ---- The place of the phone ----

    private inner class Sensing : Tracker.Listener {
        private var checkedAt = 0.0
        private val steady = Steady()

        override fun onMotion(motion: Motion) {
            // To find out where it is, what counts is where it really is.
            val camera = if (settings.choices.value.steady && screenNow.value == Screen.Camera) steady.follow(motion) else null
            if (camera == null) steady.forget()
            steadied = camera
            (camera ?: motion).run { connection?.pose(Wire.pose((time * 1.0e9).toLong(), tracking, pose, velocity, turning)) }
            if (motion.time - checkedAt < 0.1) return
            checkedAt = motion.time
            leans(motion.pose.turn.inverse().rotate(V3.UP))
        }

        override fun onSpace(space: Long) {
            steady.forget()
            this@Phone.space = space
            connection?.tell("space", "id" to space)
        }

        override fun onLook(look: Look) = looked(look)

        override fun onState(state: TrackerState) {
            trackerNow.value = state
        }

        override fun onShort() {
            main.post { sensing.darken() }
        }

        override fun onFailed(arcore: Boolean) {
            main.post {
                // It was chosen, and there is something better than only the turns.
                if (arcore && settings.choices.value.arcore) {
                    settings.change { copy(arcore = false) }
                    noticeNow.value = Notice.ArCoreFailed
                }
                arrange()
            }
        }
    }

    private val busy = AtomicBoolean()

    private fun looked(look: Look) {
        portal.show(look)
        // Reading a code takes longer than an image: one at a time.
        if (!busy.compareAndSet(false, true)) return
        work.execute {
            try {
                read(look)
            } finally {
                busy.set(false)
            }
        }
    }

    private fun read(look: Look) {
        val connecting = screenNow.value == Screen.Connect
        if (!connecting && calibrationNow.value?.looking != true) return
        val code = Codes.find(look.gray) ?: return
        val from = look.from
        if (connecting) {
            val pairing = Pairing.parse(code.text)
            main.post {
                when {
                    screenNow.value != Screen.Connect -> {}
                    pairing == null -> noticeNow.value = Notice.OtherCode
                    !known(pairing) -> pair(pairing)
                }
            }
        } else if (from != null && Pairing.parseMark(code.text)?.contentEquals(computerNow.value?.identity?.id) == true) {
            from.straighten(code.corners)
            connection?.code(CodeSeen(from.timeNs, from.camera, from.focalX, from.focalY, from.centerX, from.centerY, code.corners))
        }
    }

    /** With a controller held together (`device`), with the code on the monitor (`code`), or to teach where that code is (`learn`). */
    fun calibrate(how: String) {
        calibrationNow.value = Calibration(how, Calibration.State.Moving)
        connection?.tell("calibrate", "how" to how)
        buzz.begin()
        arrange()
    }

    fun stopCalibration() {
        if (calibrationNow.value?.state == Calibration.State.Moving) connection?.tell("calibrate", "how" to "stop")
        calibrationNow.value = null
        arrange()
    }

    private fun calibrated(new: Calibration) {
        val old = calibrationNow.value
        // It was stopped here before it was there.
        if (old == null || old.how != new.how) return
        // Only the last seconds count for the companion, but what was done is not taken back.
        val done = maxOf(old.progress, new.progress)
        calibrationNow.value = if (new.state == Calibration.State.Moving) new.copy(progress = done) else new
        when (new.state) {
            Calibration.State.Done -> buzz.done()
            Calibration.State.Failed -> buzz.failed()
            Calibration.State.Moving -> if ((new.progress * 5).toInt() > (old.progress * 5).toInt()) buzz.notch()
        }
        if (new.state != Calibration.State.Moving) arrange()
    }

    /** The camera in front of the avatar again. */
    fun recenter() {
        connection?.tell("recenter")
        buzz.press()
    }

    /** The stick: from -1 to 1 each. It has to be repeated while it is held. */
    fun travel(x: Float, y: Float, z: Float) {
        connection?.tell("move", "x" to x.toDouble(), "y" to y.toDouble(), "z" to z.toDouble())
    }

    fun takeBack() {
        releasedNow.value = false
        connection?.want()
    }

    // ---- The settings of the camera ----

    private val touched = HashMap<String, Long>()
    private val late = HashMap<String, Any>()
    private val waiting = HashMap<String, Any>()

    fun real(name: String, otherwise: Float) = (values.value[name] as? Number)?.toFloat() ?: otherwise

    /**
     * Changes a setting. It is shown at once, and what the game says of it is
     * not heard until it had time to notice.
     */
    fun set(name: String, value: Any) {
        val now = System.nanoTime()
        val just = touched[name]?.let { now - it < QUIET } == true
        touched[name] = now
        know { it + (name to value) }
        if (just && value is Double) {
            // A dial that turns: as many as the game can use.
            if (waiting.put(name, value) == null) main.postDelayed({ waiting.remove(name)?.let { send(name, it) } }, 30)
        } else {
            waiting.remove(name)
            send(name, value)
        }
        main.removeCallbacksAndMessages(name)
        main.postDelayed({ late.remove(name)?.let { said -> learn(mapOf(name to said)) } }, name, QUIET / 1_000_000)
    }

    fun set(name: String, value: Float) = set(name, value.toDouble())

    private fun send(name: String, value: Any) {
        connection?.tell("set", "name" to name, "value" to value)
    }

    private fun changed(news: Map<String, Any>) {
        val now = System.nanoTime()
        val (mine, theirs) = news.entries.partition { (name, _) -> touched[name]?.let { now - it < QUIET } == true }
        mine.forEach { (name, value) -> late[name] = value }
        learn(theirs.associate { (name, value) -> name to value })
    }

    /** Something changed in the game, from its own screen or its menu. */
    private fun learn(news: Map<String, Any>) {
        know { it + news }
        if (statusNow.value?.on == true) {
            settings.choices.value.with(news).let { if (it != settings.choices.value) settings.change { it } }
            (news["UiOpen"] as? Number)?.toInt()?.let {
                if (it != openNow.value) scrolledNow.value = 0f
                openNow.value = it
            }
            (news["UiScroll"] as? Number)?.let { scrolledNow.value = it.toFloat() * SCROLL }
        }
        (news["TimerLeft"] as? Number)?.let { counted(it.toInt()) }
    }

    /** Changes a preference that the screen of the camera in the game shows too. */
    fun prefer(how: Settings.Choices.() -> Settings.Choices) {
        settings.change(how)
        mirror()
    }

    private fun mirror() {
        if (statusNow.value?.on != true) return
        settings.choices.value.inGame(values.value).forEach { (name, value) -> set(name, value) }
        show("UiOpen", openNow.value)
    }

    /** What the screen of the camera in the game shows, if it does not show it yet. */
    fun show(name: String, value: Int) {
        if (statusNow.value?.on == true && (values.value[name] as? Number)?.toInt() != value) set(name, value)
    }

    /** Opens something over the image, or closes what is there, here and in the game. */
    fun open(what: Int) {
        if (what != openNow.value) scrolledNow.value = 0f
        openNow.value = what
        show("UiOpen", what)
    }

    /** The settings were scrolled here, in dp. */
    fun scrolledTo(at: Float) {
        val there = real("UiScroll", 0f) * SCROLL
        // What came from the game does not go back to it, rounded.
        if (statusNow.value?.on == true && abs(at - there) >= 1f) set("UiScroll", (at / SCROLL).coerceAtMost(1f))
    }

    private fun know(change: (Map<String, Any>) -> Map<String, Any>) {
        valuesNow.update(change)
        peak()
    }

    private var delaySaid = 0L

    /** How long an image takes from the computer until it is seen: the next ones are drawn for that moment. */
    private fun tellDelay() {
        val now = System.nanoTime()
        val delay = portal.delay
        if (delay <= 0f || now - delaySaid < 500_000_000L) return
        delaySaid = now
        connection?.tell("delay", "ms" to delay + (trip ?: 0.0) / 2)
    }

    /** The edges in focus are drawn here: they are not in the image of the game. */
    private fun peak() {
        val live = liveNow.value
        portal.peaking = valuesNow.value["Peaking"] == true && live != null && !live.review && !live.exposing
    }

    /** Where to focus, as a part of the image as it is seen, from its top left corner; and whether to follow what is there. */
    fun focus(x: Float, y: Float, follow: Boolean) {
        connection?.tell("focus", "x" to x.toDouble(), "y" to y.toDouble(), "follow" to follow)
        buzz.press()
    }

    // ---- Shooting ----

    /** Whether the buttons on the side of the phone do something here. */
    val takesButtons get() = when (screenNow.value) {
        Screen.Camera -> settings.choices.value.buttons
        Screen.Place -> statusNow.value?.headset == true
        else -> false
    }

    /** With them the phone can be used without looking at it, with the headset on. */
    fun button(down: Boolean) {
        if (screenNow.value == Screen.Camera) return if (down) half(true) else shoot()
        if (!down) return
        val now = calibrationNow.value ?: return calibrate(statusNow.value?.best ?: "device")
        when (now.state) {
            Calibration.State.Moving -> {}
            Calibration.State.Done -> if (now.same) calibrate(now.next) else next()
            Calibration.State.Failed -> calibrate(now.next)
        }
    }

    /** The button is touched: the camera focuses. */
    fun half(down: Boolean) {
        if (settings.choices.value.timer == 0) connection?.tell("set", "name" to "Half", "value" to down)
    }

    /** The button is released, or the self-timer starts; again, it stops. */
    fun shoot() {
        if (countingNow.value != null) return stopCounting()
        connection?.tell("shoot")
        half(false)
    }

    /** The camera in the game is the one that counts, and shoots: whoever starts it, both show it. */
    private fun counted(left: Int) {
        // It starts one above the seconds that were asked for.
        val now = left.coerceAtMost(settings.choices.value.timer.takeIf { it > 0 } ?: left).takeIf { it > 0 }
        if (now == countingNow.value) return
        countingNow.value = now
        if (now != null) if (now <= 3) buzz.press() else buzz.notch()
    }

    private fun stopCounting() {
        if (countingNow.value == null) return
        connection?.tell("set", "name" to "Count", "value" to false)
        countingNow.value = null
    }

    // ---- The photos ----

    private fun read(progress: Float?) {
        readingNow.value = progress
        portal.held = progress != null
    }

    /** The user had time to read it. */
    fun heard() {
        heardNow.value = true
    }

    private fun taken(e: JSONObject) {
        val shot = Shot(
            e.optInt("number"), e.optString("name"), e.optString("caption"), e.optInt("width"), e.optInt("height"), available = e.optBoolean("whole"),
        )
        read(null)
        shotsNow.update { list -> (listOf(shot) + list.filter { it.number != shot.number }).take(MOST_SHOTS) }
        if (settings.choices.value.keep && shot.available) fetch(shot.number)
    }

    private fun change(number: Int, how: Shot.() -> Shot) = shotsNow.update { list -> list.map { if (it.number == number) it.how() else it } }

    /** Asks for a photo whole. */
    fun fetch(number: Int) {
        val shot = shotsNow.value.firstOrNull { it.number == number } ?: return
        if (!shot.available || shot.asked || shot.whole != null) return
        change(number) { copy(asked = true) }
        connection?.tell("fetch", "photo" to number)
    }

    /** The photo as it came, to keep it without developing it again. */
    private val originals = HashMap<Int, ByteArray>()

    private fun arrived(number: Int, whole: Boolean, data: ByteArray) {
        val picture = BitmapFactory.decodeByteArray(data, 0, data.size) ?: return
        if (!whole) {
            main.post { change(number) { copy(small = picture) } }
            return
        }
        main.post {
            // Only the last ones are kept in memory: they are large.
            shotsNow.update { list ->
                val large = list.filter { it.whole != null && it.number != number }.drop(1).map { it.number }.toSet()
                list.map { if (it.number in large) it.copy(whole = null, asked = false) else it }
            }
            originals.keys.retainAll(shotsNow.value.filter { it.whole != null }.map { it.number }.toSet())
            originals[number] = data
            change(number) { copy(whole = picture, asked = false) }
            if (settings.choices.value.keep) keep(number) {}
        }
    }

    /** Keeps a whole photo among the ones of the phone. */
    fun keep(number: Int, then: (Uri) -> Unit) {
        val shot = shotsNow.value.firstOrNull { it.number == number } ?: return
        shot.kept?.let { return then(it) }
        val data = originals[number] ?: return
        work.execute {
            val place = gallery.keep(shot.name.ifEmpty { "NitroCam_$number.png" }, data)
            main.post {
                noticeNow.value = if (place != null) Notice.PhotoKept else Notice.PhotoNotKept
                if (place != null) {
                    change(number) { copy(kept = place) }
                    then(place)
                }
            }
        }
    }

    /** Where the photos kept on the phone are, as its gallery shows it. */
    val folder get() = gallery.folder

    fun share(number: Int, open: (android.content.Intent) -> Unit) = keep(number) { open(gallery.share(it)) }

    fun noticed() {
        noticeNow.value = null
    }

    // ---- The image ----

    private fun imagesGo(surface: Surface?) {
        decoder?.close()
        decoder = surface?.let { target ->
            Decoder(target, portal::expect, { arrived, shown -> connection?.seen(arrived, shown) }) { connection?.tell("key") }
        }
        main.post { connection?.want() }
    }

    companion object {
        /** Nanoseconds a setting that was just touched here does not listen to the game. */
        private const val QUIET = 500_000_000L

        /** Dp in the whole of `UiScroll` (VRCamSpec.ScrollUnit). */
        private const val SCROLL = 1000f

        /** Of `open`: VRCamSpec.OpenSettings and OpenPhoto. */
        const val NOTHING = 0
        const val SETTINGS = 8
        const val PHOTOS = 9
        private const val MOST_SHOTS = 30

        /** Whether the device is described standing up, as phones are. */
        private fun standsUp(context: Context): Boolean {
            val display = context.getSystemService(android.hardware.display.DisplayManager::class.java).getDisplay(android.view.Display.DEFAULT_DISPLAY)
            val turned = display.rotation == Surface.ROTATION_90 || display.rotation == Surface.ROTATION_270
            val tall = context.resources.configuration.orientation == Configuration.ORIENTATION_PORTRAIT
            return tall != turned
        }
    }
}
