// Embeds the icon and the file details Windows shows in Task Manager, Explorer and Properties.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=assets/cleanshark.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/cleanshark.ico")
        .set("FileDescription", "cleanshark")
        .set("ProductName", "cleanshark")
        .set("Comments", "A tiny, unofficial Synapse alternative for the Razer BlackShark V2 HyperSpeed")
        .set("CompanyName", "Spectator15")
        .set("LegalCopyright", "Copyright (c) 2026 Spectator15. MIT License.")
        .set("OriginalFilename", "cleanshark.exe")
        .set("InternalName", "cleanshark");
    if let Err(e) = res.compile() {
        // Builds without the Windows SDK still work; they just lack the icon and details.
        println!("cargo:warning=could not embed Windows resources: {e}");
    }
}
