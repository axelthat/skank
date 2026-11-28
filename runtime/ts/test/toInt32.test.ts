import { describe, expect, test } from "vitest";
import { toInt32 } from "../src/index.js";

// The same cases are tested in every runtime package.
describe("toInt32", () => {
  test("keeps integers in range", () => {
    expect(toInt32(0)).toBe(0);
    expect(toInt32(1)).toBe(1);
    expect(toInt32(-1)).toBe(-1);
    expect(toInt32(2147483647)).toBe(2147483647);
    expect(toInt32(-2147483648)).toBe(-2147483648);
  });

  test("truncates fractions toward zero", () => {
    expect(toInt32(0.5)).toBe(0);
    expect(toInt32(-0.5)).toBe(0);
    expect(toInt32(1.9)).toBe(1);
    expect(toInt32(-1.9)).toBe(-1);
    expect(toInt32(2147483647.9)).toBe(2147483647);
    expect(toInt32(-2147483648.9)).toBe(-2147483648);
    expect(toInt32(5e-324)).toBe(0);
  });

  test("wraps values out of range modulo 2^32", () => {
    expect(toInt32(2147483648)).toBe(-2147483648);
    expect(toInt32(-2147483649)).toBe(2147483647);
    expect(toInt32(4294967295)).toBe(-1);
    expect(toInt32(4294967296)).toBe(0);
    expect(toInt32(4294967297.5)).toBe(1);
    expect(toInt32(-4294967297.5)).toBe(-1);
    expect(toInt32(1e10)).toBe(1410065408);
    expect(toInt32(-1e10)).toBe(-1410065408);
    expect(toInt32(123456789012.75)).toBe(-1097262572);
    expect(toInt32(2 ** 53 + 2)).toBe(2);
    expect(toInt32(1e300)).toBe(0);
    expect(toInt32(Number.MAX_VALUE)).toBe(0);
  });

  test("converts zero, NaN and the infinities to 0", () => {
    expect(toInt32(-0)).toBe(0);
    expect(Object.is(toInt32(-0), -0)).toBe(false);
    expect(toInt32(Number.NaN)).toBe(0);
    expect(toInt32(Infinity)).toBe(0);
    expect(toInt32(-Infinity)).toBe(0);
  });
});
