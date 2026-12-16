use std::{env, fs, path::PathBuf, process::Command};

/// Embeds every translation catalog found in `fieldbus_toolkit/i18n`: adding a
/// language means adding one `<code>.json` file there.
fn catalogs() {
    let folder = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest")).join("fieldbus_toolkit/i18n");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut files: Vec<PathBuf> = fs::read_dir(&folder).expect("translation catalogs").filter_map(|entry| entry.ok())
        .map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|extension| extension == "json")).collect();
    files.sort();
    let mut code = String::from("pub const CATALOGS: &[&str] = &[\n");
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        code.push_str(&format!("    include_str!({:?}),\n", path.display().to_string()));
    }
    code.push_str("];\n");
    fs::write(PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory")).join("catalogs.rs"), code)
        .expect("write translation catalogs");
}

fn main() {
    catalogs();
    let source = "fieldbus_toolkit/__init__.py";
    println!("cargo:rerun-if-changed={source}");
    let icon = "packaging/icon/fieldbus-toolkit.ico";
    println!("cargo:rerun-if-changed={icon}");
    let content = fs::read_to_string(source).expect("version source");
    let (_, value) = content.split_once('=').expect("version assignment");
    let version = value.trim().trim_matches(['\'', '"']);
    assert_eq!(version.split('.').count(), 3, "release version");
    assert!(version.split('.').all(|part| part.parse::<u16>().is_ok()), "release version");
    println!("cargo:rustc-env=TOOLKIT_VERSION={version}");

    if env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu") {
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
        let resource = out.join("version.rc");
        let object = out.join("version.o");
        let numbers = version.replace('.', ",");
        let icon = fs::canonicalize(icon).expect("application icon").display().to_string().replace('\\', "/");
        fs::write(&resource, format!(r#"
#include <windows.h>
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
 BLOCK "StringFileInfo" BEGIN
  BLOCK "040904b0" BEGIN
   VALUE "CompanyName", "Somotech\0"
   VALUE "FileDescription", "Fieldbus Toolkit\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "ProductName", "Fieldbus Toolkit\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo" BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#)).expect("write Windows version resource");
        let status = Command::new("x86_64-w64-mingw32-windres")
            .arg(resource).args(["-O", "coff", "-o"]).arg(&object)
            .status().expect("Windows resource compiler");
        assert!(status.success(), "compile Windows version resource");
        println!("cargo:rustc-link-arg={}", object.display());
    }
}
