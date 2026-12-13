import fc from "fast-check";
import { expect, test } from "vitest";
import {
  calcLineAmountPaise,
  calcTaxPaise,
  parseDateToISO,
  parseQtyMilli,
  rupeesToPaise,
  signedRupeesToPaise,
} from "../src/lib/ipc";

const options = { seed: 31809, numRuns: 4_096 };
const roundedRatio = (numerator: bigint, denominator: bigint) => {
  const floor = numerator / denominator;
  const remainder = numerator % denominator;
  return Number(floor + (remainder * 2n >= denominator ? 1n : 0n));
};

test("line and tax rounding agree with exact integer arithmetic", () => {
  fc.assert(
    fc.property(
      fc.integer({ min: 1, max: 1_000_000_000 }),
      fc.integer({ min: 1, max: 1_000_000_000 }),
      fc.integer({ min: 1, max: 10_000 }),
      (quantity, price, rate) => {
        const expected = roundedRatio(BigInt(quantity) * BigInt(price), 1_000n);
        expect(calcLineAmountPaise(quantity, price)).toBe(expected);
        expect(calcTaxPaise(expected, rate)).toBe(
          roundedRatio(BigInt(expected) * BigInt(rate), 10_000n),
        );
      },
    ),
    {
      ...options,
      examples: [[90_625_001, 100_000_499, 1]],
    },
  );
});

test("currency and quantity inputs agree with a rational oracle", () => {
  fc.assert(
    fc.property(
      fc.integer({ min: 1, max: 999_999_999 }),
      fc.integer({ min: 0, max: 99_999 }),
      (whole, fraction) => {
        const input = `${whole}.${String(fraction).padStart(5, "0")}`;
        const exact = BigInt(whole) * 100_000n + BigInt(fraction);
        expect(rupeesToPaise(input)).toBe(roundedRatio(exact, 1_000n));
        expect(signedRupeesToPaise(`-${input}`)).toBe(-roundedRatio(exact, 1_000n));
        expect(parseQtyMilli(input)).toBe(roundedRatio(exact, 100n));
      },
    ),
    options,
  );
});

test("calendar dates agree with the UTC Gregorian calendar across leap and FY boundaries", () => {
  fc.assert(
    fc.property(
      fc.integer({ min: 1900, max: 2199 }),
      fc.integer({ min: 1, max: 12 }),
      fc.integer({ min: 1, max: 32 }),
      (year, month, day) => {
        const utc = new Date(Date.UTC(year, month - 1, day));
        const expected = year <= 2100 && utc.getUTCMonth() === month - 1 && utc.getUTCDate() === day
          ? utc.toISOString().slice(0, 10)
          : null;
        expect(parseDateToISO(`${day}/${month}/${year}`)).toBe(expected);
      },
    ),
    { ...options, examples: [[1900, 2, 29], [2000, 2, 29], [2026, 3, 31], [2026, 4, 1], [2101, 1, 1]] },
  );
});
