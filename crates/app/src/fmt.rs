//! Number, size, duration and date formatting.

use std::time::Duration;

use crate::i18n::{is_french, t};

/// Bytes in binary units, the way file managers show them: "412.6 GB".
pub fn bytes(n: u64) -> String {
    let units = t().units;
    if n < 1024 {
        return format!("{n} {}", units[0]);
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let s = if v >= 100.0 { format!("{v:.0}") } else if v >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") };
    format!("{} {}", decimal(s), units[i])
}

/// A count with thousands separators.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let sep = if is_french() { ' ' } else { ',' };
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

/// A share as "52.1%", "<0.1%" for crumbs.
pub fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "0%".into();
    }
    let p = part as f64 * 100.0 / whole as f64;
    if p > 0.0 && p < 0.05 {
        return decimal("<0.1%".into());
    }
    decimal(format!("{p:.1}%"))
}

pub fn duration(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s < 10.0 {
        decimal(format!("{s:.2} s"))
    } else if s < 60.0 {
        decimal(format!("{s:.1} s"))
    } else {
        let m = (s / 60.0).floor();
        format!("{m:.0} min {:02.0} s", s - m * 60.0)
    }
}

/// A Unix time as a UTC calendar date, "2025-01-26".
pub fn date(unix: u32) -> String {
    if unix == 0 {
        return String::new();
    }
    let days = (unix / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    if is_french() { format!("{d:02}/{m:02}/{y}") } else { format!("{y}-{m:02}-{d:02}") }
}

fn decimal(s: String) -> String {
    if is_french() { s.replace('.', ",") } else { s }
}

/// Days since 1970-01-01 to (year, month, day), Howard Hinnant's algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_in_english_by_default() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1.50 KB");
        assert_eq!(bytes(443_000_000_000), "413 GB");
        assert_eq!(count(1_742_991), "1,742,991");
        assert_eq!(date(1_737_849_600), "2025-01-26");
        assert_eq!(percent(1, 2000), "0.1%");
    }
}
