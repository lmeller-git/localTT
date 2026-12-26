//! Weights and prices as people write them.

use localtt_core::types::Coins;

/// Parses `<n> lb`, `<num>/<den> lb` (exact ounces) or `<n> oz`, each with or
/// without a final dot; a value that does not match, or whose conversion overflows, is `None`.
pub(crate) fn weight_oz(raw: &str) -> Option<i32> {
    let raw = raw.strip_suffix('.').unwrap_or(raw);
    if let Some(pounds) = raw.strip_suffix(" lb") {
        if let Some((num, den)) = pounds.split_once('/') {
            let scaled = digits(num)?.checked_mul(16)?;
            let den = digits(den)?;
            if den == 0 || scaled % den != 0 {
                return None;
            }
            return Some(scaled / den);
        }
        return digits(pounds)?.checked_mul(16);
    }
    digits(raw.strip_suffix(" oz")?)
}

/// Parses `<n> <cp|sp|ep|gp|pp>`.
pub(crate) fn cost(raw: &str) -> Option<Coins> {
    let (amount, unit) = raw.split_once(' ')?;
    let amount = digits(amount)?;
    let mut coins = Coins::default();
    match unit {
        "cp" => coins.cp = amount,
        "sp" => coins.sp = amount,
        "ep" => coins.ep = amount,
        "gp" => coins.gp = amount,
        "pp" => coins.pp = amount,
        _ => return None,
    }
    Some(coins)
}

/// Parses non-negative ASCII digits only: signs, spaces and separators do not
/// match the source patterns.
pub(crate) fn digits(raw: &str) -> Option<i32> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_parse_the_pinned_shapes() {
        assert_eq!(weight_oz("6 lb."), Some(96));
        assert_eq!(weight_oz("1/4 lb."), Some(4));
        assert_eq!(weight_oz("3 oz."), Some(3));
        assert_eq!(weight_oz("3 lb"), Some(48));
        assert_eq!(
            cost("15 gp"),
            Some(Coins {
                gp: 15,
                ..Coins::default()
            })
        );
    }

    #[test]
    fn measures_reject_signs_and_overflow() {
        assert!(
            weight_oz("134217728 lb.").is_none(),
            "2^27 lb. overflows i32 ounces"
        );
        assert!(weight_oz("2147483647/1 lb.").is_none());
        assert!(weight_oz("-3 lb.").is_none());
        assert!(weight_oz("+3 lb.").is_none());
        assert!(weight_oz("3.5 lb.").is_none());
        assert!(cost("-5 gp").is_none());
        assert!(cost("+5 gp").is_none());
        assert!(cost("1,000 gp").is_none());
    }

    #[test]
    fn every_coin_is_known_and_uneven_fractions_are_not() {
        let coins = |raw| cost(raw).expect("a price");
        assert_eq!(coins("3 cp").cp, 3);
        assert_eq!(coins("3 sp").sp, 3);
        assert_eq!(coins("3 ep").ep, 3);
        assert_eq!(coins("3 pp").pp, 3);
        assert!(cost("3 shells").is_none());
        assert!(weight_oz("1/3 lb").is_none(), "not a whole ounce");
        assert!(weight_oz("1/0 lb").is_none());
        assert!(weight_oz("").is_none());
    }
}
