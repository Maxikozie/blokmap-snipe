fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "Blokmap Reserveren");
    res.set("FileDescription", "Blokmap Reserveren");
    res.set("CompanyName", "Blokmap Reserveren");
    res.set("OriginalFilename", "Blokmap Reserveren.exe");
    res.set("InternalName", "BlokmapReserveren");
    res.set("LegalCopyright", "");
    if let Err(e) = res.compile() {
        println!("cargo:warning=icoon niet ingebouwd: {e}");
    }
}
