package app.vrcam.phone

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ReleaseTest {
    private val sum = "ab".repeat(32)

    private fun release(tag: String, file: String, more: String = "", digest: String = "\"sha256:${sum.uppercase()}\"") =
        """{"tag_name":"$tag"$more,"assets":[{"name":"$file","browser_download_url":"https://github.com/$tag","size":9,"digest":$digest}]}"""

    @Test
    fun `only newer versions of this app count`() {
        val feed = listOf(
            release("companion-v9.0.0", "VRCamCompanion-Setup-9.0.0.exe"),
            release("android-v0.9.0", "VRCam-0.9.0.apk"),
            release("android-v0.10.0", "VRCam-0.10.0.apk"),
            release("android-v2.0.0", "VRCam-2.0.0.apk", ""","prerelease":true"""),
            release("android-v3.0.0", "VRCam-3.0.0.apk", ""","draft":true"""),
            release("android-v4.0.0", "other.apk"),
            release("android-v5.0.0", "VRCam-5.0.0.apk", digest = "null"),
        ).joinToString(",", "[", "]")
        assertEquals(Release("0.10.0", "https://github.com/android-v0.10.0", 9, sum), Release.newest(feed, "0.9.0"))
        assertNull(Release.newest(feed, "0.10.0"))
        assertNull(Release.newest("[]", "0.1.0"))
    }

    @Test
    fun `a version is three numbers`() {
        assertEquals(listOf(1, 20, 3), Release.numbers("1.20.3"))
        for (bad in listOf("", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.3-beta")) assertNull(bad, Release.numbers(bad))
    }
}
