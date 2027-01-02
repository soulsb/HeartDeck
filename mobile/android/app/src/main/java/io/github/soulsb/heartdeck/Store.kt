package io.github.soulsb.heartdeck

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import java.util.UUID

/** What the app remembers. */
class Store(context: Context) {
    private val saved: SharedPreferences = context.getSharedPreferences("heartdeck", Context.MODE_PRIVATE)

    /** By it the computer recognizes this phone. Made up, and tells nothing about the phone. */
    val id: String
        get() = saved.getString("id", null) ?: UUID.randomUUID().toString().also { saved.edit { putString("id", it) } }

    /** Bluetooth address of the sensor, or [DEMO]. */
    var sensor: String?
        get() = saved.getString("sensor", null)
        set(value) = saved.edit { putString("sensor", value) }
    var sensorName: String
        get() = saved.getString("sensor_name", null).orEmpty()
        set(value) = saved.edit { putString("sensor_name", value) }

    var link: Link?
        get() = saved.getString("link", null)?.let(Link::parse)
        set(value) = saved.edit { putString("link", value?.url) }

    /** The code was just scanned, so the computer should take this phone. */
    var ask: Boolean
        get() = saved.getBoolean("ask", false)
        set(value) = saved.edit { putBoolean("ask", value) }

    var window: Boolean
        get() = saved.getBoolean("window", false)
        set(value) = saved.edit { putBoolean("window", value) }
    var windowX: Int
        get() = saved.getInt("window_x", 40)
        set(value) = saved.edit { putInt("window_x", value) }
    var windowY: Int
        get() = saved.getInt("window_y", 120)
        set(value) = saved.edit { putInt("window_y", value) }

    companion object {
        const val DEMO = "demo"
    }
}
