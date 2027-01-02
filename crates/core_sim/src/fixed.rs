use core::ops::{Add, Div, Mul, Neg, Sub};
use serde::{Deserialize, Serialize};

/// Fixed-point 64-bit signed number with 4 decimal places (`SCALE = 10_000`).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Fixed64(pub i64);

impl Fixed64 {
    pub const SCALE: i64 = 10_000;
    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(Self::SCALE);

    #[inline]
    pub const fn from_int(v: i64) -> Self {
        let wide = (v as i128).saturating_mul(Self::SCALE as i128);
        Self(Self::clamp_i128(wide))
    }

    #[inline]
    pub const fn from_raw(raw: i64) -> Self {
        Self(raw)
    }

    #[inline]
    pub const fn raw(self) -> i64 {
        self.0
    }

    #[inline]
    const fn clamp_i128(v: i128) -> i64 {
        if v > i64::MAX as i128 {
            i64::MAX
        } else if v < i64::MIN as i128 {
            i64::MIN
        } else {
            v as i64
        }
    }
}

impl Mul for Fixed64 {
    type Output = Self;

    #[inline]
    fn mul(self, rhs: Self) -> Self {
        let wide = (self.0 as i128) * (rhs.0 as i128) / (Self::SCALE as i128);
        debug_assert!(
            wide <= i64::MAX as i128 && wide >= i64::MIN as i128,
            "Fixed64::mul overflow"
        );
        Self(Self::clamp_i128(wide))
    }
}

impl Div for Fixed64 {
    type Output = Self;

    #[inline]
    fn div(self, rhs: Self) -> Self {
        debug_assert!(rhs.0 != 0, "Fixed64::div division by zero");
        if rhs.0 == 0 {
            return if self.0 >= 0 {
                Self(i64::MAX)
            } else {
                Self(i64::MIN)
            };
        }
        let wide = ((self.0 as i128) * (Self::SCALE as i128)) / (rhs.0 as i128);
        debug_assert!(
            wide <= i64::MAX as i128 && wide >= i64::MIN as i128,
            "Fixed64::div overflow"
        );
        Self(Self::clamp_i128(wide))
    }
}

impl Add for Fixed64 {
    type Output = Self;

    #[inline]
    fn add(self, rhs: Self) -> Self {
        let wide = (self.0 as i128) + (rhs.0 as i128);
        debug_assert!(
            wide <= i64::MAX as i128 && wide >= i64::MIN as i128,
            "Fixed64::add overflow"
        );
        Self(Self::clamp_i128(wide))
    }
}

impl Sub for Fixed64 {
    type Output = Self;

    #[inline]
    fn sub(self, rhs: Self) -> Self {
        let wide = (self.0 as i128) - (rhs.0 as i128);
        debug_assert!(
            wide <= i64::MAX as i128 && wide >= i64::MIN as i128,
            "Fixed64::sub overflow"
        );
        Self(Self::clamp_i128(wide))
    }
}

impl Neg for Fixed64 {
    type Output = Self;

    #[inline]
    fn neg(self) -> Self {
        let wide = -(self.0 as i128);
        debug_assert!(wide <= i64::MAX as i128, "Fixed64::neg overflow");
        Self(Self::clamp_i128(wide))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_arithmetic() {
        let a = Fixed64::from_int(3);
        let b = Fixed64::from_int(2);
        assert_eq!((a + b).raw(), 50_000);
        assert_eq!((a - b).raw(), 10_000);
        assert_eq!(a.mul(b).raw(), 60_000);
        assert_eq!(a.div(b).raw(), 15_000);
        assert_eq!((-a).raw(), -30_000);
    }

    #[test]
    #[should_panic(expected = "Fixed64::div division by zero")]
    fn div_by_zero_panics_in_debug() {
        let _ = Fixed64::ONE.div(Fixed64::ZERO);
    }

    #[test]
    #[should_panic(expected = "Fixed64::add overflow")]
    fn add_overflow_panics_in_debug() {
        let _ = Fixed64::from_raw(i64::MAX) + Fixed64::ONE;
    }
}
