package app.vrcam.phone

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import androidx.core.content.ContextCompat
import androidx.core.content.IntentCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONException
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** A version of the app that is published. */
data class Release(val version: String, val url: String, val size: Long, val sha256: String) {
    companion object {
        private const val TAG = "android-v"
        private const val LARGEST = 300L shl 20

        /** `1.2.3` as numbers, or nothing if it is not that. */
        fun numbers(version: String): List<Int>? =
            version.split('.').map { it.toIntOrNull() ?: return null }.takeIf { it.size == 3 }

        private fun newer(a: List<Int>, b: List<Int>) = a.zip(b).firstOrNull { (x, y) -> x != y }?.let { (x, y) -> x > y } ?: false

        /**
         * The newest version in the list of releases of GitHub, if it is newer than
         * [current]. The repository also publishes the other parts of Nitro Cam, with
         * other tags.
         */
        @Throws(JSONException::class)
        fun newest(feed: String, current: String): Release? {
            var best: Release? = null
            var top = numbers(current) ?: return null
            val all = JSONArray(feed)
            for (i in 0 until all.length()) {
                val one = all.getJSONObject(i)
                val tag = one.getString("tag_name")
                if (!tag.startsWith(TAG) || one.optBoolean("draft") || one.optBoolean("prerelease")) continue
                val version = tag.removePrefix(TAG)
                val at = numbers(version) ?: continue
                if (!newer(at, top)) continue
                val files = one.getJSONArray("assets")
                for (j in 0 until files.length()) {
                    val file = files.getJSONObject(j)
                    // Without its checksum there is no way to know that it arrived whole.
                    val sum = file.optString("digest").removePrefix("sha256:").lowercase()
                    if (file.getString("name") != "VRCam-$version.apk" || sum.length != 64 || file.getLong("size") > LARGEST) continue
                    best = Release(version, file.getString("browser_download_url"), file.getLong("size"), sum)
                    top = at
                }
            }
            return best
        }
    }
}

/**
 * New versions of the app, from the releases on GitHub. It looks once a day, and
 * nothing is downloaded or installed until the user asks for it. Android only
 * accepts an update signed with the same key as the app that is installed.
 */
class Updates(private val context: Context, private val scope: CoroutineScope, private val found: () -> Unit) {
    sealed interface State {
        data object Idle : State
        data object Looking : State
        data object Current : State
        data class Found(val release: Release) : State
        data class Bringing(val release: Release, val progress: Float) : State
        /** Android asks the user, and then closes the app to replace it. */
        data class Installing(val release: Release) : State
        /** With the release, if there is one to try again with. */
        data class Failed(val release: Release?) : State
    }

    private val now = MutableStateFlow<State>(State.Idle)
    val state = now.asStateFlow()
    private val store = context.getSharedPreferences("updates", Context.MODE_PRIVATE)

    /** Only a debug build listens to another address: it is for trying this. */
    var feed = FEED
        set(value) {
            if (BuildConfig.DEBUG) field = value
        }

    private val busy get() = now.value.let { it is State.Looking || it is State.Bringing || it is State.Installing }

    /** By itself: once a day, and in silence unless there is something. */
    fun glance() {
        if (busy || now.value is State.Found) return
        val today = System.currentTimeMillis()
        if (feed == FEED && today - store.getLong("looked", 0) in 0 until DAY) return
        look(asked = false)
    }

    fun look(asked: Boolean = true) {
        if (busy) return
        now.value = State.Looking
        scope.launch(Dispatchers.IO) {
            now.value = try {
                val release = Release.newest(open(feed, "application/vnd.github+json").use { it.readBytes().decodeToString() }, BuildConfig.VERSION_NAME)
                store.edit().putLong("looked", System.currentTimeMillis()).apply()
                if (release != null && !asked) found()
                if (release != null) State.Found(release) else if (asked) State.Current else State.Idle
            } catch (_: IOException) {
                if (asked) State.Failed(null) else State.Idle
            } catch (_: JSONException) {
                if (asked) State.Failed(null) else State.Idle
            }
        }
    }

    private fun open(address: String, accept: String) = (URL(address).openConnection() as HttpURLConnection).run {
        connectTimeout = 15_000
        readTimeout = 30_000
        setRequestProperty("Accept", accept)
        setRequestProperty("User-Agent", "NitroCam-Android/${BuildConfig.VERSION_NAME}")
        if (responseCode != HttpURLConnection.HTTP_OK) {
            disconnect()
            throw IOException("HTTP $responseCode")
        }
        inputStream
    }

    fun install(release: Release) {
        if (busy) return
        now.value = State.Bringing(release, 0f)
        scope.launch(Dispatchers.IO) {
            val file = File(context.cacheDir, "update.apk")
            try {
                bring(release, file)
                now.value = State.Installing(release)
                hand(release, file)
            } catch (_: IOException) {
                now.value = State.Failed(release)
            } catch (_: SecurityException) {
                now.value = State.Failed(release)
            } finally {
                file.delete()
            }
        }
    }

    private fun bring(release: Release, file: File) {
        val digest = MessageDigest.getInstance("SHA-256")
        var got = 0L
        open(release.url, "application/octet-stream").use { from ->
            file.outputStream().use { to ->
                val block = ByteArray(1 shl 16)
                while (true) {
                    val n = from.read(block)
                    if (n < 0) break
                    got += n
                    if (got > release.size) throw IOException("too long")
                    digest.update(block, 0, n)
                    to.write(block, 0, n)
                    now.value = State.Bringing(release, got.toFloat() / release.size)
                }
            }
        }
        if (digest.digest().joinToString("") { "%02x".format(it) } != release.sha256) throw IOException("not whole")
    }

    private fun hand(release: Release, file: File) {
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setSize(file.length())
        }
        val id = installer.createSession(params)
        installer.openSession(id).use { session ->
            session.openWrite("base", 0, file.length()).use { to ->
                file.inputStream().use { it.copyTo(to) }
                session.fsync(to)
            }
            val action = "${context.packageName}.INSTALL"
            val answers = object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent) {
                    when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
                        PackageInstaller.STATUS_PENDING_USER_ACTION ->
                            IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
                                ?.let { context.startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                        else -> {
                            context.unregisterReceiver(this)
                            val done = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, -1)
                            now.value = when (done) {
                                PackageInstaller.STATUS_SUCCESS -> State.Current
                                // The user said no: it can be asked for again.
                                PackageInstaller.STATUS_FAILURE_ABORTED -> State.Found(release)
                                else -> State.Failed(release)
                            }
                        }
                    }
                }
            }
            ContextCompat.registerReceiver(context, answers, IntentFilter(action), ContextCompat.RECEIVER_NOT_EXPORTED)
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (android.os.Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
            val back = PendingIntent.getBroadcast(context, id, Intent(action).setPackage(context.packageName), flags)
            session.commit(back.intentSender)
        }
    }

    private companion object {
        const val FEED = "https://api.github.com/repos/aguara-guazu/NitroCam/releases?per_page=100"
        const val DAY = 24 * 3600 * 1000L
    }
}
