package io.github.soulsb.heartdeck

import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.Handler
import android.os.Looper
import java.util.UUID
import kotlin.math.sin

fun uuid(short: Int): UUID = UUID.fromString("0000%04x-0000-1000-8000-00805f9b34fb".format(short))

val HEART_RATE_SERVICE: UUID = uuid(0x180D)
private val HEART_RATE: UUID = uuid(0x2A37)
private val BATTERY_SERVICE: UUID = uuid(0x180F)
private val BATTERY: UUID = uuid(0x2A19)
private val NOTIFICATIONS: UUID = uuid(0x2902)

fun Context.bluetooth(): BluetoothAdapter? = getSystemService(BluetoothManager::class.java)?.adapter

/** Something that gives a heart rate until it is stopped. Calls back on the main thread. */
interface Source {
    fun start()
    fun stop()

    interface Listener {
        fun onState(state: SensorState)
        fun onHeart(heart: Heart)
        fun onBattery(percent: Int)
    }
}

/** A pretend heart, to try everything without a sensor. */
class Demo(private val listener: Source.Listener) : Source {
    private val main = Handler(Looper.getMainLooper())
    private var second = 0

    override fun start() {
        val bpm = (92 + 24 * sin(second / 17.0) + 6 * sin(second / 3.0)).toInt()
        listener.onHeart(Heart(bpm, true, listOf(60_000 / bpm)))
        second++
        main.postDelayed(::start, 1000)
    }

    override fun stop() = main.removeCallbacksAndMessages(null)
}

/** A Bluetooth sensor. Comes back by itself after every loss. */
@SuppressLint("MissingPermission") // The screen asks before it starts the service.
class Strap(
    private val context: Context,
    private val address: String,
    private val listener: Source.Listener,
) : Source {
    private val main = Handler(Looper.getMainLooper())
    private var gatt: BluetoothGatt? = null
    private var stopped = false
    private var seen = false

    /** Sensors send a packet every second. After this long the number is no longer current. */
    private val stale = Runnable { listener.onState(SensorState.LOST) }

    /** The link is open and nothing arrives: the system sometimes does not notice the end. */
    private val dead = Runnable { again(1000) }

    private val switched = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, 0)) {
                BluetoothAdapter.STATE_ON -> again(500)
                BluetoothAdapter.STATE_TURNING_OFF -> {
                    close()
                    listener.onState(SensorState.NO_BLUETOOTH)
                }
            }
        }
    }

    override fun start() {
        val filter = IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED)
        if (Build.VERSION.SDK_INT >= 33) {
            context.registerReceiver(switched, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            context.registerReceiver(switched, filter)
        }
        connect(wait = false)
    }

    override fun stop() {
        stopped = true
        context.unregisterReceiver(switched)
        close()
    }

    /** Waiting costs no battery and never ends, but the first connection is slower with it. */
    private fun connect(wait: Boolean) {
        if (stopped) return
        val adapter = context.bluetooth()
        if (adapter == null || !adapter.isEnabled) return listener.onState(SensorState.NO_BLUETOOTH)
        listener.onState(if (seen) SensorState.LOST else SensorState.LOOKING)
        gatt = try {
            val device = adapter.getRemoteDevice(address)
            device.connectGatt(context, wait, events, BluetoothDevice.TRANSPORT_LE, BluetoothDevice.PHY_LE_1M_MASK, main)
        } catch (_: SecurityException) {
            // The permission was taken back in the settings.
            return listener.onState(SensorState.NO_BLUETOOTH)
        }
    }

    private fun close() {
        main.removeCallbacksAndMessages(null)
        gatt?.let {
            it.disconnect()
            it.close()
        }
        gatt = null
    }

    private fun again(pause: Long) {
        close()
        if (!stopped) main.postDelayed({ connect(wait = true) }, pause)
    }

    private fun heard() {
        main.removeCallbacks(stale)
        main.removeCallbacks(dead)
        main.postDelayed(stale, 5_000)
        main.postDelayed(dead, 20_000)
    }

    private val events = object : BluetoothGattCallback() {
        override fun onConnectionStateChange(from: BluetoothGatt, status: Int, state: Int) {
            if (from != gatt) return
            if (state == BluetoothProfile.STATE_CONNECTED) {
                // Time for the strap to answer, so that a silent one is not waited for forever.
                main.postDelayed(dead, 20_000)
                from.discoverServices()
            } else if (state == BluetoothProfile.STATE_DISCONNECTED) {
                if (seen) listener.onState(SensorState.LOST)
                again(1000)
            }
        }

        override fun onServicesDiscovered(from: BluetoothGatt, status: Int) {
            val rate = from.getService(HEART_RATE_SERVICE)?.getCharacteristic(HEART_RATE) ?: return again(5000)
            from.setCharacteristicNotification(rate, true)
            val switch = rate.getDescriptor(NOTIFICATIONS) ?: return again(5000)
            val on = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
            if (Build.VERSION.SDK_INT >= 33) {
                from.writeDescriptor(switch, on)
            } else {
                @Suppress("DEPRECATION")
                switch.value = on
                @Suppress("DEPRECATION")
                from.writeDescriptor(switch)
            }
        }

        // One question at a time: the battery waits for the heart rate.
        override fun onDescriptorWrite(from: BluetoothGatt, switch: BluetoothGattDescriptor, status: Int) =
            askBattery(from)

        @Deprecated("Called before Android 13")
        @Suppress("DEPRECATION")
        override fun onCharacteristicChanged(from: BluetoothGatt, what: BluetoothGattCharacteristic) {
            if (Build.VERSION.SDK_INT < 33) onCharacteristicChanged(from, what, what.value ?: return)
        }

        override fun onCharacteristicChanged(from: BluetoothGatt, what: BluetoothGattCharacteristic, value: ByteArray) {
            if (from != gatt || what.uuid != HEART_RATE) return
            val heart = Heart.parse(value) ?: return
            seen = true
            heard()
            listener.onHeart(heart)
        }

        @Deprecated("Called before Android 13")
        @Suppress("DEPRECATION")
        override fun onCharacteristicRead(from: BluetoothGatt, what: BluetoothGattCharacteristic, status: Int) {
            if (Build.VERSION.SDK_INT < 33) onCharacteristicRead(from, what, what.value ?: return, status)
        }

        override fun onCharacteristicRead(from: BluetoothGatt, what: BluetoothGattCharacteristic, value: ByteArray, status: Int) {
            if (from != gatt || what.uuid != BATTERY || status != BluetoothGatt.GATT_SUCCESS) return
            value.firstOrNull()?.toInt()?.takeIf { it in 0..100 }?.let(listener::onBattery)
            main.postDelayed({ if (from == gatt) askBattery(from) }, 300_000)
        }
    }

    private fun askBattery(from: BluetoothGatt) {
        from.getService(BATTERY_SERVICE)?.getCharacteristic(BATTERY)?.let(from::readCharacteristic)
    }
}
