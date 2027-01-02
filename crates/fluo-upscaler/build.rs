fn main() -> std::io::Result<()> {
    if std::env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu") {
        println!("cargo:rustc-link-arg-bins=-Wl,--no-insert-timestamp");
    }
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // The Windows version strings default to the package's full Cargo version.
        tauri_winres::WindowsResource::new()
            .set("ProductName", "Fluo Upscaler")
            .set("FileDescription", "Fluo Upscaler")
            .set("OriginalFilename", "Fluo.Upscaler.exe")
            .compile()?;
    }
    Ok(())
}
