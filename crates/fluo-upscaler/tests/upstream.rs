//! Optional comparison against a trusted reference build. Never searches installed applications.
#![cfg(windows)]
use image::{Rgba, RgbaImage};
use std::path::Path;
use std::process::Command;

fn run(exe: &Path, dir: &Path, args: &[&str]) -> Vec<u8> {
    use std::os::windows::process::CommandExt;
    let out = Command::new(exe)
        .current_dir(dir)
        .args(args)
        .env("TEMP", dir)
        .env("TMP", dir)
        .creation_flags(0x08000000)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{exe:?} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

#[test]
#[ignore = "Requires D3D11 and FLUO_REFERENCE_UPSCALER pointing at an isolated v1.7.1 test build"]
fn compare_cursor_sheet() {
    let lab = tempfile::tempdir().unwrap();
    let reference =
        std::env::var_os("FLUO_REFERENCE_UPSCALER").expect("Pass the trusted reference executable");
    let old = std::fs::canonicalize(reference).unwrap();
    let new = Path::new(env!("CARGO_BIN_EXE_fluo-upscaler"));
    let draw = |exe: &Path, file: &str| {
        run(exe, lab.path(), &["--cursor-test", "--out", file]);
        image::open(lab.path().join(file)).unwrap().to_rgba8()
    };
    let oracle = draw(&old, "reference.png");
    let port = draw(new, "cursor-стрелка.png");
    assert_eq!(port.dimensions(), (640, 160));
    let diff = oracle
        .pixels()
        .zip(port.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(diff, 0, "Cursor rendering must match on the same desktop");
}

#[test]
#[ignore = "Requires D3D11 and FLUO_REFERENCE_UPSCALER pointing at an isolated v1.7.1 test build"]
fn compare_all_algorithms() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let reference =
        std::env::var_os("FLUO_REFERENCE_UPSCALER").expect("Pass the trusted reference executable");
    let old = std::fs::canonicalize(reference).unwrap();
    let new = Path::new(env!("CARGO_BIN_EXE_fluo-upscaler"));
    let list = |exe: &Path| {
        serde_json::from_slice::<Vec<fluo_upscale::Algorithm>>(&run(
            exe,
            dir,
            &["--list-algorithms"],
        ))
        .unwrap()
    };
    let expected = list(&old);
    assert_eq!(list(new), expected);
    assert_eq!(expected.len(), 8);
    assert!(
        expected.iter().all(|a| a.available),
        "This comparison requires all eight algorithms"
    );
    let source = RgbaImage::from_fn(47, 29, |x, y| {
        Rgba([
            (x * 7 + y * 13) as u8,
            if (x + y) % 7 < 3 { 244 } else { 1 },
            ((x * x) ^ (y * 17)) as u8,
            (x * 17 + y * 3) as u8,
        ])
    });
    source.save(dir.join("Вход-夏.png")).unwrap();
    for a in expected {
        let mut cases = vec![
            ("fit", "91", "61", "0.3"),
            ("fill", "126", "89", "0.75"),
            ("integer", "100", "88", "0"),
            ("stretch", "31", "23", "0.5"),
        ];
        if a.id == "fsr" {
            cases.push(("stretch", "85", "43", "1"));
        }
        for (mode, w, h, sharp) in cases {
            let render = |exe: &Path, name: &str| {
                run(
                    exe,
                    dir,
                    &[
                        "--image",
                        "Вход-夏.png",
                        "--out",
                        name,
                        "--width",
                        w,
                        "--height",
                        h,
                        "--scale-mode",
                        mode,
                        "--algorithm",
                        &a.id,
                        "--sharpness",
                        sharp,
                    ],
                );
                image::open(dir.join(name)).unwrap().to_rgba8()
            };
            let original = render(&old, "reference.png");
            let port = render(new, "rust.png");
            assert_eq!(original.dimensions(), port.dimensions());
            let different = original
                .pixels()
                .zip(port.pixels())
                .filter(|(a, b)| a != b)
                .count();
            if different != 0 {
                for (i, (a, b)) in original
                    .pixels()
                    .zip(port.pixels())
                    .enumerate()
                    .filter(|(_, (a, b))| a != b)
                    .take(4)
                {
                    eprintln!("Pixel {i}: {a:?} -> {b:?}");
                }
            }
            assert_eq!(different, 0, "{} {mode} {w}x{h} sharpness {sharp}", a.id);
        }
        println!("{} identical RGBA", a.id);
    }
}
