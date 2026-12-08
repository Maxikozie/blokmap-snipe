fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "Blokmap Reserveren");
    res.set("FileDescription", "Blokmap Reserveren");
    res.set("CompanyName", "Maximilian Schutte");
    res.set("OriginalFilename", "Blokmap.Reserveren.exe");
    res.set("InternalName", "BlokmapReserveren");
    res.set("LegalCopyright", "Copyright (c) 2026 Maximilian Schutte. MIT License.");
    res.set("Comments", "Open source: https://github.com/Maxikozie/blokmap-snipe");
    // FileVersion en ProductVersion komen vanzelf uit Cargo.toml.
    if let Err(e) = res.compile() {
        println!("cargo:warning=icoon niet ingebouwd: {e}");
    }
}
