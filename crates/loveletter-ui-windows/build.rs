//! Puts the envelope icon into the Windows program as a resource, so that
//! File Explorer shows it for `loveletter-windows.exe`.
//!
//! A resource compiler turns the icon into an object file, and the linker
//! adds it to the program. llvm-mingw, which builds the Windows targets,
//! brings one (`<arch>-w64-mingw32-windres`); `WINDRES` names another. When
//! none is found the build goes on with a warning: the window sets its own
//! icon at start (`src/icon.rs`), and only the program file keeps the
//! system's picture.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/Loveletter.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=WINDRES");
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    let out = PathBuf::from(var("OUT_DIR"));
    let icon = PathBuf::from(var("CARGO_MANIFEST_DIR")).join("../../assets/Loveletter.ico");
    let script = out.join("icon.rc");
    let object = out.join("icon.o");
    // A resource script takes forward slashes on every system.
    let line = format!(
        "1 ICON \"{}\"\n",
        icon.display().to_string().replace('\\', "/")
    );
    if let Err(e) = std::fs::write(&script, line) {
        println!(
            "cargo:warning=the program file gets no icon: {} could not be written: {e}",
            script.display()
        );
        return;
    }
    let arch = var("CARGO_CFG_TARGET_ARCH");
    let named = var("WINDRES");
    let prefixed = format!("{arch}-w64-mingw32-windres");
    let target = format!("--target={arch}-w64-mingw32");
    let compilers: [(&str, Option<&str>); 3] = [
        (named.as_str(), None),
        (prefixed.as_str(), None),
        ("llvm-windres", Some(target.as_str())),
    ];
    for (program, target) in compilers {
        if program.is_empty() {
            continue;
        }
        let mut command = Command::new(program);
        command.args(target).arg("--input").arg(&script);
        command
            .arg("--output-format=coff")
            .arg("--output")
            .arg(&object);
        if command.status().is_ok_and(|status| status.success()) {
            println!(
                "cargo:rustc-link-arg-bin=loveletter-windows={}",
                object.display()
            );
            return;
        }
    }
    println!(
        "cargo:warning=the program file gets no icon: no resource compiler was found ({prefixed}, llvm-windres, or the one that WINDRES names). The window still shows the envelope."
    );
}
