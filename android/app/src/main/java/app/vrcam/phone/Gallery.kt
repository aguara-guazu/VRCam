package app.vrcam.phone

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import java.io.File
import java.io.IOException

/** A photo taken during this session. */
data class Shot(
    val number: Int,
    val name: String,
    /** "1/125 s  f/4.0  ISO 100  30 mm". */
    val caption: String,
    val width: Int,
    val height: Int,
    val small: Bitmap? = null,
    /** The computer has it developed, to ask for it whole. */
    val available: Boolean = false,
    val whole: Bitmap? = null,
    val asked: Boolean = false,
    /** Where it is in the gallery of the phone, once kept. */
    val kept: Uri? = null,
)

/** The photos of the phone, where the other apps find them. */
class Gallery(private val context: Context) {
    /** Whoever used the app when it was called VRCam keeps the folder of then, so that the photos stay together. */
    val folder: String by lazy {
        val pictures = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES)
        Environment.DIRECTORY_PICTURES + "/" + if (File(pictures, "VRCam").isDirectory) "VRCam" else "Nitro Cam"
    }

    /** Nothing if it could not be kept: no room left, for example. */
    fun keep(name: String, png: ByteArray): Uri? {
        val resolver = context.contentResolver
        val about = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, name)
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, folder)
            put(MediaStore.Images.Media.IS_PENDING, 1)
        }
        val place = resolver.insert(MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), about) ?: return null
        return try {
            (resolver.openOutputStream(place) ?: throw IOException()).use { it.write(png) }
            resolver.update(place, ContentValues().apply { put(MediaStore.Images.Media.IS_PENDING, 0) }, null, null)
            place
        } catch (_: IOException) {
            resolver.delete(place, null, null)
            null
        }
    }

    fun share(place: Uri): Intent = Intent.createChooser(
        Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, place).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
        null,
    )
}
