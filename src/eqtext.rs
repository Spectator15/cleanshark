//! Sharing EQ curves as plain text: what "Copy" puts on the clipboard and what "Import" accepts.
//!
//! Export (one line, easy to paste anywhere):
//!     cleanshark eq  31:+2 63:+3 125:+3 250:+2 500:+2 1k:+2 2k:+3 4k:+3 8k:+2 16k:+2
//!
//! Import accepts that, a file of it (lines starting with `#` are comments), or just ten numbers
//! like `2 3 3 2 2 2 3 3 2 2` or `2, 3, 3, ...`. Values are dB, whole numbers from -9 to +6.

use crate::protocol::BAND_LABELS;

pub const MIN_DB: i8 = -9;
pub const MAX_DB: i8 = 6;

/// One line in the export format.
pub fn format(curve: &[i8; 10]) -> String {
    let bands: Vec<String> = BAND_LABELS.iter().zip(curve).map(|(l, v)| format!("{l}:{v:+}")).collect();
    format!("cleanshark eq  {}", bands.join(" "))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// Not ten values (holds how many were found).
    Count(usize),
    /// A value outside -9..=+6 dB (band label, value).
    Range(&'static str, i32),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Count(0) => write!(f, "no EQ curve found"),
            ParseError::Count(n) => write!(f, "found {n} values, an EQ curve needs 10"),
            ParseError::Range(b, v) => write!(f, "{b} Hz is {v:+} dB; the headset allows -9 to +6"),
        }
    }
}

fn band_index(label: &str) -> Option<usize> {
    let l = label.trim().to_ascii_lowercase();
    let l = l.strip_suffix("hz").unwrap_or(&l).trim();
    let l = match l {
        "62" => "63", // some tools label the second band 62 Hz
        "1000" => "1k",
        "2000" => "2k",
        "4000" => "4k",
        "8000" => "8k",
        "16000" => "16k",
        other => other,
    };
    BAND_LABELS.iter().position(|b| *b == l)
}

/// Reads a curve from pasted text or a file.
pub fn parse(text: &str) -> Result<[i8; 10], ParseError> {
    let body: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join(" ");
    let tokens: Vec<&str> = body.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|t| !t.is_empty()).collect();

    // Preferred: labelled bands ("63:+3"), in any order.
    let mut labelled: [Option<i32>; 10] = [None; 10];
    let mut any_label = false;
    for t in &tokens {
        if let Some((label, value)) = t.split_once(':') {
            if let (Some(i), Ok(v)) = (band_index(label), value.trim().parse::<i32>()) {
                labelled[i] = Some(v);
                any_label = true;
            }
        }
    }
    let values: Vec<i32> = if any_label {
        let found: Vec<i32> = labelled.iter().flatten().copied().collect();
        if found.len() != 10 {
            return Err(ParseError::Count(found.len()));
        }
        found
    } else {
        // Plain list of ten numbers.
        let nums: Vec<i32> = tokens.iter().filter_map(|t| t.parse::<i32>().ok()).collect();
        if nums.len() != 10 {
            return Err(ParseError::Count(nums.len()));
        }
        nums
    };

    let mut curve = [0i8; 10];
    for (i, v) in values.iter().enumerate() {
        if *v < MIN_DB as i32 || *v > MAX_DB as i32 {
            return Err(ParseError::Range(BAND_LABELS[i], *v));
        }
        curve[i] = *v as i8;
    }
    Ok(curve)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINE: [i8; 10] = [2, 3, 3, 2, 2, 2, 3, 3, 2, 2];

    #[test]
    fn export_round_trips() {
        let line = format(&MINE);
        assert_eq!(line, "cleanshark eq  31:+2 63:+3 125:+3 250:+2 500:+2 1k:+2 2k:+3 4k:+3 8k:+2 16k:+2");
        assert_eq!(parse(&line), Ok(MINE));
        assert_eq!(parse(&format(&[-9, 0, 6, -1, 0, 0, 0, 0, 0, 0])), Ok([-9, 0, 6, -1, 0, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn plain_numbers_work() {
        assert_eq!(parse("2 3 3 2 2 2 3 3 2 2"), Ok(MINE));
        assert_eq!(parse("2, 3, 3, 2, 2, 2, 3, 3, 2, 2"), Ok(MINE));
        assert_eq!(parse("+2;+3;+3;+2;+2;+2;+3;+3;+2;+2\n"), Ok(MINE));
    }

    #[test]
    fn files_with_comments_and_any_order() {
        let file = "# Someone's curve, +2 dB for loudness: 99 numbers here are ignored\n\
                    16k:+2 8k:+2 4k:+3 2k:+3 1k:+2\n500:+2 250:+2 125:+3 63:+3 31:+2\n";
        assert_eq!(parse(file), Ok(MINE));
    }

    #[test]
    fn hz_labels_and_aliases() {
        assert_eq!(parse("31Hz:2 62Hz:3 125Hz:3 250Hz:2 500Hz:2 1000:2 2000:3 4000:3 8000:2 16000:2"), Ok(MINE));
    }

    #[test]
    fn labelled_text_ignores_stray_numbers() {
        // "+2 dB" in prose must not count as an eleventh value once labels are present.
        let t = "boost +2 dB: 31:+2 63:+3 125:+3 250:+2 500:+2 1k:+2 2k:+3 4k:+3 8k:+2 16k:+2";
        assert_eq!(parse(t), Ok(MINE));
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(parse("hello"), Err(ParseError::Count(0)));
        assert_eq!(parse("1 2 3"), Err(ParseError::Count(3)));
        assert_eq!(parse("31:+2 63:+3"), Err(ParseError::Count(2)));
        assert_eq!(parse("0 0 0 0 0 0 0 0 0 7"), Err(ParseError::Range("16k", 7)));
        assert_eq!(parse("-10 0 0 0 0 0 0 0 0 0"), Err(ParseError::Range("31", -10)));
    }
}
