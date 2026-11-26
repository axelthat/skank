import { describe, expect, test } from "vitest";
import { formatNumber } from "../src/index.js";

// The same cases are tested in every runtime package.
describe("formatNumber", () => {
  test("formats special values", () => {
    expect(formatNumber(0)).toBe("0");
    expect(formatNumber(-0)).toBe("0");
    expect(formatNumber(Number.NaN)).toBe("NaN");
    expect(formatNumber(Infinity)).toBe("Infinity");
    expect(formatNumber(-Infinity)).toBe("-Infinity");
  });

  test("formats whole numbers without a fractional part", () => {
    expect(formatNumber(3)).toBe("3");
    expect(formatNumber(-42)).toBe("-42");
    expect(formatNumber(2 ** 53)).toBe("9007199254740992");
    expect(formatNumber(1e16)).toBe("10000000000000000");
    expect(formatNumber(1e20)).toBe("100000000000000000000");
    expect(formatNumber(999999999999999900000)).toBe("999999999999999900000");
  });

  test("formats fractions with the shortest digits that round-trip", () => {
    expect(formatNumber(2.5)).toBe("2.5");
    expect(formatNumber(-2.5)).toBe("-2.5");
    expect(formatNumber(0.1 + 0.2)).toBe("0.30000000000000004");
    expect(formatNumber(1 / 3)).toBe("0.3333333333333333");
    expect(formatNumber(12345678.9)).toBe("12345678.9");
    expect(formatNumber(123456.789)).toBe("123456.789");
    expect(formatNumber(0.0009)).toBe("0.0009");
    expect(formatNumber(1e-5)).toBe("0.00001");
    expect(formatNumber(0.000001)).toBe("0.000001");
  });

  test("uses an exponent from 1e21 and below 1e-6", () => {
    expect(formatNumber(1e21)).toBe("1e+21");
    expect(formatNumber(1.5e21)).toBe("1.5e+21");
    expect(formatNumber(1e300)).toBe("1e+300");
    expect(formatNumber(Number.MAX_VALUE)).toBe("1.7976931348623157e+308");
    expect(formatNumber(1.5e-7)).toBe("1.5e-7");
    expect(formatNumber(1e-7)).toBe("1e-7");
    expect(formatNumber(2.2250738585072014e-308)).toBe("2.2250738585072014e-308");
  });

  test("uses a single digit where one round-trips", () => {
    expect(formatNumber(Number.MIN_VALUE)).toBe("5e-324");
    expect(formatNumber(2 * Number.MIN_VALUE)).toBe("1e-323");
  });
});
