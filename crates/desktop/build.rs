use std::{env, fs, path::PathBuf, process::Command};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tauri_build::build();
    // Recent MinGW GCC adds a second manifest next to the one Tauri embeds.
    // Override only this target's endfile spec, keeping GCC's other CRT objects.
    if env::var("TARGET")? == "x86_64-pc-windows-gnu" {
        // Keep the COFF header independent of the wall clock on rebuild.
        println!("cargo:rustc-link-arg-bins=-Wl,--no-insert-timestamp");
        let linker = env::var_os("RUSTC_LINKER").unwrap_or_else(|| "gcc".into());
        let output = Command::new(linker).arg("-dumpspecs").output()?;
        let specs = String::from_utf8_lossy(&output.stdout);
        let mut lines = specs.lines().skip_while(|line| *line != "*endfile:");
        let marker = "%{!shared:%:if-exists(default-manifest.o%s)}";
        if let Some(line) = lines.nth(1).filter(|s| s.contains(marker)) {
            let path = PathBuf::from(env::var("OUT_DIR")?).join("fluo-link.specs");
            fs::write(
                &path,
                format!("*endfile:\n{}\n\n", line.replace(marker, "")),
            )?;
            println!("cargo:rustc-link-arg=-specs={}", path.display());
        }
    }
    Ok(())
}
