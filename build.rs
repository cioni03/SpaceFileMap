fn main() {
    // Icona dell'.exe: compilata solo quando il target e' Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.compile().expect("compilazione risorse Windows");
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
}
