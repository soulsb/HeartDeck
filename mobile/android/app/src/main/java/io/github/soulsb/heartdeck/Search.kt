package io.github.soulsb.heartdeck

import android.annotation.SuppressLint
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.ParcelUuid

/** Heart rate sensors nearby, in the order they were heard. Ends by itself. */
@SuppressLint("MissingPermission") // The screen asks first.
class Search(private val context: Context, private val onChange: (Map<String, String>, Boolean) -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val found = linkedMapOf<String, String>()
    var active = false
        private set

    fun start() {
        val scanner = context.bluetooth()?.bluetoothLeScanner ?: return
        found.clear()
        active = true
        val filter = ScanFilter.Builder().setServiceUuid(ParcelUuid(HEART_RATE_SERVICE)).build()
        val settings = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
        scanner.startScan(listOf(filter), settings, results)
        main.postDelayed(::stop, 60_000)
        onChange(found, active)
    }

    fun stop() {
        if (!active) return
        active = false
        main.removeCallbacksAndMessages(null)
        context.bluetooth()?.bluetoothLeScanner?.stopScan(results)
        onChange(found, active)
    }

    private val results = object : ScanCallback() {
        override fun onScanResult(type: Int, result: ScanResult) {
            val address = result.device.address
            val name = result.scanRecord?.deviceName ?: found[address] ?: context.getString(R.string.unnamed, address.takeLast(5))
            if (found.put(address, name) != name) onChange(found, active)
        }

        override fun onScanFailed(error: Int) = stop()
    }
}
