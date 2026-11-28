import Testing
import skank

// The same cases are tested in every runtime package.
@Suite struct ToInt32Tests {
    @Test func keepsIntegersInRange() {
        #expect(toInt32(0) == 0)
        #expect(toInt32(1) == 1)
        #expect(toInt32(-1) == -1)
        #expect(toInt32(2147483647) == 2147483647)
        #expect(toInt32(-2147483648) == -2147483648)
    }

    @Test func truncatesFractionsTowardZero() {
        #expect(toInt32(0.5) == 0)
        #expect(toInt32(-0.5) == 0)
        #expect(toInt32(1.9) == 1)
        #expect(toInt32(-1.9) == -1)
        #expect(toInt32(2147483647.9) == 2147483647)
        #expect(toInt32(-2147483648.9) == -2147483648)
        #expect(toInt32(5e-324) == 0)
    }

    @Test func wrapsValuesOutOfRangeModulo2To32() {
        #expect(toInt32(2147483648) == -2147483648)
        #expect(toInt32(-2147483649) == 2147483647)
        #expect(toInt32(4294967295) == -1)
        #expect(toInt32(4294967296) == 0)
        #expect(toInt32(4294967297.5) == 1)
        #expect(toInt32(-4294967297.5) == -1)
        #expect(toInt32(1e10) == 1410065408)
        #expect(toInt32(-1e10) == -1410065408)
        #expect(toInt32(123456789012.75) == -1097262572)
        #expect(toInt32(9007199254740994) == 2)
        #expect(toInt32(1e300) == 0)
        #expect(toInt32(.greatestFiniteMagnitude) == 0)
    }

    @Test func convertsZeroNaNAndTheInfinitiesTo0() {
        // An Int32 has no negative zero, so -0 can only become 0.
        #expect(toInt32(-0.0) == 0)
        #expect(toInt32(.nan) == 0)
        #expect(toInt32(.infinity) == 0)
        #expect(toInt32(-.infinity) == 0)
    }
}
