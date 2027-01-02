package io.github.soulsb.heartdeck

import android.Manifest
import android.animation.ObjectAnimator
import android.animation.PropertyValuesHolder
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.appwidget.AppWidgetManager
import android.bluetooth.BluetoothAdapter
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.widget.Button
import android.widget.CompoundButton
import android.widget.TextView
import androidx.core.net.toUri
import androidx.core.view.isVisible
import com.google.zxing.integration.android.IntentIntegrator

/** The only screen: the heart rate, where it comes from and where it goes. */
class MainActivity : Activity() {
    private lateinit var store: Store
    private lateinit var search: Search
    private lateinit var beating: ObjectAnimator
    private val show: (State) -> Unit = ::show

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        setContentView(R.layout.main)
        store = Store(this)
        search = Search(this, ::list)
        keepClearOfBars(findViewById(R.id.page))

        val heart = findViewById<View>(R.id.heart)
        beating = ObjectAnimator.ofPropertyValuesHolder(
            heart,
            PropertyValuesHolder.ofFloat(View.SCALE_X, 1f, 1.1f, 1f),
            PropertyValuesHolder.ofFloat(View.SCALE_Y, 1f, 1.1f, 1f),
        ).apply { repeatCount = ValueAnimator.INFINITE }

        click(R.id.find) { find() }
        click(R.id.find_stop) { search.stop() }
        click(R.id.demo) { choose(Store.DEMO, getString(R.string.demo)) }
        click(R.id.sensor_change) { change() }
        click(R.id.pair) { pair() }
        click(R.id.use) { PulseService.use(this) }
        click(R.id.computer_forget) { askToForget() }
        click(R.id.widget_add) { addWidget() }
        click(R.id.battery_row) { openAppSettings() }
        click(R.id.power) { power() }
        findViewById<CompoundButton>(R.id.window_switch).setOnClickListener { switchWindow() }
        takeTestOrders()
    }

    override fun onStart() {
        super.onStart()
        Now.follow(show)
        // Chosen once, the sensor starts together with the app.
        if (store.sensor != null && !Now.state.running && allowed()) PulseService.refresh(this)
    }

    override fun onStop() {
        super.onStop()
        Now.leave(show)
        search.stop()
    }

    private fun click(id: Int, action: () -> Unit) = findViewById<View>(id).setOnClickListener { action() }

    private fun keepClearOfBars(page: View) {
        if (Build.VERSION.SDK_INT < 30) return
        window.setDecorFitsSystemWindows(false)
        page.setOnApplyWindowInsetsListener { view, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            WindowInsets.CONSUMED
        }
    }

    // What is on the screen

    private fun show(state: State) {
        val chosen = store.sensor != null
        val live = state.bpm != null
        text(R.id.bpm, state.bpm?.toString() ?: getString(R.string.no_bpm))
        findViewById<View>(R.id.bpm).alpha = if (live) 1f else 0.25f
        text(
            R.id.bpm_note,
            getString(
                when {
                    live -> R.string.bpm
                    !chosen -> R.string.start_hint
                    !state.running -> R.string.sensor_off
                    else -> words(state.sensor)
                },
            ),
        )
        beat(state.bpm)

        visible(R.id.sensor_none, !chosen && !search.active)
        visible(R.id.sensor_row, chosen && !search.active)
        text(R.id.sensor_name, store.sensorName)
        val battery = state.battery?.let { getString(R.string.battery_of, it) }
        text(R.id.sensor_state, listOfNotNull(getString(words(state.sensor)), battery).joinToString(" · "))

        val paired = store.link != null
        visible(R.id.pair_block, !paired)
        visible(R.id.computer_row, paired)
        val computer = if (paired && state.computer == ComputerState.NONE) R.string.computer_off else words(state.computer)
        text(R.id.computer_state, getString(computer))
        visible(R.id.use, state.computer == ComputerState.NOT_CHOSEN)
        visible(R.id.computer_help, state.computer == ComputerState.LOOKING)

        findViewById<CompoundButton>(R.id.window_switch).isChecked = store.window && PulseWindow.allowed(this)
        visible(R.id.battery_row, chosen && !unlimited())
        visible(R.id.power, chosen)
        findViewById<Button>(R.id.power).setText(if (state.running) R.string.stop else R.string.start)
    }

    private fun text(id: Int, value: String) {
        val view = findViewById<TextView>(id)
        if (view.text.toString() != value) view.text = value
    }

    private fun visible(id: Int, on: Boolean) {
        findViewById<View>(id).isVisible = on
    }

    private fun beat(bpm: Int?) {
        if (bpm == null) return beating.cancel()
        beating.duration = 60_000L / bpm
        if (!beating.isStarted) beating.start()
    }

    private fun list(found: Map<String, String>, active: Boolean) {
        visible(R.id.found, active)
        visible(R.id.found_note, found.isEmpty())
        val rows = findViewById<ViewGroup>(R.id.found_rows)
        rows.removeAllViews()
        for ((address, name) in found) {
            val row = layoutInflater.inflate(R.layout.found, rows, false) as Button
            row.text = name
            row.setOnClickListener { choose(address, name) }
            rows.addView(row)
        }
        show(Now.state)
    }

    // What the buttons do

    private fun choose(address: String, name: String) {
        store.sensor = address
        store.sensorName = name
        search.stop()
        start()
    }

    private fun start() {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
        PulseService.refresh(this)
        show(Now.state)
    }

    private fun change() {
        PulseService.stop(this)
        store.sensor = null
        find()
        show(Now.state)
    }

    private fun power() {
        if (Now.state.running) PulseService.stop(this) else if (allowed()) start() else ask(START)
    }

    private fun needed() = when {
        store.sensor == Store.DEMO -> emptyList()
        else -> bluetoothPermissions()
    }

    private fun bluetoothPermissions() =
        if (Build.VERSION.SDK_INT >= 31) listOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
        else listOf(Manifest.permission.ACCESS_FINE_LOCATION)

    private fun missing(permissions: List<String>) =
        permissions.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }

    private fun allowed() = missing(needed()).isEmpty()

    private fun ask(why: Int) = requestPermissions(bluetoothPermissions().toTypedArray(), why)

    @SuppressLint("MissingPermission")
    private fun find() {
        if (missing(bluetoothPermissions()).isNotEmpty()) return ask(FIND)
        val adapter = bluetooth() ?: return tell(R.string.sensor_no_bluetooth, null)
        if (!adapter.isEnabled) {
            @Suppress("DEPRECATION")
            return startActivityForResult(Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE), FIND)
        }
        // Old versions of Android find nothing while the location is off, and do not say so.
        val location = getSystemService(LocationManager::class.java)
        if (Build.VERSION.SDK_INT in 28..30 && location?.isLocationEnabled == false) {
            return tell(R.string.location_off, Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS))
        }
        search.start()
    }

    override fun onRequestPermissionsResult(why: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(why, permissions, results)
        if (why == 0) return
        when {
            missing(bluetoothPermissions()).isNotEmpty() ->
                // Asked twice, the system does not ask again.
                tell(R.string.bluetooth_denied, appSettings())
            why == FIND -> find()
            why == START -> start()
        }
    }

    private fun pair() {
        @Suppress("DEPRECATION")
        IntentIntegrator(this)
            .setDesiredBarcodeFormats(IntentIntegrator.QR_CODE)
            .setPrompt(getString(R.string.scan))
            .setBeepEnabled(false)
            .setOrientationLocked(false)
            .initiateScan()
    }

    @Deprecated("The way without one more library")
    override fun onActivityResult(why: Int, result: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(why, result, data)
        if (why == FIND) {
            if (result == RESULT_OK) find()
            return
        }
        val text = IntentIntegrator.parseActivityResult(why, result, data)?.contents ?: return
        val link = Link.parse(text) ?: return tell(R.string.wrong_code, null)
        connect(link)
    }

    private fun connect(link: Link) {
        store.link = link
        store.ask = true
        if (store.sensor != null && allowed()) PulseService.refresh(this)
        show(Now.state)
    }

    private fun askToForget() {
        AlertDialog.Builder(this)
            .setTitle(R.string.computer_forget_title)
            .setPositiveButton(R.string.computer_forget) { _, _ ->
                store.link = null
                if (Now.state.running) PulseService.refresh(this)
                show(Now.state)
            }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }

    private fun switchWindow() {
        val switch = findViewById<CompoundButton>(R.id.window_switch)
        if (switch.isChecked && !PulseWindow.allowed(this)) {
            switch.isChecked = false
            val ask = Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, "package:$packageName".toUri())
            return tell(R.string.window_ask, ask)
        }
        store.window = switch.isChecked
        if (Now.state.running) PulseService.refresh(this)
    }

    private fun addWidget() {
        val manager = AppWidgetManager.getInstance(this)
        if (manager?.isRequestPinAppWidgetSupported == true) {
            manager.requestPinAppWidget(ComponentName(this, PulseWidget::class.java), null, null)
        } else {
            tell(R.string.widget_by_hand, null)
        }
    }

    private fun unlimited() = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)

    private fun appSettings() = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:$packageName".toUri())

    private fun openAppSettings() = tell(R.string.battery_text, appSettings())

    /** A short explanation, and the page of the system settings where it can be changed. */
    private fun tell(text: Int, settings: Intent?) {
        val dialog = AlertDialog.Builder(this).setMessage(text)
        if (settings == null) {
            dialog.setPositiveButton(android.R.string.ok, null)
        } else {
            dialog.setPositiveButton(R.string.open_settings) { _, _ -> startActivity(settings) }
            dialog.setNegativeButton(android.R.string.cancel, null)
        }
        dialog.show()
    }

    /** The automatic test has neither a camera nor a sensor. Not in the app that people get. */
    private fun takeTestOrders() {
        if (!BuildConfig.DEBUG) return
        intent.getStringExtra("link")?.let(Link::parse)?.let {
            store.link = it
            store.ask = true
        }
        if (intent.getBooleanExtra("window", false)) store.window = true
        if (intent.getBooleanExtra("demo", false)) choose(Store.DEMO, getString(R.string.demo))
    }

    private companion object {
        const val FIND = 1
        const val START = 2
    }
}
