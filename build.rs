use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dll = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32/winsqlite3.dll");
    println!("cargo:rerun-if-changed={}", dll.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let exports = out.join("sqlite3.def");
    let library = out.join("libsqlite3.dll.a");
    let bytes = fs::read(dll).expect("Windows SQLite runtime");
    let mut symbols = String::from("LIBRARY winsqlite3.dll\nEXPORTS\n");
    for name in bytes.split(|b| *b == 0) {
        if name.starts_with(b"sqlite3_")
            && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            symbols.push_str(std::str::from_utf8(name).unwrap());
            symbols.push('\n');
        }
    }
    fs::write(&exports, symbols).unwrap();
    let built = Command::new("llvm-dlltool")
        .args(["-m", "i386:x86-64", "-d"])
        .arg(exports)
        .arg("-l")
        .arg(library)
        .status()
        .expect("llvm-dlltool required");
    assert!(built.success());
    println!("cargo:rustc-link-search=native={}", out.display());
}
