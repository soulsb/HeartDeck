package io.github.soulsb.heartdeck

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ProtocolTest {
    private fun parse(vararg bytes: Int) = Heart.parse(ByteArray(bytes.size) { bytes[it].toByte() })

    @Test
    fun packetsOfSensors() {
        assertEquals(Heart(72, null, emptyList()), parse(0, 72))
        assertEquals(Heart(200, null, emptyList()), parse(0, 200))
        assertEquals(Heart(300, null, emptyList()), parse(1, 0x2C, 1))
        // Everything at once: a wide number, contact, energy and two beats.
        assertEquals(Heart(300, true, listOf(1000, 500)), parse(0x1F, 0x2C, 1, 0x34, 0x12, 0, 4, 0, 2))
        // Half a beat at the end is ignored.
        assertEquals(listOf(1000), parse(0x10, 60, 0, 4, 7)?.rrMs)
    }

    @Test
    fun cutPackets() {
        assertNull(parse())
        assertNull(parse(0))
        assertNull(parse(1, 72))
        assertNull(parse(8, 72, 1))
    }

    @Test
    fun skin() {
        assertFalse(parse(4, 72)!!.worn)
        assertTrue(parse(6, 72)!!.worn)
        assertFalse(parse(0, 0)!!.worn)
        // A strap whose contact bit never changes still works.
        assertTrue(parse(0x14, 72, 0, 4)!!.worn)
    }

    @Test
    fun onlyCodesOfHeartDeckInTheHomeNetwork() {
        val link = Link.parse("http://192.168.1.20:47820/abcdefghjkmn/")!!
        assertEquals("http://192.168.1.20:47820/abcdefghjkmn/bridge", link.bridge)
        assertEquals(link, Link.parse(link.url))
        assertEquals(link, Link.parse(" http://192.168.1.20:47820/abcdefghjkmn "))
        for (other in listOf(
            "https://example.com/",
            "http://8.8.8.8:47820/abcdefghjkmn/",
            "http://172.32.0.1:47820/abcdefghjkmn/",
            "http://192.168.1.999:47820/abcdefghjkmn/",
            "http://192.168.1.20:99999/abcdefghjkmn/",
            "http://192.168.1.20:47820/short/",
            "http://192.168.1.20:47820/abcdefghjkmn/more",
        )) assertNull(other, Link.parse(other))
    }

    @Test
    fun messagesForTheComputer() {
        val heart = JSONObject(Computer.message(Heart(88, null, listOf(680)), 64))
        assertEquals("heart", heart.getString("type"))
        assertEquals(88, heart.getInt("bpm"))
        assertTrue(heart.isNull("contact"))
        assertEquals(680, heart.getJSONArray("rr_ms").getInt(0))
        assertEquals(64, heart.getInt("battery"))
        val hello = JSONObject(Computer.hello("id", "My \"phone\""))
        assertEquals("My \"phone\"", hello.getString("name"))
    }
}
