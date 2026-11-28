package skank

/**
 * Converts [value] to a 32-bit signed integer the same way on every skank target: ECMAScript's
 * ToInt32, which the bitwise operators apply to their operands. The value is truncated toward
 * zero and wrapped modulo 2^32 into the range -2^31 to 2^31 - 1, and NaN and the infinities
 * become 0.
 *
 * Kotlin's own `toInt` clamps a value out of range to the nearest limit instead of wrapping it.
 */
fun toInt32(value: Double): Int {
    if (!value.isFinite()) return 0
    // The remainder is exact and below 2^32 in magnitude, so it fits a Long, which truncates its
    // fraction. The low 32 bits of the integer are the result.
    return (value % 4_294_967_296.0).toLong().toInt()
}
