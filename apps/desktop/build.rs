use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/icons/capink.ico");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR must be set"));
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set"));
    let ico_path = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("workspace root two levels above apps/desktop")
        .join("assets")
        .join("icons")
        .join("capink.ico");
    assert!(
        ico_path.is_file(),
        "missing CapInk application icon at {}",
        ico_path.display()
    );

    let (ver_major, ver_minor, ver_patch, ver_build) =
        parse_win32_version(env!("CARGO_PKG_VERSION"));
    let ver_dotted = format!("{ver_major}.{ver_minor}.{ver_patch}.{ver_build}");
    let ver_comma = format!("{ver_major},{ver_minor},{ver_patch},{ver_build}");

    let manifest_path = out_dir.join("capink.manifest");
    let manifest_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity version="{ver_dotted}" processorArchitecture="*" name="CAPDESIS.CapInk" type="win32"/>
  <description>CapInk Screen Annotation Overlay</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>
"#
    );
    fs::write(&manifest_path, manifest_xml.as_bytes()).expect("failed to write capink.manifest");

    let ico_escaped = escape_rc_path(&ico_path);
    let manifest_escaped = escape_rc_path(&manifest_path);
    let rc_path = out_dir.join("capink.rc");
    let rc_content = format!(
        r#"1 ICON "{ico_escaped}"
1 24 "{manifest_escaped}"

1 VERSIONINFO
FILEVERSION {ver_comma}
PRODUCTVERSION {ver_comma}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "CAPDESIS S.A. de C.V.\0"
            VALUE "FileDescription", "CapInk Screen Annotation Overlay\0"
            VALUE "FileVersion", "{ver_dotted}\0"
            VALUE "InternalName", "capink\0"
            VALUE "LegalCopyright", "MIT OR Apache-2.0\0"
            VALUE "OriginalFilename", "capink.exe\0"
            VALUE "ProductName", "CapInk\0"
            VALUE "ProductVersion", "{ver_dotted}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );
    fs::write(&rc_path, rc_content.as_bytes()).expect("failed to write capink.rc");

    let res_path = out_dir.join("capink.res");
    compile_resources(&rc_path, &res_path);
    println!("cargo:rustc-link-arg-bin=capink={}", res_path.display());
}

fn parse_win32_version(pkg_ver: &str) -> (u16, u16, u16, u16) {
    let core = pkg_ver.split(['-', '+']).next().unwrap_or(pkg_ver);
    let mut parts = core.split('.').map(|p| p.parse::<u16>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    let build = parts.next().unwrap_or(0);
    (major, minor, patch, build)
}

fn escape_rc_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped.replace('\\', "/")
}

fn host_sdk_arch() -> &'static str {
    match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "x86",
        _ => "x64",
    }
}

fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn parse_sdk_version_tuple(name: &str) -> Option<(u32, u32, u32, u32)> {
    let mut nums = name.split('.').map(|part| part.parse::<u32>().ok());
    let a = nums.next()??;
    let b = nums.next()??;
    let c = nums.next()??;
    let d = nums.next()??;
    if nums.next().is_some() {
        return None;
    }
    Some((a, b, c, d))
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Some(rc) = find_in_path("rc.exe") {
        return Some(rc);
    }

    let arch = host_sdk_arch();
    if let Some(sdk_dir) = env::var_os("WindowsSdkDir") {
        let sdk_bin = PathBuf::from(sdk_dir).join("bin");
        if let Some(sdk_ver) = env::var_os("WindowsSDKVersion") {
            let ver_str = sdk_ver.to_string_lossy();
            let trimmed = ver_str.trim_matches(['\\', '/']);
            if !trimmed.is_empty() {
                let candidate = sdk_bin.join(trimmed).join(arch).join("rc.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        let direct = sdk_bin.join(arch).join("rc.exe");
        if direct.is_file() {
            return Some(direct);
        }
    }

    let mut kit_roots = Vec::new();
    if let Some(pf86) = env::var_os("ProgramFiles(x86)") {
        kit_roots.push(
            PathBuf::from(pf86)
                .join("Windows Kits")
                .join("10")
                .join("bin"),
        );
    }
    kit_roots.push(PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin"));

    for bin_root in kit_roots {
        let Ok(entries) = fs::read_dir(&bin_root) else {
            continue;
        };
        let mut versions: Vec<((u32, u32, u32, u32), PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_dir() {
                    return None;
                }
                let name = path.file_name()?.to_str()?;
                let ver = parse_sdk_version_tuple(name)?;
                Some((ver, path))
            })
            .collect();
        versions.sort_by_key(|a| std::cmp::Reverse(a.0));
        for (_, ver_dir) in versions {
            let candidate = ver_dir.join(arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let unversioned = bin_root.join(arch).join("rc.exe");
        if unversioned.is_file() {
            return Some(unversioned);
        }
    }

    None
}

fn find_windres() -> Option<PathBuf> {
    for candidate in [
        "x86_64-w64-mingw32-windres.exe",
        "x86_64-w64-mingw32-windres",
        "windres.exe",
        "windres",
    ] {
        if let Some(path) = find_in_path(candidate) {
            return Some(path);
        }
    }
    None
}

fn compile_resources(rc_path: &Path, res_path: &Path) {
    let is_gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    if is_gnu && let Some(windres) = find_windres() {
        let status = Command::new(&windres)
            .arg("-O")
            .arg("coff")
            .arg("-i")
            .arg(rc_path)
            .arg("-o")
            .arg(res_path)
            .status()
            .unwrap_or_else(|e| panic!("failed to invoke {}: {e}", windres.display()));
        assert!(
            status.success(),
            "windres resource compilation failed with status {status}"
        );
        return;
    }

    if let Some(rc_exe) = find_rc_exe() {
        let status = Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/fo")
            .arg(res_path)
            .arg(rc_path)
            .status()
            .unwrap_or_else(|e| panic!("failed to invoke {}: {e}", rc_exe.display()));
        assert!(
            status.success(),
            "rc.exe ({}) resource compilation failed with status {status}",
            rc_exe.display()
        );
        return;
    }

    if let Some(windres) = find_windres() {
        let status = Command::new(&windres)
            .arg("-i")
            .arg(rc_path)
            .arg("-o")
            .arg(res_path)
            .status()
            .unwrap_or_else(|e| panic!("failed to invoke {}: {e}", windres.display()));
        assert!(
            status.success(),
            "windres resource compilation failed with status {status}"
        );
        return;
    }

    panic!(
        "neither Windows SDK rc.exe nor MinGW windres was found to compile CapInk Windows resources"
    );
}
