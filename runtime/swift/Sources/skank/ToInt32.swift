/// Converts `value` to a 32-bit signed integer the same way on every skank target: ECMAScript's
/// ToInt32, which the bitwise operators apply to their operands. The value is truncated toward
/// zero and wrapped modulo 2^32 into the range -2^31 to 2^31 - 1, and NaN and the infinities
/// become 0.
///
/// Swift's own `Int32(value)` traps on a value out of range, NaN and the infinities.
public func toInt32(_ value: Double) -> Int32 {
    guard value.isFinite else {
        return 0
    }
    // The remainder is exact and below 2^32 in magnitude, so it fits an Int64, which truncates
    // its fraction. The low 32 bits of the integer are the result.
    let wrapped = value.truncatingRemainder(dividingBy: 4_294_967_296)
    return Int32(truncatingIfNeeded: Int64(wrapped))
}
