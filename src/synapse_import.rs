//! Reads EQ curves out of Razer Synapse profile exports (`.synapse3`, and `.synapse4` if it uses the
//! same layout). The export is a ZIP of XML files; headset EQs live in an `EqualizerV3` document:
//!
//! ```text
//! <EqualizerV3>
//!   <ActiveStandardMode>Game</ActiveStandardMode>
//!   <ActiveEsportsMode>CSGO</ActiveEsportsMode>
//!   <StandardEQs><StandardEQ><Mode>Game</Mode>
//!     <Custom><Band><Frequency>31</Frequency><Decibel>3</Decibel></Band>...</Custom>
//!     <Preset>...</Preset>                       (factory curve)
//!   </StandardEQ>...</StandardEQs>
//!   <EsportsEQs><EsportsEQ><Mode>Apex Legends</Mode><Custom>...</Custom>...</EsportsEQ>...</EsportsEQs>
//! </EqualizerV3>
//! ```
//!
//! A missing `<Decibel>` means 0 dB. Synapse allows -12 to +12, the headset -9 to +6, so values are
//! limited to the headset's range and the affected bands are reported.

use crate::eqtext::{self, Imported};
use std::io::{Cursor, Read};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedCurve {
    pub name: String,
    pub imported: Imported,
    /// The curve Synapse had selected when the profile was exported.
    pub active: bool,
}

pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// Every non-flat EQ curve in a Synapse export, the one in use first.
pub fn read(bytes: &[u8]) -> Result<Vec<NamedCurve>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "not a Synapse profile file".to_string())?;
    let mut curves = Vec::new();
    for i in 0..zip.len() {
        let Ok(mut f) = zip.by_index(i) else { continue };
        let is_xml = f.name().map(|n| n.to_ascii_lowercase().ends_with(".xml")).unwrap_or(false);
        if !is_xml || f.size() > 1024 * 1024 {
            continue;
        }
        let mut text = String::new();
        if f.by_ref().take(1024 * 1024).read_to_string(&mut text).is_err() || !text.contains("<EqualizerV3") {
            continue;
        }
        curves.extend(from_xml(&text)?);
    }
    if curves.is_empty() {
        return Err("no headset EQ found in this Synapse file".into());
    }
    curves.sort_by_key(|c| !c.active);
    Ok(curves)
}

fn child<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> Option<roxmltree::Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text_of(n: roxmltree::Node, name: &str) -> String {
    child(n, name).and_then(|c| c.text()).unwrap_or("").trim().to_string()
}

fn bands(n: roxmltree::Node) -> Option<[f32; 10]> {
    let mut v = [None; 10];
    for b in n.children().filter(|c| c.has_tag_name("Band")) {
        let i = eqtext::band_index(&text_of(b, "Frequency"))?;
        let db = text_of(b, "Decibel");
        v[i] = Some(if db.is_empty() { 0.0 } else { db.parse::<f32>().ok()? });
    }
    let mut out = [0.0; 10];
    for (o, x) in out.iter_mut().zip(v) {
        *o = x?;
    }
    Some(out)
}

pub fn from_xml(xml: &str) -> Result<Vec<NamedCurve>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("unreadable Synapse EQ data ({e})"))?;
    let root = doc.root_element();
    let active_std = text_of(root, "ActiveStandardMode");
    let active_esports = text_of(root, "ActiveEsportsMode");
    let mut out = Vec::new();
    for (group, item, prefix, active_name) in
        [("StandardEQs", "StandardEQ", "", &active_std), ("EsportsEQs", "EsportsEQ", "Esports: ", &active_esports)]
    {
        let Some(g) = child(root, group) else { continue };
        for eq in g.children().filter(|c| c.has_tag_name(item)) {
            let mode = text_of(eq, "Mode");
            let Some(values) = child(eq, "Custom").and_then(bands) else { continue };
            if values.iter().all(|v| *v == 0.0) {
                continue; // a flat curve is not worth importing
            }
            out.push(NamedCurve {
                name: format!("{prefix}{mode}"),
                imported: eqtext::fit(values),
                // Only the standard mode counts as "in use"; esports curves are listed after it.
                active: prefix.is_empty() && !mode.is_empty() && mode == *active_name,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn band(f: u32, db: Option<i32>) -> String {
        match db {
            Some(d) => format!("<Band><Frequency>{f}</Frequency><Decibel>{d}</Decibel></Band>"),
            None => format!("<Band><Frequency>{f}</Frequency></Band>"),
        }
    }

    fn curve(vals: [Option<i32>; 10]) -> String {
        let f = [31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
        f.iter().zip(vals).map(|(f, v)| band(*f, v)).collect()
    }

    // Made-up profile in the real layout (no real device data).
    fn sample_xml() -> String {
        let game = curve([Some(3), Some(7), Some(3), Some(-3), Some(-2), Some(2), Some(5), Some(2), Some(-3), Some(2)]);
        let music = curve([Some(1), Some(1), Some(1), None, None, Some(2), Some(3), Some(3), Some(2), Some(1)]);
        let flat = curve([None; 10]);
        let esports = curve([Some(-12), None, None, None, None, None, Some(2), Some(3), Some(2), Some(3)]);
        format!(
            r#"<?xml version="1.0"?><EqualizerV3 xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
            <ActiveEsportsMode>Apex Legends</ActiveEsportsMode><ActiveStandardMode>Music</ActiveStandardMode>
            <EsportsEQs><EsportsEQ><Mode>Apex Legends</Mode><Custom>{esports}</Custom><Preset>{flat}</Preset></EsportsEQ></EsportsEQs>
            <StandardEQs>
              <StandardEQ><Mode>Game</Mode><Custom>{game}</Custom><Preset>{flat}</Preset></StandardEQ>
              <StandardEQ><Mode>Music</Mode><Custom>{music}</Custom><Preset>{music}</Preset></StandardEQ>
              <StandardEQ><Mode>Custom</Mode><Custom>{flat}</Custom><Preset>{flat}</Preset></StandardEQ>
            </StandardEQs></EqualizerV3>"#
        )
    }

    fn sample_zip() -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        z.start_file("DeviceInfo.xml", opt).unwrap();
        z.write_all(b"<Device><Name>Test</Name></Device>").unwrap();
        z.start_file("Features/x/eq.xml", opt).unwrap();
        z.write_all(sample_xml().as_bytes()).unwrap();
        z.finish().unwrap();
        buf.into_inner()
    }

    #[test]
    fn reads_curves_from_a_synapse_export() {
        let bytes = sample_zip();
        assert!(is_zip(&bytes));
        let c = read(&bytes).unwrap();
        let names: Vec<&str> = c.iter().map(|c| c.name.as_str()).collect();
        // In-use curve first, then other standard modes, then esports; flat "Custom" mode skipped.
        assert_eq!(names, ["Music", "Game", "Esports: Apex Legends"]);
        assert!(c[0].active && !c[1].active && !c[2].active);
        assert_eq!(c[0].imported.curve, [1, 1, 1, 0, 0, 2, 3, 3, 2, 1]);
        assert!(c[0].imported.limited.is_empty());
    }

    #[test]
    fn values_beyond_the_headset_are_limited_and_reported() {
        let c = from_xml(&sample_xml()).unwrap();
        let game = c.iter().find(|c| c.name == "Game").unwrap();
        assert_eq!(game.imported.curve, [3, 6, 3, -3, -2, 2, 5, 2, -3, 2]);
        assert_eq!(game.imported.limited, ["63"]);
        let apex = c.iter().find(|c| c.name == "Esports: Apex Legends").unwrap();
        assert_eq!(apex.imported.curve[0], -9);
        assert_eq!(apex.imported.limited, ["31"]);
    }

    #[test]
    fn rejects_files_without_an_eq() {
        assert!(read(b"not a zip").is_err());
        let mut buf = Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        z.start_file("DeviceInfo.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"<Device/>").unwrap();
        z.finish().unwrap();
        assert_eq!(read(&buf.into_inner()), Err("no headset EQ found in this Synapse file".to_string()));
    }
}
