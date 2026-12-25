fn main() {
    // Icona dell'.exe. `cfg(windows)` riguarda la macchina che compila, come la
    // dipendenza `winresource`; la variabile controlla la destinazione.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.compile().expect("compilazione risorse Windows");
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
}
