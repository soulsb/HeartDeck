package io.github.soulsb.heartdeck

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.TimeUnit

/** Sends the heart rate to HeartDeck on a computer, see docs/phone-protocol.md. Never gives up. */
class Computer(
    private val context: Context,
    private val link: Link,
    private val store: Store,
    private val onState: (ComputerState) -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private val networks = context.getSystemService(ConnectivityManager::class.java)
    private val plain = OkHttpClient.Builder()
        .connectTimeout(5, TimeUnit.SECONDS)
        // Without an answer to it the connection counts as lost.
        .pingInterval(5, TimeUnit.SECONDS)
        .build()
    private var client = plain
    private var socket: WebSocket? = null
    private var open = false
    private var failures = 0
    private var stopped = false

    /** A home Wi-Fi without internet is not what the phone uses by default, but the computer is there. */
    private val wifi = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            main.post {
                client = plain.newBuilder().socketFactory(network.socketFactory).build()
                failures = 0
                connect()
            }
        }

        override fun onLost(network: Network) {
            main.post { client = plain }
        }
    }

    fun start() {
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        networks.registerNetworkCallback(request, wifi)
        connect()
    }

    fun stop() {
        stopped = true
        networks.unregisterNetworkCallback(wifi)
        main.removeCallbacksAndMessages(null)
        socket?.close(1000, null)
        socket = null
        onState(ComputerState.NONE)
    }

    fun send(heart: Heart, battery: Int?) {
        if (open) socket?.send(message(heart, battery))
    }

    /** Asks the computer to show this phone and not another sensor. */
    fun ask() {
        store.ask = !(open && socket?.send("""{"type":"use"}""") == true)
    }

    private fun connect() {
        if (stopped) return
        main.removeCallbacksAndMessages(null)
        socket?.cancel()
        open = false
        onState(ComputerState.LOOKING)
        socket = client.newWebSocket(Request.Builder().url(link.bridge).build(), Events())
    }

    private fun later() {
        open = false
        socket = null
        onState(ComputerState.LOOKING)
        failures++
        main.postDelayed(::connect, if (failures < 5) 1000L * failures else 5000L)
    }

    private inner class Events : WebSocketListener() {
        /** Late news of a connection that was replaced are of no interest. */
        private fun here(webSocket: WebSocket, action: () -> Unit) {
            main.post { if (webSocket == socket && !stopped) action() }
        }

        override fun onOpen(webSocket: WebSocket, response: Response) = here(webSocket) {
            open = true
            failures = 0
            webSocket.send(hello(store.id, name()))
            if (store.ask) ask()
        }

        override fun onMessage(webSocket: WebSocket, text: String) = here(webSocket) {
            val used = runCatching { JSONObject(text).getBoolean("used") }.getOrNull() ?: return@here
            onState(if (used) ComputerState.SHOWN else ComputerState.NOT_CHOSEN)
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(1000, null)
            here(webSocket, ::later)
        }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = here(webSocket, ::later)
    }

    /** What the user calls the phone, or its model. */
    private fun name() =
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: Build.MODEL

    companion object {
        fun hello(id: String, name: String): String =
            JSONObject().put("type", "hello").put("id", id).put("name", name).toString()

        fun message(heart: Heart, battery: Int?): String = JSONObject()
            .put("type", "heart")
            .put("bpm", heart.bpm)
            .put("contact", heart.contact ?: JSONObject.NULL)
            .put("rr_ms", JSONArray(heart.rrMs.take(9)))
            .put("battery", battery ?: JSONObject.NULL)
            .toString()
    }
}
