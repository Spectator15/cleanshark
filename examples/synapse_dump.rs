//! Lists the EQ curves cleanshark would offer for a Synapse export (read-only).
//! `cargo run --example synapse_dump -- "path\to\profile.synapse3"`

fn main() {
    let path = std::env::args().nth(1).expect("give a .synapse3 / .synapse4 file");
    let bytes = std::fs::read(&path).expect("read file");
    match cleanshark::synapse_import::read(&bytes) {
        Ok(list) => {
            for c in list {
                let tag = if c.active { "  (in use)" } else { "" };
                let note = c.imported.note().map(|n| format!("  [{n}]")).unwrap_or_default();
                println!("{:<24}{:<10} {}{}", c.name, tag, cleanshark::eqtext::format(&c.imported.curve), note);
            }
        }
        Err(e) => println!("not imported: {e}"),
    }
}
