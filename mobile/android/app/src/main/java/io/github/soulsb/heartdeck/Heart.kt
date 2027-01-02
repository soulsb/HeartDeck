package io.github.soulsb.heartdeck

/** One packet of a sensor: the Heart Rate Measurement of Bluetooth. The same rules as in hrs.rs. */
data class Heart(val bpm: Int, val contact: Boolean?, val rrMs: List<Int>) {
    /** Some straps never say that they feel skin. Time between beats proves that they do. */
    val worn get() = bpm > 0 && (contact != false || rrMs.isNotEmpty())

    companion object {
        /** Nothing for a packet that is cut off. */
        fun parse(bytes: ByteArray): Heart? {
            var at = 0
            fun byte() = bytes.getOrNull(at++)?.toInt()?.and(0xFF)
            fun word(): Int? {
                val low = byte() ?: return null
                return (byte() ?: return null) * 256 + low
            }
            val flags = byte() ?: return null
            val bpm = (if (flags and 1 != 0) word() else byte()) ?: return null
            val contact = if (flags and 4 != 0) flags and 2 != 0 else null
            if (flags and 8 != 0) word() ?: return null
            val rr = if (flags and 16 != 0) generateSequence(::word).map { (it * 1000 + 512) / 1024 }.toList() else emptyList()
            return Heart(bpm, contact, rr)
        }
    }
}
