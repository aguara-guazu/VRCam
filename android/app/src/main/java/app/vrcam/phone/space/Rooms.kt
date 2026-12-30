package app.vrcam.phone.space

import android.content.Context
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer

/**
 * Keeps the room that each camera knows. It has small pieces of what was seen in
 * it: it never leaves the phone, not even in its backups.
 */
class Rooms(context: Context) {
    class Room(
        /** The number of its space: the computer knows by it where the room is. */
        val space: Long,
        val map: ByteArray,
    )

    private val folder = File(context.noBackupFilesDir, "rooms")

    private fun file(lens: String) = File(folder, lens.filter { it.isLetterOrDigit() })

    fun load(lens: String): Room? = try {
        val bytes = ByteBuffer.wrap(file(lens).readBytes())
        if (bytes.remaining() <= 8) null else Room(bytes.getLong(), ByteArray(bytes.remaining()).also(bytes::get))
    } catch (_: IOException) {
        null
    }

    /** `false` if it could not be kept: it will have to be learned again. */
    @Synchronized
    fun save(lens: String, room: Room): Boolean = try {
        folder.mkdirs()
        // First on the side: a cut in the middle must not lose the one there was.
        val side = File(file(lens).path + ".new")
        side.outputStream().use {
            it.write(ByteBuffer.allocate(8).putLong(room.space).array())
            it.write(room.map)
        }
        side.renameTo(file(lens))
    } catch (_: IOException) {
        false
    }

    fun forget(lens: String) {
        file(lens).delete()
    }

    fun knows(lens: String) = file(lens).exists()

    /** When it was last kept, in milliseconds: it is, now and then, while it is used. */
    fun date(lens: String) = file(lens).lastModified()
}
