package app.vrcam.phone.link

import app.vrcam.phone.space.Codes
import app.vrcam.phone.space.Gray
import app.vrcam.phone.space.Pose
import app.vrcam.phone.space.Quat
import app.vrcam.phone.space.V3
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicInteger
import javax.imageio.ImageIO
import kotlin.math.sin

/**
 * The link of the app against the real companion, on this computer. It only
 * runs with the code of a companion that is waiting, as an image, in
 * `VRCAM_CODE` (see "Tests" in `android/README.md`).
 */
class CompanionTest {
    private class Ear : Link.Listener {
        var link: Link? = null
        val states = ConcurrentLinkedQueue<LinkState>()
        val last: MutableMap<String, JSONObject> = ConcurrentHashMap()
        val images = AtomicInteger()
        val keys = AtomicInteger()
        val bytes = AtomicInteger()
        val files: MutableMap<Int, ByteArray> = ConcurrentHashMap()
        @Volatile var video: FromCompanion.Video? = null
        @Volatile var gaps = 0

        override fun onState(state: LinkState) { states.add(state) }
        override fun onEvent(event: JSONObject) { last[event.getString("is")] = event }
        override fun onVideo(video: FromCompanion.Video) {
            this.video?.let { if (video.number != it.number + 1) gaps++ }
            this.video = video
            images.incrementAndGet()
            if (video.key) keys.incrementAndGet()
            bytes.addAndGet(video.data.size)
            link?.seen(video.number, video.number)
        }
        override fun onFile(number: Int, data: ByteArray) { files[number] = data }
        override fun onFound(address: String) {}
    }

    private fun until(what: String, seconds: Double = 8.0, done: () -> Boolean) {
        val limit = System.nanoTime() + (seconds * 1e9).toLong()
        while (!done()) {
            assertTrue("it never happened: $what", System.nanoTime() < limit)
            Thread.sleep(10)
        }
    }

    @Test
    fun `phone takes the camera, sees through it and shoots`() {
        val file = System.getenv("VRCAM_CODE")
        assumeTrue("without a companion", file != null)
        val image = ImageIO.read(File(file!!))
        val gray = Gray(image.width, image.height, ByteArray(image.width * image.height) { (image.getRGB(it % image.width, it / image.width) and 0xFF).toByte() })
        val pairing = Pairing.parse(Codes.find(gray)!!.text)!!
        val ear = Ear()
        val clock = { System.nanoTime() + 7_000_000_000_000L }
        val link = Link(pairing.identity, pairing.port, pairing.addresses, clock, ear, broadcasts = { emptyList() })
        ear.link = link
        link.start()
        try {
            until("connected") { LinkState.Connected in ear.states }
            link.tell("hello", "model" to "Test phone")
            link.tell("space", "id" to 1)
            link.tell("camera", "on" to true)
            link.tell("video", "on" to true)
            until("welcome") { "welcome" in ear.last }
            // A hand that moves, for some seconds.
            var sent = 0
            val start = System.nanoTime()
            fun poses(seconds: Double) {
                val until = System.nanoTime() + (seconds * 1e9).toLong()
                while (System.nanoTime() < until) {
                    val t = (System.nanoTime() - start) * 1e-9
                    val pose = Pose(V3(0.1 * sin(t), 1.4, 0.0), Quat.of(V3(0.0, 0.2 * sin(1.3 * t), 0.0)))
                    link.pose(Wire.pose(clock(), Tracking.Full, pose, V3.ZERO, V3.ZERO))
                    sent++
                    Thread.sleep(5)
                }
            }
            poses(3.0)
            val status = ear.last["status"]
            assertEquals("$status", "ok on", "${status?.optString("game")} ${status?.optString("mode")}")
            val before = ear.images.get()
            poses(3.0)
            val images = ear.images.get() - before
            println("$images images in 3 s, ${ear.keys.get()} of them whole, ${ear.gaps} gaps, ${ear.bytes.get() / 1000} kB, trip %.2f ms, live ${ear.last["live"]}".format(link.trip))
            assertTrue("$images images", images > 150 && ear.keys.get() >= 1)
            assertTrue(ear.video!!.run { width == 1152 && height == 768 && focalMm in 15f..210f })
            assertTrue(link.trip!! < 5.0)
            link.tell("set", "name" to "Zoom", "value" to 0.25)
            until("zoom") { ear.last["values"]?.optJSONObject("values")?.optDouble("Zoom") == 0.25 }
            link.tell("shoot")
            until("photo", 12.0) { poses(0.2); "photo" in ear.last }
            val number = ear.last["photo"]!!.getInt("number")
            until("thumbnail") { poses(0.1); 2 * number in ear.files }
            if (ear.last["photo"]!!.getBoolean("whole")) {
                link.tell("fetch", "photo" to number)
                until("whole photo") { poses(0.1); 2 * number + 1 in ear.files }
                val whole = ImageIO.read(ear.files[2 * number + 1]!!.inputStream())
                println("photo of ${whole.width} x ${whole.height}, ${ear.files[2 * number + 1]!!.size / 1000} kB")
            }
        } finally {
            link.close()
        }
        Thread.sleep(300)
    }
}
