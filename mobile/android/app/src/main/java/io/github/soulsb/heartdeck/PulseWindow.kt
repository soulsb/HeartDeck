package io.github.soulsb.heartdeck

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.PixelFormat
import android.provider.Settings
import android.view.Gravity
import android.view.LayoutInflater
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.TextView

/** The small heart rate above a game. Can be dragged anywhere and stays there. */
@SuppressLint("RtlHardcoded") // Its place is counted from the left in every language.
class PulseWindow(private val context: Context, private val store: Store) {
    private val manager = context.getSystemService(WindowManager::class.java)
    private var view: View? = null
    private val place = WindowManager.LayoutParams(
        WindowManager.LayoutParams.WRAP_CONTENT,
        WindowManager.LayoutParams.WRAP_CONTENT,
        WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
        PixelFormat.TRANSLUCENT,
    ).apply { gravity = Gravity.TOP or Gravity.LEFT }

    /** Nothing hides it. */
    fun show(state: State?) {
        if (state == null || !allowed(context)) {
            view?.let(manager::removeView)
            view = null
            return
        }
        val shown = view ?: create().also { view = it }
        shown.findViewById<TextView>(R.id.window_bpm).text = state.bpm?.toString() ?: context.getString(R.string.no_bpm)
        shown.alpha = if (state.bpm == null) 0.6f else 1f
    }

    @SuppressLint("InflateParams", "ClickableViewAccessibility") // It has no parent, and is only dragged.
    private fun create(): View {
        val created = LayoutInflater.from(context).inflate(R.layout.window, null)
        place.x = store.windowX
        place.y = store.windowY
        var (startX, startY) = 0f to 0f
        created.setOnTouchListener { _, event ->
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    startX = place.x - event.rawX
                    startY = place.y - event.rawY
                }
                MotionEvent.ACTION_MOVE -> {
                    val screen = context.resources.displayMetrics
                    // Never out of reach, also after the phone is turned.
                    place.x = (startX + event.rawX).toInt().coerceIn(0, maxOf(0, screen.widthPixels - created.width))
                    place.y = (startY + event.rawY).toInt().coerceIn(0, maxOf(0, screen.heightPixels - created.height))
                    manager.updateViewLayout(created, place)
                }
                MotionEvent.ACTION_UP -> {
                    store.windowX = place.x
                    store.windowY = place.y
                }
            }
            true
        }
        manager.addView(created, place)
        return created
    }

    companion object {
        fun allowed(context: Context) = Settings.canDrawOverlays(context)
    }
}
