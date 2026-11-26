/// Formats `value` as text the same way on every skank target: ECMAScript's Number-to-String
/// conversion, such as `3`, `0.5`, `1e+21`, `1e-7`, `NaN` and `Infinity`, with `-0` as `0`.
///
/// Swift's own `description` differs in layout only, such as `3.0`, `1e+16`, `1e-05`, `inf` and
/// `nan`. Its digits are already the shortest that round-trip, choosing the closest when several
/// are as short, which is the digit string ECMAScript requires.
public func formatNumber(_ value: Double) -> String {
    if value.isNaN {
        return "NaN"
    }
    if value.isInfinite {
        return value < 0 ? "-Infinity" : "Infinity"
    }
    if value == 0 {
        return "0"
    }

    // `description` is `<integer>.<fraction>`, optionally followed by `e<exponent>`.
    var text = Substring(value.magnitude.description)
    var exponent = 0
    if let e = text.firstIndex(of: "e") {
        exponent = Int(text[text.index(after: e)...])!
        text = text[..<e]
    }
    let point = text.firstIndex(of: ".") ?? text.endIndex
    var digits = text[..<point] + text[point...].dropFirst()
    // The value is 0.<digits> × 10^n, as in ECMAScript's definition.
    var n = text.distance(from: text.startIndex, to: point) + exponent
    while digits.first == "0" {
        digits.removeFirst()
        n -= 1
    }
    while digits.last == "0" {
        digits.removeLast()
    }

    let k = digits.count
    let magnitude: String
    if k <= n && n <= 21 {
        magnitude = digits + String(repeating: "0", count: n - k)
    } else if 0 < n && n <= 21 {
        magnitude = digits.prefix(n) + "." + digits.dropFirst(n)
    } else if -6 < n && n <= 0 {
        magnitude = "0." + String(repeating: "0", count: -n) + digits
    } else {
        let e = n - 1
        let mantissa = k == 1 ? String(digits) : digits.prefix(1) + "." + digits.dropFirst()
        magnitude = mantissa + "e" + (e < 0 ? "-" : "+") + String(e.magnitude)
    }
    return value < 0 ? "-" + magnitude : magnitude
}
