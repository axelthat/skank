package skank

/**
 * Formats [value] as text the same way on every skank target: ECMAScript's Number-to-String
 * conversion, such as `3`, `0.5`, `1e+21`, `1e-7`, `NaN` and `Infinity`, with `-0` as `0`.
 *
 * Java's own `toString` differs in layout, such as `3.0`, `1.0E16` and `9.0E-4`. Its digits
 * are the shortest that round-trip, but never fewer than two, so `5e-324` is `4.9E-324`.
 */
fun formatNumber(value: Double): String {
    if (value.isNaN()) return "NaN"
    if (value.isInfinite()) return if (value < 0) "-Infinity" else "Infinity"
    if (value == 0.0) return "0"

    // `toString` is `<integer>.<fraction>`, optionally followed by `E<exponent>`.
    var text = Math.abs(value).toString()
    var exponent = 0
    val e = text.indexOf('E')
    if (e >= 0) {
        exponent = text.substring(e + 1).toInt()
        text = text.substring(0, e)
    }
    val point = text.indexOf('.')
    var digits = text.substring(0, point) + text.substring(point + 1)
    // The value is 0.<digits> × 10^n, as in ECMAScript's definition.
    var n = point + exponent
    val withoutLeadingZeros = digits.trimStart('0')
    n -= digits.length - withoutLeadingZeros.length
    digits = withoutLeadingZeros.trimEnd('0')

    // Where Java printed two digits, one may round-trip too. ECMAScript wants the shortest, and of
    // those the closest, which is the two digits rounded.
    if (digits.length == 2) {
        val rounded = (digits.toInt() + 5) / 10
        val (single, singleN) = if (rounded == 10) "1" to n + 1 else rounded.toString() to n
        if ("0.${single}E$singleN".toDouble() == Math.abs(value)) {
            digits = single
            n = singleN
        }
    }

    val k = digits.length
    val magnitude = when {
        k <= n && n <= 21 -> digits + "0".repeat(n - k)
        0 < n && n <= 21 -> digits.substring(0, n) + "." + digits.substring(n)
        -6 < n && n <= 0 -> "0." + "0".repeat(-n) + digits
        else -> {
            val mantissa = if (k == 1) digits else digits.substring(0, 1) + "." + digits.substring(1)
            val e = n - 1
            mantissa + "e" + (if (e < 0) "-" else "+") + Math.abs(e)
        }
    }
    return if (value < 0) "-$magnitude" else magnitude
}
