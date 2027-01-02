//! Read a locally saved GitHub release response from stdin. Never fetch any assets.
use fluo_core::updates::{self, PackageKind};
use std::io::Read;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut data = Vec::new();
    std::io::stdin()
        .take(updates::MAX_METADATA_BYTES as u64 + 1)
        .read_to_end(&mut data)?;
    let release = updates::transition(&data, "1.7.1")?;
    println!("Fluo 1.7.1 -> {}", release.version());
    for kind in [PackageKind::Portable, PackageKind::Installed] {
        let file = release.package(kind);
        println!("{} ({} bytes)", file.name, file.size);
    }
    println!("Metadata only. Verify package authenticity before distribution.");
    Ok(())
}
