use super::*;
use std::os::windows::process::CommandExt;

fn run(command: &mut Command) {
    let output = command.creation_flags(0x0800_0000).output().unwrap();
    assert!(
        output.status.success(),
        "Test command failed ({}): {} {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn silent(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command.current_dir(exe.parent().unwrap()).args([
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/SP-",
    ]);
    command
}

fn compile(dir: &Path, payload: &Path, id: &str, previous_log: Option<&[u8; 32]>) {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer/TransitionLab.iss");
    let compiler = std::env::var_os("FLUO_TRANSITION_ISCC").expect("Pass -InstalledCompiler");
    let mut command = Command::new(compiler);
    if let Some(log) = previous_log {
        let hex: String = log.iter().map(|b| format!("{b:02x}")).collect();
        command.arg(format!("/DHandover={hex}"));
    }
    run(command
        .current_dir(dir)
        .arg("/Q")
        .arg(format!("/O{}", dir.display()))
        .arg(format!("/DPayloadDir={}", payload.display()))
        .arg(format!("/DLabId={id}"))
        .arg(script));
}

fn install(dir: &Path, payload: &Path, id: &str) {
    assert!(!dir.join("Trial").exists());
    compile(dir, payload, id, None);
    let setup = dir.join("TransitionLab.exe");
    fs::write(dir.join(format!("{id}.lab")), b"fixture").unwrap();
    let other = dir.join("Wrong");
    let result = silent(&setup)
        .arg(format!("/DIR={}", other.display()))
        .output()
        .unwrap();
    assert!(!result.status.success() && !other.exists() && !dir.join("Trial").exists());
    run(&mut silent(&setup));
}

// Hand only the 17 verified files to the new lab installer. It must take
// ownership of the six additions without inheriting the old uninstall action.
fn handover(dir: &Path, id: &str, app: &Path, mut files: BTreeMap<PathBuf, [u8; 32]>) {
    assert!(tree(app) == files);
    let stage = dir.join("Handover");
    let log = files.remove(Path::new("unins000.dat")).unwrap();
    files.remove(Path::new("unins000.exe")).unwrap();
    assert_eq!(files.len(), 17);
    for name in files.keys() {
        let dest = stage.join(name);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(app.join(name), dest).unwrap();
    }
    assert!(tree(&stage) == files);
    compile(dir, &stage, id, Some(&log));
    let setup = dir.join("HandoverLab.exe");
    let owner = app.join("unins000.dat");
    let saved = fs::read(&owner).unwrap();
    fs::write(&owner, b"different owner").unwrap();
    let before = tree(app);
    assert!(!silent(&setup).output().unwrap().status.success());
    assert!(tree(app) == before);
    fs::write(&owner, saved).unwrap();
    run(&mut silent(&setup));
    let mut owned = tree(app);
    assert_ne!(owned.remove(Path::new("unins000.dat")).unwrap(), log);
    owned.remove(Path::new("unins000.exe")).unwrap();
    assert!(owned == files, "handover changed application payload");
    check_links(dir, id);
}

// Read, never save, the three links under the disposable test root.
fn check_links(dir: &Path, id: &str) {
    run(Command::new("pwsh")
        .current_dir(dir)
        .env("FLUO_LAB_ID", id)
        .args(["-NonInteractive", "-NoProfile", "-Command", r#"
$ErrorActionPreference='Stop'
$root=Join-Path $PWD 'Trial'
$app=Join-Path $root 'Local\Programs\Fluo'
# WScript.Shell can return an empty TargetPath for the Unicode HTML link.
$shell=New-Object -ComObject Shell.Application
foreach ($link in 'Menu\Fluo.lnk','Desktop\Fluo.lnk','Menu\Fluo — инструкция.lnk') {
    $path=Join-Path $root $link
    $target=if($link -like '*инструкция*') {'Инструкция.html'} else {'Fluo.exe'}
    if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing $link" }
    $item=$shell.NameSpace([IO.Path]::GetDirectoryName($path)).ParseName([IO.Path]::GetFileName($path))
    if ($item.GetLink.Path -ne (Join-Path $app $target) -or $item.GetLink.Arguments) {throw "Unexpected target for $link"}
}
foreach ($hive in 'HKCU:', 'HKLM:') {
    $key=Join-Path $hive "Software\Microsoft\Windows\CurrentVersion\Uninstall\Fluo-Transition-$($env:FLUO_LAB_ID)_is1"
    if (Test-Path -LiteralPath $key) {throw 'Lab must have no registration'}
}
"#]));
}

#[test]
#[ignore = "requires both local packages, ISCC, PowerShell 7, .NET 8 SDK and full v1.7.1 history"]
fn installed_switch_and_rollback() {
    let lab = tempfile::tempdir().unwrap();
    let dir = lab.path();
    let payload = legacy(&dir.join("Дистрибутив 旅"));
    let mut expected = tree(&payload);
    expected.remove(Path::new("portable.txt")).unwrap();
    assert_eq!(expected.len(), 676);
    let id = dir
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .trim_start_matches('.');
    assert!(!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()));
    install(dir, &payload, id);
    let trial = dir.join("Trial");
    let local = trial.join("Local");
    let app = local.join("Programs/Fluo");
    let uninstaller = app.join("unins000.exe");
    let log = app.join("unins000.dat");
    assert!(uninstaller.is_file() && log.is_file());
    let original = tree(&app);
    let mut shipped = original.clone();
    shipped.remove(Path::new("unins000.exe")).unwrap();
    shipped.remove(Path::new("unins000.dat")).unwrap();
    assert!(shipped == expected, "1.7.1 installed files differ");
    check_links(dir, id);
    let menu = tree(&trial.join("Menu"));
    let desktop = tree(&trial.join("Desktop"));
    let (layout, root) = Layout::stable(&app.join("Fluo.exe"), || Some(local.clone())).unwrap();
    assert_eq!(layout, Layout::Installed { app: app.clone() });
    assert_eq!(root, local.join("Fluo"));
    seed(dir, &root);
    let before = tree(&root);
    let old = portable::Original::from_171(input("FLUO_171_ARCHIVE"), dir).unwrap();
    let file = input("FLUO_PREVIEW_ARCHIVE");
    let size = file.metadata().unwrap().len();
    let sha = digest(&std::env::var("FLUO_PREVIEW_SHA256").unwrap());
    let update = portable::prepare(file, size, sha, dir).unwrap();
    let change = |target| old.switch_installed(&uninstaller, &local, &update, target);
    let lock = File::create(layout.lock(&root)).unwrap();
    lock.lock().unwrap();
    assert!(change(portable::Target::Update).is_err());
    drop(lock);
    assert!(tree(&app) == original, "busy profile changed program files");
    change(portable::Target::Update).unwrap();
    update.verify(&app).unwrap();
    let mut updated = original.clone();
    for name in runtime_files(&expected) {
        updated.remove(name).unwrap();
    }
    updated.extend(tree(update.path()));
    assert_eq!(updated.len(), 9 + 8 + 2);
    assert!(tree(&app) == updated && tree(&root) == before);
    check_links(dir, id);
    edit(&root);
    let after = tree(&root);
    assert!(before != after);
    change(portable::Target::Original).unwrap();
    assert!(tree(&app) == original && tree(&root) == after);
    assert!(tree(&trial.join("Menu")) == menu && tree(&trial.join("Desktop")) == desktop);
    check_links(dir, id);
    read_back(dir, &root);
    let restored = tree(&root);
    // Repeat the switch after reading the restored profile. Hand over the
    // lab's private uninstall log only after the rollback rehearsal passed.
    assert!(tree(&app) == original);
    change(portable::Target::Update).unwrap();
    handover(dir, id, &app, updated);
    let sentinel = PathBuf::from("old-log-only.test");
    let local_note = PathBuf::from("Мои заметки.txt");
    fs::write(app.join(&sentinel), b"keep").unwrap();
    fs::write(app.join(&local_note), b"local").unwrap();
    run(&mut silent(&uninstaller));
    // Inno removes its own image asynchronously after the first process exits.
    let start = std::time::Instant::now();
    while uninstaller.try_exists().unwrap() {
        assert!(
            start.elapsed().as_secs() < 15,
            "lab uninstall left its executable"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let leftovers = tree(&app);
    assert_eq!(
        leftovers.get(&sentinel),
        Some(&hash(b"keep".as_slice())),
        "old uninstall action ran"
    );
    assert_eq!(leftovers.get(&local_note), Some(&hash(b"local".as_slice())));
    assert_eq!(
        leftovers.len(),
        2,
        "unowned application files after removal"
    );
    for name in menu.keys() {
        assert!(!trial.join("Menu").join(name).exists());
    }
    assert!(!trial.join("Desktop/Fluo.lnk").exists());
    assert!(tree(&root) == restored);
    drop((update, old));
    lab.close().unwrap();
    println!(
        "Verified lab install, 676 files, 3 links, 9 Rust files, 665 retired, rollback, profile readback, 17-file handover and lab uninstall."
    );
}
