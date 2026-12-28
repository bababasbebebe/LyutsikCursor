use std::{env, fs, path::PathBuf, process::Command};

fn compiler() -> PathBuf {
    if let Some(rc) = env::var_os("RC") {
        return rc.into();
    }
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join(r"Windows Kits\10\bin");
    fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|dir| dir.path().join(r"x64\rc.exe"))
        .filter(|rc| rc.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into())
}

fn main() {
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-changed=assets");
    if env::var("TARGET").unwrap() != "x86_64-pc-windows-msvc" {
        return;
    }
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.res");
    let status = Command::new(compiler())
        .current_dir("assets")
        .args(["/nologo", "/fo"])
        .arg(&file)
        .arg("app.rc")
        .status()
        .expect("Windows SDK rc.exe required (set RC to its full path)");
    assert!(status.success(), "rc.exe: {status}");
    println!("cargo:rustc-link-arg-bin=lyutsik={}", file.display());
    println!("cargo:rustc-link-arg-bin=lyutsik=/MANIFEST:NO");
}
