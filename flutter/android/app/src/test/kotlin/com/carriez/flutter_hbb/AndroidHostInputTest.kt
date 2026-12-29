package com.carriez.flutter_hbb

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidHostInputTest {
    private val input = AndroidHostInput()

    private fun event(kind: String, x: Int, y: Int, vararg other: Pair<String, Any>) =
        input.command(mapOf("kind" to kind, "x" to x, "y" to y, *other), 1080, 2400, 50, 600)

    @Test
    fun dragUsesThePhysicalScreenIncludingTheLastPixel() {
        assertNull(event("button", 0, 0, "button" to 0, "down" to true))
        assertNull(event("move", 32768, 32768))
        val drag = event("button", 65535, 65535, "button" to 0, "down" to false)
        assertEquals(listOf(
            AndroidHostInput.Point(0, 0), AndroidHostInput.Point(540, 1200),
            AndroidHostInput.Point(1079, 2399)
        ), (drag as AndroidHostInput.Stroke).path)
        assertNull(event("button", 65535, 65535, "button" to 0, "down" to false))
    }

    @Test
    fun cancelledAndInvalidContactsNeverCreateATap() {
        for (release in listOf(true, false)) {
            event("button", 0, 0, "button" to 0, "down" to true)
            if (release) event("release", 0, 0) else input.reset()
            assertNull(event("button", 10, 10, "button" to 0, "down" to false))
        }
        assertNull(event("button", 65536, 0, "button" to 1, "down" to true))
        assertNull(event("button", 0, 0, "button" to 1, "down" to false))
        assertNull(event("scroll", 0, 0, "delta" to -11))
        assertNull(event("key", 0, 0, "key" to "power", "down" to true))
    }

    @Test
    fun scrollAndNavigationStayInsideThePermittedActions() {
        val scroll = event("scroll", 65535, 65535, "delta" to 10) as AndroidHostInput.Stroke
        assertTrue(scroll.path.first().y < scroll.path.last().y)
        assertEquals(2399, scroll.path.last().y)
        assertEquals(AndroidHostInput.Navigation.BACK, event("key", 0, 0, "key" to "escape", "down" to true))
        assertNull(event("key", 0, 0, "key" to "escape", "down" to false))
        event("button", 0, 0, "button" to 1, "down" to true)
        val press = event("button", 0, 0, "button" to 1, "down" to false)
        assertEquals(600L, (press as AndroidHostInput.Stroke).duration)
    }

    @Test
    fun profilePreservesRotationAndCapsFrameRateAndBandwidth() {
        val profile = AndroidHostProfile()
        assertEquals(576 to 1280, profile.dimensions(1080, 2400))
        assertEquals(1280 to 576, profile.dimensions(2400, 1080))
        assertEquals(360 to 640, profile.dimensions(360, 640))
        assertEquals(67L, profile.interval(32000))
        val limited = AndroidHostProfile(mapOf("height" to 2160, "fps" to 60, "mbps" to 2))
        assertEquals(1600 to 900, limited.dimensions(3840, 2160))
        assertEquals(400L, limited.interval(100000))
    }
}
