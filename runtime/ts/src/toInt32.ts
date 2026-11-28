/**
 * Converts `value` to a 32-bit signed integer the same way on every skank target: ECMAScript's
 * ToInt32, which the bitwise operators apply to their operands. The value is truncated toward
 * zero and wrapped modulo 2^32 into the range -2^31 to 2^31 - 1, and `NaN` and the infinities
 * become 0.
 *
 * TypeScript converts numbers this way natively, so this is only `value | 0`. It exists so
 * every runtime offers the same API.
 */
export function toInt32(value: number): number {
  return value | 0;
}
