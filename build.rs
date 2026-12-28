use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

// Cargo can add a directory between build/ and the hash. Find the profile
// root in both layouts, including builds with an explicit target triple.
fn profile_dir(out: &Path) -> &Path {
    out.ancestors()
        .find(|p| p.file_name() == Some(OsStr::new("build")))
        .and_then(Path::parent)
        .unwrap_or_else(|| {
            panic!(
                "Cannot locate Cargo profile directory from {}",
                out.display()
            )
        })
}

fn install(src: &Path, dst: &Path) {
    let source = fs::read(src).unwrap_or_else(|e| panic!("Read {}: {e}", src.display()));
    if fs::read(dst).is_ok_and(|bytes| bytes == source) {
        return;
    }
    fs::copy(src, dst).unwrap_or_else(|e| {
        panic!(
            "Copy {} to {}: {e}. Close Thermo and Probe.exe before rebuilding.",
            src.display(),
            dst.display()
        )
    });
}

fn csc_build(root: &Path, out: &Path) -> PathBuf {
    let csc = match env::var_os("THERMO_CSC") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(
            env::var_os("SystemRoot").expect("Use a Windows host or specify THERMO_CSC"),
        )
        .join(r"Microsoft.NET\Framework64\v4.0.30319\csc.exe"),
    };
    let exe = out.join("Probe.exe");
    let source = root.join("bridge").join("Probe.cs");
    let assembly = root
        .join("bridge")
        .join("lib")
        .join("LibreHardwareMonitorLib.dll");
    for f in [&source, &assembly] {
        assert!(f.is_file(), "Missing project file: {}", f.display());
    }
    let mut output = OsString::from("/out:");
    output.push(&exe);
    let mut reference = OsString::from("/reference:");
    reference.push(&assembly);
    let result = Command::new(&csc)
        .current_dir(root)
        .args([
            "/nologo",
            "/utf8output",
            "/target:exe",
            "/platform:x64",
            "/optimize+",
            "/codepage:65001",
            "/reference:System.Management.dll",
            "/reference:System.Core.dll",
        ])
        .arg(reference)
        .arg(output)
        .arg(&source)
        .output()
        .unwrap_or_else(|e| panic!("Cannot start {}: {e}", csc.display()));
    let log = format!(
        "{} {}\n{}\n{}",
        csc.display(),
        result.status,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let path = profile_dir(out).join("probe-compiler.log");
    let report = format!(
        "Source: {}\nReference: {}\nOutput: {}\n{log}",
        source.display(),
        assembly.display(),
        exe.display()
    );
    let saved = fs::write(&path, &report).is_ok();
    if !result.status.success() || !exe.is_file() {
        eprintln!("C# compiler failed.\n{report}");
        if saved {
            eprintln!("Log: {}", path.display());
        }
        std::process::exit(1);
    }
    exe
}

fn build_probe(out: &Path) {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let bridge = root.join("bridge");
    // A manually compiled helper can be selected explicitly for troubleshooting.
    let probe = if let Some(local) = env::var_os("THERMO_PROBE_EXE") {
        let local = PathBuf::from(local);
        assert!(
            local.is_absolute() && local.is_file(),
            "THERMO_PROBE_EXE must name an existing executable with an absolute path"
        );
        println!("cargo:rerun-if-changed={}", local.display());
        println!("cargo:warning=Using THERMO_PROBE_EXE={}", local.display());
        local
    } else {
        csc_build(&root, out)
    };
    let dir = profile_dir(out).join("sensors");
    fs::create_dir_all(&dir).expect("Create sensors directory");
    for entry in fs::read_dir(bridge.join("lib")).expect("Read bridge/lib") {
        let file = entry.unwrap();
        if file.path().extension() == Some(OsStr::new("dll")) {
            install(&file.path(), &dir.join(file.file_name()));
        }
    }
    install(
        &bridge.join("Probe.exe.config"),
        &dir.join("Probe.exe.config"),
    );
    install(&probe, &dir.join("Probe.exe"));
}

fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=bridge");
    println!("cargo:rerun-if-env-changed=THERMO_PROBE_EXE");
    println!("cargo:rerun-if-env-changed=THERMO_CSC");
    let target = env::var("TARGET").unwrap();
    if !target.contains("windows") {
        return;
    }
    let out: PathBuf = PathBuf::from(env::var_os("OUT_DIR").unwrap())
        .components()
        .collect();
    if cfg!(windows)
        || env::var_os("THERMO_CSC").is_some()
        || env::var_os("THERMO_PROBE_EXE").is_some()
    {
        build_probe(&out);
    }
    let gnu = target.ends_with("gnu");
    let path = out.join(if gnu { "thermo.o" } else { "thermo.res" });
    let status = if gnu {
        let tool = env::var("WINDRES").unwrap_or_else(|_| {
            if cfg!(windows) {
                "windres".into()
            } else {
                "x86_64-w64-mingw32-windres".into()
            }
        });
        Command::new(tool)
            .args(["-i", "assets/thermo.rc", "-O", "coff", "-o"])
            .arg(&path)
            .status()
    } else {
        Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&path)
            .arg("assets/thermo.rc")
            .status()
    };
    if !gnu && matches!(&status, Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        // IDEs often know where link.exe lives, but do not add rc.exe to PATH.
        let bundled = fs::read("assets/thermo.res").expect("Precompiled Windows resources");
        let manifest = fs::read("assets/thermo.manifest").expect("Read application manifest");
        assert!(
            !manifest.is_empty() && bundled.windows(manifest.len()).any(|data| data == manifest),
            "Stale assets/thermo.res. Rebuild the resources with rc.exe."
        );
        fs::write(&path, bundled).expect("Write precompiled Windows resources");
        println!("cargo:warning=rc.exe not found. Using bundled assets/thermo.res");
    } else {
        assert!(status.expect("Windows resource compiler").success());
    }
    // The .res already contains RT_MANIFEST #1. Do not have MSVC emit
    // a second one. Only the interactive application requests elevation.
    if !gnu {
        println!("cargo:rustc-link-arg-bin=Thermo=/MANIFEST:NO");
    }
    println!("cargo:rustc-link-arg-bin=Thermo={}", path.display());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cargo_paths() {
        for sub in [
            "target/debug/build/Thermo-0123/out",
            "target/debug/build/Thermo/0123/out",
            "target/debug/build/Thermo/0123/out/other",
        ] {
            assert_eq!(profile_dir(Path::new(sub)), Path::new("target/debug"));
        }
        assert_eq!(
            profile_dir(Path::new(
                "C:/dev/build/test/target/x86_64-pc-windows-msvc/release/build/Thermo/hash/out"
            )),
            Path::new("C:/dev/build/test/target/x86_64-pc-windows-msvc/release")
        );
    }
}
