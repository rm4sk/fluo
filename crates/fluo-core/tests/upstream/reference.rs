use std::{path::Path, process::Command};

const BASE: &str = "f40e63f1088e4672ebfbbc91ef19857812dc670e";

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert!(status.success(), "{command:?} failed with {status}");
}

pub(super) fn reference(dir: &Path, mode: &str) {
    run(Command::new("pwsh")
        .current_dir(dir)
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../fluo-core/tests/reference.ps1"))
        .arg(mode));
}

pub(super) fn build_reference(dir: &Path) {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    run(Command::new("git")
        .current_dir(repo)
        .args(["archive", "--format=tar", "-o"])
        .arg(dir.join("reference.tar"))
        .args([BASE, "Fluo.Core", "Fluo.App/Assets/fluo.png"]));
    run(Command::new("tar.exe")
        .current_dir(dir)
        .args(["-xf", "reference.tar"]));
    run(Command::new("dotnet").current_dir(dir).args([
        "publish",
        "Fluo.Core/Fluo.Core.csproj",
        "-c",
        "Release",
        "-o",
        "reference",
        "--nologo",
    ]));
}
