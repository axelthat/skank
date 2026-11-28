package skank

import kotlin.test.Test
import kotlin.test.assertEquals

// The same cases are tested in every runtime package.
class ToInt32Test {
    @Test
    fun keepsIntegersInRange() {
        assertEquals(0, toInt32(0.0))
        assertEquals(1, toInt32(1.0))
        assertEquals(-1, toInt32(-1.0))
        assertEquals(2147483647, toInt32(2147483647.0))
        assertEquals(-2147483648, toInt32(-2147483648.0))
    }

    @Test
    fun truncatesFractionsTowardZero() {
        assertEquals(0, toInt32(0.5))
        assertEquals(0, toInt32(-0.5))
        assertEquals(1, toInt32(1.9))
        assertEquals(-1, toInt32(-1.9))
        assertEquals(2147483647, toInt32(2147483647.9))
        assertEquals(-2147483648, toInt32(-2147483648.9))
        assertEquals(0, toInt32(5e-324))
    }

    @Test
    fun wrapsValuesOutOfRangeModulo2To32() {
        assertEquals(-2147483648, toInt32(2147483648.0))
        assertEquals(2147483647, toInt32(-2147483649.0))
        assertEquals(-1, toInt32(4294967295.0))
        assertEquals(0, toInt32(4294967296.0))
        assertEquals(1, toInt32(4294967297.5))
        assertEquals(-1, toInt32(-4294967297.5))
        assertEquals(1410065408, toInt32(1e10))
        assertEquals(-1410065408, toInt32(-1e10))
        assertEquals(-1097262572, toInt32(123456789012.75))
        assertEquals(2, toInt32(9007199254740994.0))
        assertEquals(0, toInt32(1e300))
        assertEquals(0, toInt32(Double.MAX_VALUE))
    }

    @Test
    fun convertsZeroNaNAndTheInfinitiesTo0() {
        // An Int has no negative zero, so -0 can only become 0.
        assertEquals(0, toInt32(-0.0))
        assertEquals(0, toInt32(Double.NaN))
        assertEquals(0, toInt32(Double.POSITIVE_INFINITY))
        assertEquals(0, toInt32(Double.NEGATIVE_INFINITY))
    }
}
