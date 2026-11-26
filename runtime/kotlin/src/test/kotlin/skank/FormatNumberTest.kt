package skank

import kotlin.test.Test
import kotlin.test.assertEquals

// The same cases are tested in every runtime package.
class FormatNumberTest {
    @Test
    fun formatsSpecialValues() {
        assertEquals("0", formatNumber(0.0))
        assertEquals("0", formatNumber(-0.0))
        assertEquals("NaN", formatNumber(Double.NaN))
        assertEquals("Infinity", formatNumber(Double.POSITIVE_INFINITY))
        assertEquals("-Infinity", formatNumber(Double.NEGATIVE_INFINITY))
    }

    @Test
    fun formatsWholeNumbersWithoutAFractionalPart() {
        assertEquals("3", formatNumber(3.0))
        assertEquals("-42", formatNumber(-42.0))
        assertEquals("9007199254740992", formatNumber(9007199254740992.0))
        assertEquals("10000000000000000", formatNumber(1e16))
        assertEquals("100000000000000000000", formatNumber(1e20))
        assertEquals("999999999999999900000", formatNumber(999999999999999900000.0))
    }

    @Test
    fun formatsFractionsWithTheShortestDigitsThatRoundTrip() {
        assertEquals("2.5", formatNumber(2.5))
        assertEquals("-2.5", formatNumber(-2.5))
        assertEquals("0.30000000000000004", formatNumber(0.1 + 0.2))
        assertEquals("0.3333333333333333", formatNumber(1.0 / 3.0))
        assertEquals("12345678.9", formatNumber(12345678.9))
        assertEquals("123456.789", formatNumber(123456.789))
        assertEquals("0.0009", formatNumber(0.0009))
        assertEquals("0.00001", formatNumber(1e-5))
        assertEquals("0.000001", formatNumber(0.000001))
    }

    @Test
    fun usesAnExponentFrom1e21AndBelow1eMinus6() {
        assertEquals("1e+21", formatNumber(1e21))
        assertEquals("1.5e+21", formatNumber(1.5e21))
        assertEquals("1e+300", formatNumber(1e300))
        assertEquals("1.7976931348623157e+308", formatNumber(Double.MAX_VALUE))
        assertEquals("1.5e-7", formatNumber(1.5e-7))
        assertEquals("1e-7", formatNumber(1e-7))
        assertEquals("2.2250738585072014e-308", formatNumber(2.2250738585072014e-308))
    }

    @Test
    fun usesASingleDigitWhereOneRoundTrips() {
        assertEquals("5e-324", formatNumber(Double.MIN_VALUE))
        assertEquals("1e-323", formatNumber(2 * Double.MIN_VALUE))
    }
}
