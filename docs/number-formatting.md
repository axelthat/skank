# Number formatting

skank has one number type, `Float64`. This document records what
converting a number to text does today, and what is still missing.

## Done: the default conversion

Interpolation converts any value to text, as in `"\(count) items"`.
For a `Float64`, skank defines that text as ECMAScript's
Number-to-String conversion, in every target:

| Value       | Text       |
| ----------- | ---------- |
| `3`         | `3`        |
| `2.5`       | `2.5`      |
| `0.1 + 0.2` | `0.30000000000000004` |
| `1e21`      | `1e+21`    |
| `1e-7`      | `1e-7`     |
| `-0`        | `0`        |
| `1 / 0`     | `Infinity` |
| `0 / 0`     | `NaN`      |

The digits are the shortest that convert back to the same number.
Whole numbers have no `.0`, which suits a language where every
number is a `Float64`. Exponents are used from `1e21` up and below
`1e-6`.

Each target's built-in conversion differs from this, and from the
others:

| Value     | Swift    | Kotlin         | TypeScript          |
| --------- | -------- | -------------- | ------------------- |
| `3`       | `3.0`    | `3.0`          | `3`                 |
| `1e7`     | `10000000.0` | `1.0E7`    | `10000000`          |
| `1e16`    | `1e+16`  | `1.0E16`       | `10000000000000000` |
| `0.00001` | `1e-05`  | `1.0E-5`       | `0.00001`           |
| `-0`      | `-0.0`   | `-0.0`         | `0`                 |
| `1 / 0`   | `inf`    | `Infinity`     | `Infinity`          |
| `0 / 0`   | `nan`    | `NaN`          | `NaN`               |
| `5e-324`  | `5e-324` | `4.9E-324`     | `5e-324`            |

So the conversion is the runtime function `formatNumber`, in
`runtime/swift`, `runtime/kotlin` and `runtime/ts`:

- Swift and Kotlin call `skank.formatNumber(x)` inside each
  interpolation. Each implementation takes the target's own shortest
  digits and lays them out as ECMAScript does. Kotlin also fixes
  Java's rule of printing at least two digits.
- TypeScript interpolates the number directly, because its built-in
  conversion is ECMAScript's. Its `formatNumber` is `String(value)`,
  and it exists only so that all three runtimes have the same API.

The unit tests in each runtime package check the same cases. When the
implementations were written, they also matched Node on 200,021
values, both random bit patterns and typical source-like numbers.

## Not done: controlling the format

skank cannot yet choose how a number looks. Missing are, for example:

- a fixed number of decimal places: `2.5` as `2.50`, `1 / 3` as
  `0.33`
- rounding for display
- zero padding: `7` as `007`
- grouping: `1234567` as `1,234,567`
- percentages and locale-specific formats, such as `1.234,5`

### Open questions

- **Syntax.** skank has no function calls and no format specifiers
  yet. Formatting could be a function, such as
  `formatNumber(price, decimals: 2)`, or a specifier inside an
  interpolation, such as `\(price, decimals: 2)`. Either way it is
  likely the first function-like feature, so its design sets a
  precedent for how skank calls functions.
- **Rounding rule.** Ties need one rule for every target, for example
  half away from zero or half to even. The rule must also say whether
  it applies to the number's exact binary value or to its shortest
  decimal text. `1.005` is actually stored as `1.00499999…`, so the
  two readings give different results.
- **Locale.** skank's own output should probably never depend on the
  machine's locale. Locale-aware formatting, if it is wanted at all,
  should be explicit.

### Target behavior to work around

The targets' built-in fixed-decimal formatting disagrees too, so it
needs the same treatment as the default conversion: one runtime
implementation per target, tested against the same cases.

| Value   | Swift `String(format: "%.2f")` | Kotlin `"%.2f".format` | TypeScript `toFixed(2)` |
| ------- | ------------------------------ | ---------------------- | ----------------------- |
| `1.005` | `1.00`                         | `1.01`                 | `1.00`                  |
| `0.125` | `0.12`                         | `0.13`                 | `0.13`                  |

- Swift rounds the exact binary value, and breaks exact ties to even.
- Kotlin, through Java, rounds the shortest decimal text, and breaks
  ties up.
- TypeScript rounds the exact binary value, and breaks exact ties up.
- Kotlin's `format` also uses the machine's default locale, so with
  German settings `1.005` becomes `1,01`.

These results were measured with Swift 6.4.2, Kotlin 2.4.21 on
OpenJDK 27, and Node 26 with TypeScript 7.0.2.
