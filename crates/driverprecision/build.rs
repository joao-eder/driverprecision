//! Recursos do `.exe` do Windows: ícone, versão e manifesto.
//!
//! Só roda quando quem compila é o Windows (`cfg(windows)` no build script): a compilação cruzada
//! e o Linux não têm `rc.exe`, e o programa fora do Windows não é este binário. O manifesto pede
//! elevação (`requireAdministrator`), como o `--uac-admin` do PyInstaller na versão em Python; o
//! código ainda reabre elevado por `ShellExecuteW` quando o binário é compilado sem manifesto.
fn main() {
    println!("cargo:rerun-if-changed=driverprecision.exe.manifest");
    println!("cargo:rerun-if-changed=../../assets/icone.ico");

    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../../assets/icone.ico")
            .set_manifest_file("driverprecision.exe.manifest")
            .set("FileDescription", "DriverPrecision")
            .set("ProductName", "DriverPrecision")
            .set("LegalCopyright", "MIT")
            .set("FileVersion", env!("CARGO_PKG_VERSION"))
            .set("ProductVersion", env!("CARGO_PKG_VERSION"))
            .compile()
            .expect("recursos do Windows (ícone, versão e manifesto)");
    }
}
