import Testing
import skank

// The same cases are tested in every runtime package.
@Suite struct FormatNumberTests {
    @Test func formatsSpecialValues() {
        #expect(formatNumber(0) == "0")
        #expect(formatNumber(-0.0) == "0")
        #expect(formatNumber(.nan) == "NaN")
        #expect(formatNumber(.infinity) == "Infinity")
        #expect(formatNumber(-.infinity) == "-Infinity")
    }

    @Test func formatsWholeNumbersWithoutAFractionalPart() {
        #expect(formatNumber(3) == "3")
        #expect(formatNumber(-42) == "-42")
        #expect(formatNumber(9007199254740992) == "9007199254740992")
        #expect(formatNumber(1e16) == "10000000000000000")
        #expect(formatNumber(1e20) == "100000000000000000000")
        #expect(formatNumber(999999999999999900000) == "999999999999999900000")
    }

    @Test func formatsFractionsWithTheShortestDigitsThatRoundTrip() {
        #expect(formatNumber(2.5) == "2.5")
        #expect(formatNumber(-2.5) == "-2.5")
        #expect(formatNumber(0.1 + 0.2) == "0.30000000000000004")
        #expect(formatNumber(1.0 / 3.0) == "0.3333333333333333")
        #expect(formatNumber(12345678.9) == "12345678.9")
        #expect(formatNumber(123456.789) == "123456.789")
        #expect(formatNumber(0.0009) == "0.0009")
        #expect(formatNumber(1e-5) == "0.00001")
        #expect(formatNumber(0.000001) == "0.000001")
    }

    @Test func usesAnExponentFrom1e21AndBelow1eMinus6() {
        #expect(formatNumber(1e21) == "1e+21")
        #expect(formatNumber(1.5e21) == "1.5e+21")
        #expect(formatNumber(1e300) == "1e+300")
        #expect(formatNumber(.greatestFiniteMagnitude) == "1.7976931348623157e+308")
        #expect(formatNumber(1.5e-7) == "1.5e-7")
        #expect(formatNumber(1e-7) == "1e-7")
        #expect(formatNumber(2.2250738585072014e-308) == "2.2250738585072014e-308")
    }

    @Test func usesASingleDigitWhereOneRoundTrips() {
        #expect(formatNumber(.leastNonzeroMagnitude) == "5e-324")
        #expect(formatNumber(2 * .leastNonzeroMagnitude) == "1e-323")
    }
}
