package io.github.soulsb.heartdeck

/** The link in the QR code of HeartDeck on a computer, like `http://192.168.1.20:47820/abcdefghjkmn/`. */
data class Link(val address: String, val port: Int, val key: String) {
    val url get() = "http://$address:$port/$key/"
    val bridge get() = "http://$address:$port/$key/bridge"

    companion object {
        private val SHAPE = Regex("""http://(\d{1,3}(?:\.\d{1,3}){3}):(\d{1,5})/([a-z0-9]{12})/?""")

        /** Nothing for every other code, and for computers outside of the home network. */
        fun parse(text: String): Link? {
            val (address, port, key) = SHAPE.matchEntire(text.trim())?.destructured ?: return null
            val parts = address.split('.').map { it.toInt() }
            val home = parts.all { it < 256 } &&
                (parts[0] == 10 || parts[0] == 192 && parts[1] == 168 || parts[0] == 172 && parts[1] in 16..31)
            val number = port.toInt()
            return if (home && number in 1..65535) Link(address, number, key) else null
        }
    }
}
