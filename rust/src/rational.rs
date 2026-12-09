use std::cmp::Ordering;
use std::fmt;

/// Arithmetic errors for exact checked rational operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArithError {
    ZeroDenominator,
    Overflow,
    ParseError(String),
}

impl fmt::Display for ArithError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroDenominator => write!(f, "denominator must be non-zero"),
            Self::Overflow => write!(f, "128-bit rational arithmetic overflow"),
            Self::ParseError(msg) => write!(f, "invalid rational literal: {msg}"),
        }
    }
}

impl std::error::Error for ArithError {}

/// Exact reduced rational number `num / den` backed by checked `i128`.
///
/// Invariants:
/// - `den > 0`
/// - `gcd(|num|, den) == 1`
/// - Zero is canonically represented as `0 / 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rational {
    num: i128,
    den: i128,
}

const fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

impl Rational {
    pub const ZERO: Self = Self { num: 0, den: 1 };
    pub const ONE: Self = Self { num: 1, den: 1 };

    /// Construct a reduced exact rational `num / den`.
    pub fn new(num: i128, den: i128) -> Result<Self, ArithError> {
        if den == 0 {
            return Err(ArithError::ZeroDenominator);
        }
        if num == 0 {
            return Ok(Self::ZERO);
        }
        let (n, d) = if den < 0 {
            (
                num.checked_neg().ok_or(ArithError::Overflow)?,
                den.checked_neg().ok_or(ArithError::Overflow)?,
            )
        } else {
            (num, den)
        };
        let g = gcd_u128(n.unsigned_abs(), d.unsigned_abs());
        let g_i128 = i128::try_from(g).map_err(|_| ArithError::Overflow)?;
        Ok(Self {
            num: n / g_i128,
            den: d / g_i128,
        })
    }

    pub const fn from_int(n: i128) -> Self {
        Self { num: n, den: 1 }
    }

    pub const fn num(self) -> i128 {
        self.num
    }

    pub const fn den(self) -> i128 {
        self.den
    }

    pub const fn is_zero(self) -> bool {
        self.num == 0
    }

    pub const fn is_positive(self) -> bool {
        self.num > 0
    }

    pub const fn is_negative(self) -> bool {
        self.num < 0
    }

    /// Parse exact decimal (`"0.75"`, `"-0.1"`) or fraction (`"3/4"`) string.
    pub fn parse(s: &str) -> Result<Self, ArithError> {
        let trimmed = s.trim();
        if let Some((n_str, d_str)) = trimmed.split_once('/') {
            let n: i128 = n_str
                .trim()
                .parse()
                .map_err(|_| ArithError::ParseError(trimmed.to_string()))?;
            let d: i128 = d_str
                .trim()
                .parse()
                .map_err(|_| ArithError::ParseError(trimmed.to_string()))?;
            return Self::new(n, d);
        }
        if let Some((whole, frac)) = trimmed.split_once('.') {
            let neg = whole.starts_with('-');
            let whole_abs = whole.trim_start_matches(['-', '+']);
            if frac.is_empty()
                || !frac.bytes().all(|b| b.is_ascii_digit())
                || (!whole_abs.is_empty() && !whole_abs.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err(ArithError::ParseError(trimmed.to_string()));
            }
            let scale = 10_i128
                .checked_pow(u32::try_from(frac.len()).map_err(|_| ArithError::Overflow)?)
                .ok_or(ArithError::Overflow)?;
            let w: i128 = if whole_abs.is_empty() {
                0
            } else {
                whole_abs
                    .parse()
                    .map_err(|_| ArithError::ParseError(trimmed.to_string()))?
            };
            let f: i128 = frac
                .parse()
                .map_err(|_| ArithError::ParseError(trimmed.to_string()))?;
            let mag = w
                .checked_mul(scale)
                .and_then(|v| v.checked_add(f))
                .ok_or(ArithError::Overflow)?;
            let signed = if neg {
                mag.checked_neg().ok_or(ArithError::Overflow)?
            } else {
                mag
            };
            return Self::new(signed, scale);
        }
        let n: i128 = trimmed
            .parse()
            .map_err(|_| ArithError::ParseError(trimmed.to_string()))?;
        Ok(Self::from_int(n))
    }

    pub fn checked_neg(self) -> Result<Self, ArithError> {
        Ok(Self {
            num: self.num.checked_neg().ok_or(ArithError::Overflow)?,
            den: self.den,
        })
    }

    pub fn checked_add(self, rhs: Self) -> Result<Self, ArithError> {
        let g = gcd_u128(self.den.unsigned_abs(), rhs.den.unsigned_abs());
        let g_i = i128::try_from(g).map_err(|_| ArithError::Overflow)?;
        let a_den_red = self.den / g_i;
        let b_den_red = rhs.den / g_i;
        let lhs_term = self
            .num
            .checked_mul(b_den_red)
            .ok_or(ArithError::Overflow)?;
        let rhs_term = rhs
            .num
            .checked_mul(a_den_red)
            .ok_or(ArithError::Overflow)?;
        let num = lhs_term.checked_add(rhs_term).ok_or(ArithError::Overflow)?;
        let den = a_den_red
            .checked_mul(rhs.den)
            .ok_or(ArithError::Overflow)?;
        Self::new(num, den)
    }

    pub fn checked_sub(self, rhs: Self) -> Result<Self, ArithError> {
        self.checked_add(rhs.checked_neg()?)
    }

    pub fn checked_mul(self, rhs: Self) -> Result<Self, ArithError> {
        if self.num == 0 || rhs.num == 0 {
            return Ok(Self::ZERO);
        }
        // Cross-cancel before multiplying to prevent unnecessary 128-bit overflow.
        let g1 = gcd_u128(self.num.unsigned_abs(), rhs.den.unsigned_abs());
        let g2 = gcd_u128(rhs.num.unsigned_abs(), self.den.unsigned_abs());
        let g1_i = i128::try_from(g1).map_err(|_| ArithError::Overflow)?;
        let g2_i = i128::try_from(g2).map_err(|_| ArithError::Overflow)?;
        let num = (self.num / g1_i)
            .checked_mul(rhs.num / g2_i)
            .ok_or(ArithError::Overflow)?;
        let den = (self.den / g2_i)
            .checked_mul(rhs.den / g1_i)
            .ok_or(ArithError::Overflow)?;
        Ok(Self { num, den })
    }

    pub fn checked_div(self, rhs: Self) -> Result<Self, ArithError> {
        if rhs.num == 0 {
            return Err(ArithError::ZeroDenominator);
        }
        let inv = Self::new(rhs.den, rhs.num)?;
        self.checked_mul(inv)
    }

    /// Approximate conversion to `f64` for display and diagnostic comparison only.
    pub fn to_f64(self) -> f64 {
        (self.num as f64) / (self.den as f64)
    }

    /// Soundly round downward to denominator `target_den > 0`: returns `q <= self`
    /// with `q.den <= target_den`. Preserves lower-bound soundness without overflow.
    pub fn round_down_to(self, target_den: i128) -> Result<Self, ArithError> {
        if target_den <= 0 {
            return Err(ArithError::ZeroDenominator);
        }
        if self.den <= target_den {
            return Ok(self);
        }
        // Compute floor(self.num * target_den / self.den) using 256-bit product.
        let scale = target_den.unsigned_abs();
        let den = self.den.unsigned_abs();
        let mag = self.num.unsigned_abs();
        let (q_u128, rem) = mul_div_u128_wide(mag, scale, den)?;
        let q = i128::try_from(q_u128).map_err(|_| ArithError::Overflow)?;
        let floored = if self.num >= 0 {
            q
        } else if rem == 0 {
            q.checked_neg().ok_or(ArithError::Overflow)?
        } else {
            q.checked_neg()
                .and_then(|v| v.checked_sub(1))
                .ok_or(ArithError::Overflow)?
        };
        Self::new(floored, target_den)
    }

    /// Soundly round upward to denominator `target_den > 0`: returns `q >= self`
    /// with `q.den <= target_den`. Preserves upper-bound soundness without overflow.
    pub fn round_up_to(self, target_den: i128) -> Result<Self, ArithError> {
        self.checked_neg()?
            .round_down_to(target_den)?
            .checked_neg()
    }
}

/// Exact `(a * b) / d` and remainder `(a * b) % d` for 128-bit unsigned inputs,
/// returning `Err(ArithError::Overflow)` if the quotient exceeds `u128::MAX`.
fn mul_div_u128_wide(a: u128, b: u128, d: u128) -> Result<(u128, u128), ArithError> {
    if d == 0 {
        return Err(ArithError::ZeroDenominator);
    }
    let (hi, lo) = mul_u128_wide(a, b);
    if hi >= d {
        return Err(ArithError::Overflow);
    }
    // Binary long division of 256-bit (hi, lo) by 128-bit d.
    let mut rem: u128 = hi;
    let mut quot: u128 = 0;
    for shift in (0..128).rev() {
        let bit = (lo >> shift) & 1;
        let carry = rem >> 127;
        rem = (rem << 1) | bit;
        quot <<= 1;
        if carry != 0 || rem >= d {
            rem = rem.wrapping_sub(d);
            quot |= 1;
        }
    }
    Ok((quot, rem))
}

/// Exact comparison of two `i128` rationals without 128-bit overflow via 256-bit product.
fn cmp_products(a: i128, b: i128, c: i128, d: i128) -> Ordering {
    // Both b > 0 and d > 0 because denominators are strictly positive.
    match (a.cmp(&0), c.cmp(&0)) {
        (Ordering::Less, Ordering::Equal | Ordering::Greater)
        | (Ordering::Equal, Ordering::Greater) => Ordering::Less,
        (Ordering::Greater, Ordering::Equal | Ordering::Less)
        | (Ordering::Equal, Ordering::Less) => Ordering::Greater,
        (Ordering::Equal, Ordering::Equal) => Ordering::Equal,
        (Ordering::Greater, Ordering::Greater) => {
            mul_u128_wide(a.unsigned_abs(), b.unsigned_abs())
                .cmp(&mul_u128_wide(c.unsigned_abs(), d.unsigned_abs()))
        }
        (Ordering::Less, Ordering::Less) => mul_u128_wide(c.unsigned_abs(), d.unsigned_abs())
            .cmp(&mul_u128_wide(a.unsigned_abs(), b.unsigned_abs())),
    }
}

/// Exact 256-bit unsigned product `(hi, lo)` of two `u128` integers.
const fn mul_u128_wide(x: u128, y: u128) -> (u128, u128) {
    let x_lo = x & 0xFFFF_FFFF_FFFF_FFFF;
    let x_hi = x >> 64;
    let y_lo = y & 0xFFFF_FFFF_FFFF_FFFF;
    let y_hi = y >> 64;

    let p0 = x_lo * y_lo;
    let p1 = x_lo * y_hi;
    let p2 = x_hi * y_lo;
    let p3 = x_hi * y_hi;

    let mid1 = (p0 >> 64) + (p1 & 0xFFFF_FFFF_FFFF_FFFF) + (p2 & 0xFFFF_FFFF_FFFF_FFFF);
    let lo = (p0 & 0xFFFF_FFFF_FFFF_FFFF) | (mid1 << 64);
    let hi = p3 + (p1 >> 64) + (p2 >> 64) + (mid1 >> 64);
    (hi, lo)
}

impl Ord for Rational {
    fn cmp(&self, other: &Self) -> Ordering {
        cmp_products(self.num, other.den, other.num, self.den)
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

/// Closed exact rational interval `[lo, hi]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval {
    pub lo: Rational,
    pub hi: Rational,
}

impl Interval {
    pub const UNIT: Self = Self {
        lo: Rational::ZERO,
        hi: Rational::ONE,
    };

    pub const fn new(lo: Rational, hi: Rational) -> Self {
        Self { lo, hi }
    }

    pub const fn point(q: Rational) -> Self {
        Self { lo: q, hi: q }
    }

    pub fn is_empty(self) -> bool {
        self.lo > self.hi
    }

    pub fn contains(self, q: Rational) -> bool {
        self.lo <= q && q <= self.hi
    }

    pub fn width(self) -> Result<Rational, ArithError> {
        self.hi.checked_sub(self.lo)
    }

    #[must_use]
    pub fn intersect(self, other: Self) -> Self {
        Self {
            lo: self.lo.max(other.lo),
            hi: self.hi.min(other.hi),
        }
    }

    #[must_use]
    pub fn clamp_unit(self) -> Self {
        self.intersect(Self::UNIT)
    }
}

impl fmt::Display for Interval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}, {}]", self.lo, self.hi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_decimals_and_fractions_exactly() {
        let a = Rational::parse("0.1").unwrap();
        let b = Rational::parse("0.2").unwrap();
        let c = Rational::parse("0.3").unwrap();
        assert_eq!(a.checked_add(b).unwrap(), c);
        assert_eq!(Rational::parse("6/8").unwrap(), Rational::new(3, 4).unwrap());
    }

    #[test]
    fn wide_comparison_avoids_overflow() {
        let large = Rational::new(i128::MAX / 4, i128::MAX / 3).unwrap();
        let near = Rational::new(3, 4).unwrap();
        assert!(large < near);
    }

    #[test]
    fn outward_rounding_preserves_enclosure() {
        let q = Rational::new(100, 301).unwrap();
        let lo = q.round_down_to(100).unwrap();
        let hi = q.round_up_to(100).unwrap();
        assert_eq!(lo, Rational::new(33, 100).unwrap());
        assert_eq!(hi, Rational::new(34, 100).unwrap());
        assert!(lo <= q && q <= hi);

        let neg = Rational::new(-100, 301).unwrap();
        let nlo = neg.round_down_to(100).unwrap();
        let nhi = neg.round_up_to(100).unwrap();
        assert_eq!(nlo, Rational::new(-34, 100).unwrap());
        assert_eq!(nhi, Rational::new(-33, 100).unwrap());
        assert!(nlo <= neg && neg <= nhi);
    }
}
