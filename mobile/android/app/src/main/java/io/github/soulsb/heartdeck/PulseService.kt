package io.github.soulsb.heartdeck

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.PowerManager

/** Works while the screen is off: reads the sensor, sends to the computer, draws above games. */
class PulseService : Service(), Source.Listener {
    private lateinit var store: Store
    private lateinit var window: PulseWindow
    private lateinit var awake: PowerManager.WakeLock
    private var source: Source? = null
    private var sensor: String? = null
    private var computer: Computer? = null
    private var link: Link? = null

    override fun onBind(intent: Intent?) = null

    override fun onCreate() {
        store = Store(this)
        window = PulseWindow(this, store)
        val channel = NotificationChannel(CHANNEL, getString(R.string.channel), NotificationManager.IMPORTANCE_LOW)
        channel.setShowBadge(false)
        notifications().createNotificationChannel(channel)
        awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "heartdeck:pulse")
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(1, notification(Now.state), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        } else {
            startForeground(1, notification(Now.state))
        }
        when (intent?.action) {
            STOP -> {
                stopSelf()
                return START_NOT_STICKY
            }
            WINDOW -> store.window = !store.window && PulseWindow.allowed(this)
            USE -> computer?.ask()
        }
        apply()
        return START_STICKY
    }

    /** Makes everything as the saved choice says. Nothing that fits already is disturbed. */
    private fun apply() {
        val wanted = store.sensor ?: return stopSelf()
        if (sensor != wanted) {
            source?.stop()
            sensor = wanted
            Now.change { State(running = true, sensor = SensorState.LOOKING, computer = this.computer) }
            source = (if (wanted == Store.DEMO) Demo(this) else Strap(this, wanted, this)).also { it.start() }
        }
        if (link != store.link) {
            computer?.stop()
            link = store.link
            computer = link?.let { Computer(this, it, store) { state -> Now.change { copy(computer = state) } } }
            computer?.start()
        } else if (store.ask) {
            computer?.ask()
        }
        if (!awake.isHeld) awake.acquire(DAY)
        Now.leave(show)
        Now.follow(show)
    }

    private var drawn: State? = null
    private val show: (State) -> Unit = { state ->
        window.show(state.takeIf { store.window })
        if (drawn != state) {
            drawn = state
            notifications().notify(1, notification(state))
            PulseWidget.show(this, state)
        }
    }

    override fun onDestroy() {
        Now.leave(show)
        source?.stop()
        computer?.stop()
        window.show(null)
        if (awake.isHeld) awake.release()
        Now.change { State() }
        PulseWidget.show(this, Now.state)
    }

    override fun onState(state: SensorState) = Now.change { copy(sensor = state, bpm = null) }

    override fun onHeart(heart: Heart) {
        Now.change {
            if (heart.worn) copy(sensor = SensorState.CONNECTED, bpm = heart.bpm)
            else copy(sensor = SensorState.NO_CONTACT, bpm = null)
        }
        computer?.send(heart, Now.state.battery)
    }

    override fun onBattery(percent: Int) = Now.change { copy(battery = percent) }

    private fun notifications() = getSystemService(NotificationManager::class.java)

    private fun notification(state: State): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val act = { action: String, title: Int ->
            val intent = PendingIntent.getService(this, 0, order(this, action), PendingIntent.FLAG_IMMUTABLE)
            Notification.Action.Builder(null, getString(title), intent).build()
        }
        val title = state.bpm?.let { getString(R.string.bpm_of, it) } ?: getString(words(state.sensor))
        val builder = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_heart)
            .setContentTitle(title)
            .setContentText(getString(words(state.computer)).takeIf { state.computer != ComputerState.NONE })
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setCategory(Notification.CATEGORY_SERVICE)
        if (PulseWindow.allowed(this)) {
            builder.addAction(act(WINDOW, if (store.window) R.string.window_hide else R.string.window_show))
        }
        builder.addAction(act(STOP, R.string.stop))
        if (Build.VERSION.SDK_INT >= 31) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        }
        return builder.build()
    }

    companion object {
        private const val CHANNEL = "pulse"
        private const val STOP = "stop"
        private const val WINDOW = "window"
        private const val USE = "use"
        private const val DAY = 24L * 60 * 60 * 1000

        private fun order(context: Context, action: String?) = Intent(context, PulseService::class.java).setAction(action)

        /** Starts, or takes over what has changed in the [Store]. */
        fun refresh(context: Context) {
            context.startForegroundService(order(context, null))
        }

        fun use(context: Context) {
            context.startForegroundService(order(context, USE))
        }

        fun stop(context: Context) {
            context.stopService(order(context, null))
        }
    }
}

fun words(state: SensorState) = when (state) {
    SensorState.OFF -> R.string.sensor_off
    SensorState.LOOKING -> R.string.sensor_looking
    SensorState.CONNECTED -> R.string.sensor_connected
    SensorState.NO_CONTACT -> R.string.sensor_no_contact
    SensorState.LOST -> R.string.sensor_lost
    SensorState.NO_BLUETOOTH -> R.string.sensor_no_bluetooth
}

fun words(state: ComputerState) = when (state) {
    ComputerState.NONE -> R.string.computer_none
    ComputerState.LOOKING -> R.string.computer_looking
    ComputerState.SHOWN -> R.string.computer_shown
    ComputerState.NOT_CHOSEN -> R.string.computer_not_chosen
}
