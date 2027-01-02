use crate::Fixed64;
use crate::ledger::EconError;
use core::cmp::Reverse;

/// Делит `total` пропорционально `weights` по методу наибольшего остатка (Hamilton).
/// Гарантирует побитовое равенство `sum(out) == total` в `i128`.
pub fn allocate_largest_remainder(
    total: Fixed64,
    weights: &[Fixed64],
    out: &mut Vec<Fixed64>,
) -> Result<(), EconError> {
    let mut scratch = Vec::with_capacity(weights.len());
    allocate_largest_remainder_with_scratch(total, weights, out, &mut scratch)
}

/// Вариант `allocate_largest_remainder` с переиспользованием буфера `scratch` без лишних аллокаций.
pub fn allocate_largest_remainder_with_scratch(
    total: Fixed64,
    weights: &[Fixed64],
    out: &mut Vec<Fixed64>,
    scratch: &mut Vec<(usize, i128)>,
) -> Result<(), EconError> {
    for w in weights {
        if w.raw() < 0 {
            return Err(EconError::NegativeAmount);
        }
    }

    if weights.is_empty() {
        if total.raw() == 0 {
            out.clear();
            return Ok(());
        }
        return Err(EconError::EmptyWeights);
    }

    let mut total_weight: i128 = 0;
    for w in weights {
        total_weight += w.raw() as i128;
    }

    if total_weight == 0 {
        if total.raw() == 0 {
            out.clear();
            out.resize(weights.len(), Fixed64::ZERO);
            return Ok(());
        }
        return Err(EconError::ZeroTotalWeight);
    }

    let sign: i128 = if total.raw() < 0 { -1 } else { 1 };
    let abs_total = (total.raw() as i128).abs();

    out.clear();
    out.resize(weights.len(), Fixed64::ZERO);
    scratch.clear();

    let mut sum_floor: i128 = 0;
    for (idx, w) in weights.iter().enumerate() {
        let num = abs_total * (w.raw() as i128);
        let floor_share = num / total_weight;
        let rem = num % total_weight;
        out[idx] = Fixed64::from_raw((floor_share * sign) as i64);
        sum_floor += floor_share;
        scratch.push((idx, rem));
    }

    let leftover = (abs_total - sum_floor) as usize;
    if leftover > 0 {
        scratch.sort_unstable_by_key(|&(idx, rem)| (Reverse(rem), idx));
        for &(idx, _) in scratch.iter().take(leftover) {
            let cur = out[idx].raw() as i128;
            out[idx] = Fixed64::from_raw((cur + sign) as i64);
        }
    }

    Ok(())
}
