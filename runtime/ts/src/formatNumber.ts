/**
 * Formats `value` as text the same way on every skank target: ECMAScript's Number-to-String
 * conversion, such as `3`, `0.5`, `1e+21`, `1e-7`, `NaN` and `Infinity`, with `-0` as `0`.
 *
 * TypeScript converts numbers this way natively, so this is only `String(value)`. It exists so
 * every runtime offers the same API.
 */
export function formatNumber(value: number): string {
  return String(value);
}
