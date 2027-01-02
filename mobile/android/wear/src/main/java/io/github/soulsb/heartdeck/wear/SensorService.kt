package io.github.soulsb.heartdeck.wear

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager

/** What the screen shows. */
data class State(val running: Boolean = false, val ready: Boolean = false, val readers: Int = 0, val bpm: Int? = null)

object Now {
    var listener: ((State) -> Unit)? = null
    var state = State()
        set(value) {
            field = value
            listener?.invoke(value)
        }
}

/** Measures and passes on while the screen of the watch is off. */
class SensorService : Service(), SensorEventListener {
    private val main = Handler(Looper.getMainLooper())
    private lateinit var broadcast: Broadcast
    private lateinit var awake: PowerManager.WakeLock
    private var bpm = 0
    private var worn = false
    private var measuredAt = 0L

    override fun onBind(intent: Intent?) = null

    override fun onCreate() {
        broadcast = Broadcast(this) { ready, readers -> Now.state = Now.state.copy(ready = ready, readers = readers) }
        awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "heartdeck:sensor")
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val channel = NotificationChannel(CHANNEL, getString(R.string.app_name), NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_heart)
            .setContentTitle(getString(R.string.sending))
            .setContentIntent(open)
            .setOngoing(true)
            .setCategory(Notification.CATEGORY_SERVICE)
            .build()
        when {
            Build.VERSION.SDK_INT >= 34 -> startForeground(
                1, notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_HEALTH or ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
            )
            else -> startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        }
        if (!Now.state.running) {
            Now.state = State(running = true)
            awake.acquire(12L * 60 * 60 * 1000)
            broadcast.start()
            val sensors = getSystemService(SensorManager::class.java)
            sensors.registerListener(this, sensors.getDefaultSensor(Sensor.TYPE_HEART_RATE), SensorManager.SENSOR_DELAY_FASTEST)
            send.run()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        main.removeCallbacksAndMessages(null)
        getSystemService(SensorManager::class.java).unregisterListener(this)
        broadcast.stop()
        if (awake.isHeld) awake.release()
        Now.state = State()
    }

    /** Programs expect a packet every second. Watches measure less often. */
    private val send = object : Runnable {
        override fun run() {
            val fresh = System.currentTimeMillis() - measuredAt < 15_000 && worn && bpm > 0
            broadcast.send(if (fresh) bpm else 0, fresh)
            val shown = bpm.takeIf { fresh }
            if (Now.state.bpm != shown) Now.state = Now.state.copy(bpm = shown)
            main.postDelayed(this, 1000)
        }
    }

    override fun onSensorChanged(event: SensorEvent) {
        worn = event.accuracy != SensorManager.SENSOR_STATUS_NO_CONTACT && event.accuracy != SensorManager.SENSOR_STATUS_UNRELIABLE
        bpm = event.values[0].toInt()
        measuredAt = System.currentTimeMillis()
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    companion object {
        private const val CHANNEL = "sensor"

        fun start(context: Context) {
            context.startForegroundService(Intent(context, SensorService::class.java))
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, SensorService::class.java))
        }
    }
}
