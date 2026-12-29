package app.vrcam.phone.link

import app.vrcam.phone.Vectors
import app.vrcam.phone.hex
import app.vrcam.phone.space.Pose
import app.vrcam.phone.space.Quat
import app.vrcam.phone.space.V3
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WireTest {
    private val pose = Pose(V3(0.5, 1.25, -2.0), Quat(0.5, -0.5, 0.5, 0.5))

    private fun same(name: String, message: ByteArray) = assertEquals(name, Vectors[name].hex(), message.hex())

    @Test
    fun `what the phone says is written as the companion reads it`() {
        same("pose", Wire.pose(123_456_789_012, Tracking.Full, pose, V3(0.25, 0.0, -0.5), V3(1.0, -2.0, 0.125)))
        same("ping", Wire.ping(7, 5_000_000_000))
        same("text", Wire.text("""{"do":"shoot"}"""))
        same("seen", Wire.seen(258, 256))
        val corners = floatArrayOf(100f, 50.5f, 200f, 51f, 99.5f, 150f, Float.NaN, Float.NaN)
        same("code", Wire.code(CodeSeen(77, pose, 500f, 501f, 320f, 240.5f, corners)))
    }

    @Test
    fun `what the companion says is understood`() {
        val pong = Wire.decode(Vectors["pong"]) as FromCompanion.Pong
        assertEquals(listOf(7L, 5_000_000_000L, 9_000_000_100L, 9_000_000_200L), listOf(pong.number.toLong(), pong.sent, pong.arrived, pong.answered))
        val video = Wire.decode(Vectors["video"]) as FromCompanion.Video
        assertTrue(video.key && video.fresh && !video.selfie)
        assertEquals(9, video.number)
        assertEquals(50f, video.focalMm)
        assertEquals(1080 to 720, video.width to video.height)
        assertEquals(0.0, video.turn!!.angleTo(pose.turn), 1e-6)
        assertNull((Wire.decode(Vectors["video"].copyOf().also { it[1] = 8 }) as FromCompanion.Video).turn)
        val file = Wire.decode(Vectors["file"]) as FromCompanion.File
        assertEquals(listOf(3, 32768, 70000), listOf(file.number, file.offset, file.total))
        assertArrayEquals(byteArrayOf(1, 2, 3), file.data)
        assertEquals("""{"is":"status"}""", (Wire.decode(byteArrayOf(0x83.toByte()) + """{"is":"status"}""".toByteArray()) as FromCompanion.Event).json)
    }

    @Test
    fun `what is cut or unknown is ignored`() {
        assertNull(Wire.decode(ByteArray(0)))
        assertNull(Wire.decode(byteArrayOf(0x55, 1, 2)))
        for (name in listOf("pong", "file")) assertNull(Wire.decode(Vectors[name].copyOf(9)))
        assertFalse(Wire.decode(Vectors["video"].copyOf(20)) is FromCompanion.Video)
    }
}
