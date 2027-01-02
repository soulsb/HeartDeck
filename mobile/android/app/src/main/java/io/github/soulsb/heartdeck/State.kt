package io.github.soulsb.heartdeck

import android.os.Handler
import android.os.Looper

enum class SensorState { OFF, LOOKING, CONNECTED, NO_CONTACT, LOST, NO_BLUETOOTH }

enum class ComputerState { NONE, LOOKING, SHOWN, NOT_CHOSEN }

/** What everything in the app shows: the screen, the window above a game, the widget, the notification. */
data class State(
    val running: Boolean = false,
    val sensor: SensorState = SensorState.OFF,
    val bpm: Int? = null,
    val battery: Int? = null,
    val computer: ComputerState = ComputerState.NONE,
)

/** The one current state. Used from the main thread only. */
object Now {
    private val listeners = mutableSetOf<(State) -> Unit>()
    private val main = Handler(Looper.getMainLooper())

    var state = State()
        private set

    fun change(edit: State.() -> State) {
        check(Looper.myLooper() == main.looper)
        val next = state.edit()
        if (next == state) return
        state = next
        listeners.toList().forEach { it(next) }
    }

    fun follow(listener: (State) -> Unit) {
        listeners += listener
        listener(state)
    }

    fun leave(listener: (State) -> Unit) {
        listeners -= listener
    }
}
