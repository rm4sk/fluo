use fluo_core::scanner::detect_engine;
use std::fs;

#[test]
fn matches_engine_markers_and_precedence_from_171() {
    for (files, name, hint) in [
        ("renpy/,game/,Title.py,nw.dll", "Ren'Py", "title"),
        ("Summer_Data/globalgamemanagers", "Unity", "summer"),
        ("Novel_Data/,UnityPlayer.dll", "Unity", "novel"),
        ("arc.xp3", "KiriKiri", "krkrz"),
        ("0.txt,onscripter-en.exe", "ONScripter", "onscripter"),
        ("novel.nsa", "NScripter", "nscr"),
        ("js/rmmz_core.js,nw.dll", "RPG Maker MZ", "game"),
        ("www/js/rpg_core.js", "RPG Maker MV", "game"),
        ("game.ini,game.exe", "RPG Maker (RGSS)", "game"),
        ("RPG_RT.ldb", "RPG Maker 2000/2003", "rpg_rt"),
        ("resources/app/tyrano/tyrano.js", "TyranoBuilder", ""),
        ("resources/app.asar", "Electron", ""),
        ("package.nw", "NW.js", ""),
        ("scene.pck", "SiglusEngine", "siglusengine"),
        ("RealLive123.EXE", "RealLive", "reallive"),
        ("data.int,startup.xml", "CatSystem2", ""),
        ("sysgrp.arc", "BGI / Ethornell", "bgi"),
        ("part.pfs.000", "Artemis", ""),
        ("Data/Map.wolf", "WOLF RPG Editor", "game"),
        ("LightApp64.exe", "Light.vn", ""),
        ("name.pck", "Godot", ""),
        ("text.ypf", "YU-RIS", ""),
        ("Engine/Binaries/", "Unreal Engine", ""),
        ("data.arc,AdvHD.exe", "AdvHD (WillPlus)", "advhd"),
        ("data.arc,game.mjo", "Majiro", ""),
        ("data.pack,GameData/", "QLIE", ""),
        ("data.lib,malie2.exe", "Malie", ""),
        ("demo.exe", "Неизвестно", ""),
    ] {
        let temp = tempfile::tempdir().unwrap();
        for rel in files.split(',') {
            let p = temp.path().join(rel);
            if rel.ends_with('/') {
                fs::create_dir_all(p).unwrap();
            } else {
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, []).unwrap();
            }
        }
        let engine = detect_engine(temp.path()).unwrap();
        assert_eq!(engine.name, name, "{files}");
        if !hint.is_empty() {
            assert!(engine.hints.contains(hint), "{name}");
        }
    }
}
