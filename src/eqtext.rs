//! Sharing EQ curves as plain text: what "Copy" puts on the clipboard and what "Import" accepts.
//!
//! Export (one line, easy to paste anywhere):
//!     cleanshark eq  31:+2 63:+3 125:+3 250:+2 500:+2 1k:+2 2k:+3 4k:+3 8k:+2 16k:+2
//!
//! Import accepts that, a file of it (lines starting with `#` are comments), or just ten numbers
//! like `2 3 3 2 2 2 3 3 2 2` or `2, 3, 3, ...`. Values are dB. Decimals are rounded, and values
//! beyond the headset's -9 to +6 dB (Synapse allows -12 to +12) are limited and reported.

use crate::protocol::BAND_LABELS;

pub const MIN_DB: i8 = -9;
pub const MAX_DB: i8 = 6;

/// One line in the export format.
pub fn format(curve: &[i8; 10]) -> String {
    let bands: Vec<String> = BAND_LABELS.iter().zip(curve).map(|(l, v)| format!("{l}:{v:+}")).collect();
    format!("cleanshark eq  {}", bands.join(" "))
}

/// A curve ready for the headset, plus the bands that had to be limited to fit it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub curve: [i8; 10],
    pub limited: Vec<&'static str>,
}

impl Imported {
    /// "63 Hz limited to +6", "31 and 63 Hz limited to the headset's -9 to +6 range", or None.
    pub fn note(&self) -> Option<String> {
        match self.limited.as_slice() {
            [] => None,
            [one] => {
                let i = BAND_LABELS.iter().position(|b| b == one).unwrap_or(0);
                Some(format!("{one} Hz limited to {:+}", self.curve[i]))
            }
            many => Some(format!("{} Hz limited to the headset's -9 to +6 range", many.join(", "))),
        }
    }
}

/// Rounds to whole dB and limits to the headset's range.
pub fn fit(values: [f32; 10]) -> Imported {
    let mut curve = [0i8; 10];
    let mut limited = Vec::new();
    for (i, v) in values.iter().enumerate() {
        let r = v.round();
        let c = r.clamp(MIN_DB as f32, MAX_DB as f32);
        if c != r {
            limited.push(BAND_LABELS[i]);
        }
        curve[i] = c as i8;
    }
    Imported { curve, limited }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// Not ten values (holds how many were found).
    Count(usize),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Count(0) => write!(f, "no EQ curve found"),
            ParseError::Count(n) => write!(f, "found {n} values, an EQ curve needs 10"),
        }
    }
}

/// Band position for a label: "63", "63Hz", "1k", "1000" ("62" is accepted for the 63 Hz band).
pub fn band_index(label: &str) -> Option<usize> {
    let l = label.trim().to_ascii_lowercase();
    let l = l.strip_suffix("hz").unwrap_or(&l).trim();
    let l = match l {
        "62" => "63",
        "1000" => "1k",
        "2000" => "2k",
        "4000" => "4k",
        "8000" => "8k",
        "16000" => "16k",
        other => other,
    };
    BAND_LABELS.iter().position(|b| *b == l)
}

fn num(s: &str) -> Option<f32> {
    let v: f32 = s.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

/// Reads a curve from pasted text or a text file.
pub fn parse(text: &str) -> Result<Imported, ParseError> {
    let body: String = text.lines().filter(|l| !l.trim_start().starts_with('#')).collect::<Vec<_>>().join(" ");
    let tokens: Vec<&str> =
        body.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|t| !t.is_empty()).collect();

    // Preferred: labelled bands ("63:+3"), in any order.
    let mut labelled: [Option<f32>; 10] = [None; 10];
    let mut any_label = false;
    for t in &tokens {
        if let Some((label, value)) = t.split_once(':') {
            if let (Some(i), Some(v)) = (band_index(label), num(value)) {
                labelled[i] = Some(v);
                any_label = true;
            }
        }
    }
    let values: Vec<f32> = if any_label {
        labelled.iter().flatten().copied().collect()
    } else {
        tokens.iter().filter_map(|t| num(t)).collect()
    };
    let arr: [f32; 10] = values.as_slice().try_into().map_err(|_| ParseError::Count(values.len()))?;
    Ok(fit(arr))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINE: [i8; 10] = [2, 3, 3, 2, 2, 2, 3, 3, 2, 2];

    fn ok(c: [i8; 10]) -> Result<Imported, ParseError> {
        Ok(Imported { curve: c, limited: vec![] })
    }

    #[test]
    fn export_round_trips() {
        let line = format(&MINE);
        assert_eq!(line, "cleanshark eq  31:+2 63:+3 125:+3 250:+2 500:+2 1k:+2 2k:+3 4k:+3 8k:+2 16k:+2");
        assert_eq!(parse(&line), ok(MINE));
        assert_eq!(parse(&format(&[-9, 0, 6, -1, 0, 0, 0, 0, 0, 0])), ok([-9, 0, 6, -1, 0, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn plain_numbers_work() {
        assert_eq!(parse("2 3 3 2 2 2 3 3 2 2"), ok(MINE));
        assert_eq!(parse("2, 3, 3, 2, 2, 2, 3, 3, 2, 2"), ok(MINE));
        assert_eq!(parse("+2;+3;+3;+2;+2;+2;+3;+3;+2;+2\n"), ok(MINE));
    }

    #[test]
    fn files_with_comments_and_any_order() {
        let file = "# Someone's curve, +2 dB for loudness: 99 numbers here are ignored\n\
                    16k:+2 8k:+2 4k:+3 2k:+3 1k:+2\n500:+2 250:+2 125:+3 63:+3 31:+2\n";
        assert_eq!(parse(file), ok(MINE));
    }

    #[test]
    fn hz_labels_and_aliases() {
        assert_eq!(parse("31Hz:2 62Hz:3 125Hz:3 250Hz:2 500Hz:2 1000:2 2000:3 4000:3 8000:2 16000:2"), ok(MINE));
    }

    #[test]
    fn labelled_text_ignores_stray_numbers() {
        let t = "boost +2 dB: 31:+2 63:+3 125:+3 250:+2 500:+2 1k:+2 2k:+3 4k:+3 8k:+2 16k:+2";
        assert_eq!(parse(t), ok(MINE));
    }

    #[test]
    fn decimals_round_and_synapse_ranges_are_limited() {
        assert_eq!(parse("1.5 2.4 3 2 2 2 3 3 2 2").unwrap().curve, [2, 2, 3, 2, 2, 2, 3, 3, 2, 2]);
        let r = parse("3 7 3 -3 -2 2 5 2 -3 2").unwrap();
        assert_eq!(r.curve, [3, 6, 3, -3, -2, 2, 5, 2, -3, 2]);
        assert_eq!(r.limited, ["63"]);
        assert_eq!(r.note().as_deref(), Some("63 Hz limited to +6"));
        let r = parse("-12 12 0 0 0 0 0 0 0 0").unwrap();
        assert_eq!(r.curve[..2], [-9, 6]);
        assert_eq!(r.note().as_deref(), Some("31, 63 Hz limited to the headset's -9 to +6 range"));
    }

    #[test]
    fn rejects_text_without_a_curve() {
        assert_eq!(parse("hello"), Err(ParseError::Count(0)));
        assert_eq!(parse("1 2 3"), Err(ParseError::Count(3)));
        assert_eq!(parse("31:+2 63:+3"), Err(ParseError::Count(2)));
        assert_eq!(parse("nan inf 1 2 3 4 5 6 7 8"), Err(ParseError::Count(8)));
    }
}
