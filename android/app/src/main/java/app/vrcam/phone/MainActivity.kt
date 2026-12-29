package app.vrcam.phone

import android.Manifest
import android.app.Application
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.hardware.display.DisplayManager
import android.net.Uri
import android.os.Bundle
import android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS
import android.view.Display
import android.view.KeyEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.vrcam.phone.link.Pairing
import app.vrcam.phone.ui.Act
import app.vrcam.phone.ui.App
import com.google.ar.core.ArCoreApk
import com.google.ar.core.exceptions.UnavailableException

/** The phone outlives the screen: turning it or changing the language does not cut the connection. */
class PhoneApplication : Application() {
    val phone by lazy { Phone(this) }
}

class MainActivity : ComponentActivity(), Act {
    private val phone get() = (application as PhoneApplication).phone
    private val screen: Display get() = getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
    override var cameraBlocked by mutableStateOf(false)
        private set

    private val camera = registerForActivityResult(ActivityResultContracts.RequestPermission()) { given ->
        // Without a dialog to show, the system answers at once.
        cameraBlocked = !given && !shouldShowRequestPermissionRationale(Manifest.permission.CAMERA)
        phone.wake(given)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(SystemBarStyle.dark(0), SystemBarStyle.dark(0))
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        smoothest()
        if (savedInstanceState == null) pairing(intent)
        if (BuildConfig.DEBUG && intent.getBooleanExtra("record", false)) phone.record(true)
        if (BuildConfig.DEBUG) intent.getStringExtra("updates")?.let { phone.updates.feed = it }
        setContent { App(phone, this) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        pairing(intent)
    }

    /** The code of the computer, read by another app: it opens this one. */
    private fun pairing(intent: Intent) {
        intent.dataString?.let(Pairing::parse)?.let(phone::offer)
    }

    override fun onStart() {
        super.onStart()
        val given = checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
        if (given) cameraBlocked = false
        phone.screenTurned(screen.rotation)
        phone.wake(given)
        // It may have been installed meanwhile.
        if (phone.ar.value != Ar.Unneeded) checkAr()
    }

    override fun onStop() {
        phone.sleep()
        super.onStop()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        phone.screenTurned(screen.rotation)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) return
        WindowCompat.getInsetsController(window, window.decorView).run {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
    }

    /** The image follows the hand better the more times a second it is drawn. */
    private fun smoothest() {
        val now = screen.mode
        val same = screen.supportedModes.filter { it.physicalWidth == now.physicalWidth && it.physicalHeight == now.physicalHeight }
        val best = same.maxByOrNull { it.refreshRate } ?: return
        window.attributes = window.attributes.apply { preferredDisplayModeId = best.modeId }
        phone.portal.period = (1.0e9 / best.refreshRate).toLong()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent) = button(event, true) || super.onKeyDown(keyCode, event)

    override fun onKeyUp(keyCode: Int, event: KeyEvent) = button(event, false) || super.onKeyUp(keyCode, event)

    private fun button(event: KeyEvent, down: Boolean): Boolean {
        if (event.keyCode !in SHUTTERS || !phone.takesButtons) return false
        if (event.repeatCount == 0) phone.button(down)
        return true
    }

    override fun checkAr() {
        ArCoreApk.getInstance().checkAvailabilityAsync(this) { said ->
            phone.arIs(
                when {
                    said == ArCoreApk.Availability.SUPPORTED_INSTALLED -> Ar.Ready
                    said.isSupported -> Ar.Missing
                    else -> Ar.Never
                },
            )
        }
    }

    override fun installAr() {
        try {
            // If it is missing, the store opens; on coming back it is checked again.
            if (ArCoreApk.getInstance().requestInstall(this, true) == ArCoreApk.InstallStatus.INSTALLED) phone.arIs(Ar.Ready)
        } catch (_: UnavailableException) {
            checkAr()
        }
    }

    override fun askCamera() {
        if (cameraBlocked) {
            open(Intent(ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
        } else {
            camera.launch(Manifest.permission.CAMERA)
        }
    }

    override fun open(intent: Intent) = try {
        startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        // Nobody can do it on this phone.
    }

    private companion object {
        /** The volume buttons, those of a remote control and the one of the camera, in the phones that have it. */
        val SHUTTERS = setOf(KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN, KeyEvent.KEYCODE_CAMERA)
    }
}
