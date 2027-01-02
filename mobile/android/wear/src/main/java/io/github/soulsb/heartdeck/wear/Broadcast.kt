package io.github.soulsb.heartdeck.wear

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothGattServer
import android.bluetooth.BluetoothGattServerCallback
import android.bluetooth.BluetoothGattService
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelUuid
import java.util.UUID

private fun uuid(short: Int): UUID = UUID.fromString("0000%04x-0000-1000-8000-00805f9b34fb".format(short))

private val HEART_RATE_SERVICE = uuid(0x180D)
private val HEART_RATE = uuid(0x2A37)
private val NOTIFICATIONS = uuid(0x2902)

/**
 * Makes the watch a usual Bluetooth heart rate sensor, like a chest strap. Every program that
 * knows such sensors can connect, not only HeartDeck.
 */
@SuppressLint("MissingPermission") // The screen asks before it starts the service.
class Broadcast(private val context: Context, private val onChange: (ready: Boolean, readers: Int) -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val manager = context.getSystemService(BluetoothManager::class.java)
    private val advertiser = manager.adapter?.bluetoothLeAdvertiser
    private val readers = mutableSetOf<BluetoothDevice>()
    private var server: BluetoothGattServer? = null
    private var ready = false
    private var named = true

    private val rate = BluetoothGattCharacteristic(HEART_RATE, BluetoothGattCharacteristic.PROPERTY_NOTIFY, 0).apply {
        val write = BluetoothGattDescriptor.PERMISSION_READ or BluetoothGattDescriptor.PERMISSION_WRITE
        addDescriptor(BluetoothGattDescriptor(NOTIFICATIONS, write))
    }

    fun start() {
        server = manager.openGattServer(context, events)
        val service = BluetoothGattService(HEART_RATE_SERVICE, BluetoothGattService.SERVICE_TYPE_PRIMARY)
        service.addCharacteristic(rate)
        if (server?.addService(service) != true) tell(false)
    }

    fun stop() {
        main.removeCallbacksAndMessages(null)
        advertiser?.stopAdvertising(shown)
        server?.close()
        server = null
        readers.clear()
    }

    /** Flag 6: the sensor knows about skin contact and has it. */
    fun send(bpm: Int, worn: Boolean) {
        val packet = byteArrayOf(if (worn) 6 else 4, bpm.coerceIn(0, 255).toByte())
        for (reader in readers) {
            if (Build.VERSION.SDK_INT >= 33) {
                server?.notifyCharacteristicChanged(reader, rate, false, packet)
            } else {
                @Suppress("DEPRECATION")
                rate.value = packet
                @Suppress("DEPRECATION")
                server?.notifyCharacteristicChanged(reader, rate, false)
            }
        }
    }

    private fun advertise() {
        if (server == null) return
        advertiser?.stopAdvertising(shown)
        val settings = AdvertiseSettings.Builder()
            .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_BALANCED)
            .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_MEDIUM)
            .setConnectable(true)
            .build()
        val data = AdvertiseData.Builder().addServiceUuid(ParcelUuid(HEART_RATE_SERVICE)).build()
        val answer = AdvertiseData.Builder().setIncludeDeviceName(named).build()
        advertiser?.startAdvertising(settings, data, answer, shown) ?: tell(false)
    }

    private val shown = object : AdvertiseCallback() {
        override fun onStartSuccess(settings: AdvertiseSettings) = tell(true)

        override fun onStartFailure(error: Int) {
            if (error == ADVERTISE_FAILED_DATA_TOO_LARGE && named) {
                // The name of the watch is too long for the one packet there is.
                named = false
                advertise()
            } else if (error != ADVERTISE_FAILED_ALREADY_STARTED) {
                tell(false)
            }
        }
    }

    private fun tell(now: Boolean) {
        ready = now
        onChange(ready, readers.size)
    }

    private val events = object : BluetoothGattServerCallback() {
        override fun onServiceAdded(status: Int, service: BluetoothGattService) {
            main.post(::advertise)
        }

        override fun onConnectionStateChange(device: BluetoothDevice, status: Int, state: Int) {
            if (state != BluetoothProfile.STATE_DISCONNECTED) return
            main.post {
                if (readers.remove(device)) {
                    tell(ready)
                    // Some watches stop showing themselves after somebody has connected.
                    advertise()
                }
            }
        }

        override fun onDescriptorReadRequest(device: BluetoothDevice, id: Int, offset: Int, what: BluetoothGattDescriptor) {
            main.post {
                val on = device in readers
                val value = if (on) BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE else BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE
                server?.sendResponse(device, id, BluetoothGatt.GATT_SUCCESS, 0, value)
            }
        }

        override fun onDescriptorWriteRequest(
            device: BluetoothDevice, id: Int, what: BluetoothGattDescriptor,
            prepared: Boolean, answer: Boolean, offset: Int, value: ByteArray,
        ) {
            main.post {
                if (value.contentEquals(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)) readers += device else readers -= device
                if (answer) server?.sendResponse(device, id, BluetoothGatt.GATT_SUCCESS, 0, null)
                tell(ready)
            }
        }
    }
}
