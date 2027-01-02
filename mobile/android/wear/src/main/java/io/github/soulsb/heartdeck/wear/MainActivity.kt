package io.github.soulsb.heartdeck.wear

import android.Manifest
import android.app.Activity
import android.bluetooth.BluetoothManager
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.widget.Button
import android.widget.TextView
import androidx.core.net.toUri

/** One number and one button. */
class MainActivity : Activity() {
    private val permissions = buildList {
        add(if (Build.VERSION.SDK_INT >= 36) "android.permission.health.READ_HEART_RATE" else Manifest.permission.BODY_SENSORS)
        if (Build.VERSION.SDK_INT >= 31) {
            add(Manifest.permission.BLUETOOTH_ADVERTISE)
            add(Manifest.permission.BLUETOOTH_CONNECT)
        }
    }
    private val optional = if (Build.VERSION.SDK_INT >= 33) listOf(Manifest.permission.POST_NOTIFICATIONS) else emptyList()
    private var denied = false

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        setContentView(R.layout.main)
        findViewById<Button>(R.id.power).setOnClickListener {
            when {
                Now.state.running -> SensorService.stop(this)
                allowed() -> start()
                denied -> startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:$packageName".toUri()))
                else -> requestPermissions((permissions + optional).toTypedArray(), 1)
            }
        }
    }

    override fun onStart() {
        super.onStart()
        Now.listener = ::show
        if (allowed()) denied = false
        show(Now.state)
    }

    override fun onStop() {
        super.onStop()
        Now.listener = null
    }

    private fun allowed() = permissions.all { checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

    private fun start() {
        if (getSystemService(BluetoothManager::class.java).adapter?.isEnabled == true) SensorService.start(this)
        else note(R.string.no_bluetooth)
    }

    override fun onRequestPermissionsResult(why: Int, asked: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(why, asked, results)
        denied = !allowed()
        show(Now.state)
        if (!denied) start()
    }

    private fun note(text: Int) = findViewById<TextView>(R.id.note).setText(text)

    private fun show(state: State) {
        findViewById<TextView>(R.id.bpm).text = state.bpm?.toString() ?: getString(R.string.no_bpm)
        note(
            when {
                denied -> R.string.denied
                !state.running -> R.string.hint
                !state.ready -> R.string.starting
                state.readers > 0 -> R.string.connected
                else -> R.string.waiting
            },
        )
        val power = findViewById<Button>(R.id.power)
        power.setText(if (state.running) R.string.stop else if (denied) R.string.settings else R.string.start)
        power.setBackgroundResource(if (state.running) R.drawable.button_quiet else R.drawable.button)
        power.setTextColor(getColor(if (state.running) R.color.text else R.color.on_brand))
    }
}
