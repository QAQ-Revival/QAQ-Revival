//! Icon and version of the executable. Its manifest comes with GPUI, see `vendor/README.md`.

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../vendor/gpui/resources/windows/gpui.manifest.xml");
    println!("cargo:rerun-if-changed=../../assets/icon/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it"));
    let version = env::var("CARGO_PKG_VERSION").expect("cargo sets it");
    let icon = env::current_dir().expect("a build script has a folder").join("../../assets/icon/icon.ico");
    let numbers = version.split(['.', '-']).take(3).collect::<Vec<_>>().join(",");
    let script = RESOURCES
        .replace("{icon}", &icon.display().to_string().replace('\\', "/"))
        .replace("{numbers}", &format!("{numbers},0"))
        .replace("{version}", &version);
    let file = output.join("qaqr.rc");
    fs::write(&file, &script).expect("the resource script is written");
    embed_resource::compile_for(&file, ["qaqr"], embed_resource::NONE).manifest_optional().expect("the resources are built");

    // The shortcut launcher does not link GPUI. Give it the same icon and elevation level.
    let launcher = output.join("launcher.rc");
    let manifest = output.join("launcher.manifest");
    let xml = include_str!("../../vendor/gpui/resources/windows/gpui.manifest.xml");
    let level = if env::var_os("CARGO_FEATURE_INSTALLED").is_some() { "requireAdministrator" } else { "asInvoker" };
    fs::write(&manifest, xml.replace("asInvoker", level)).unwrap();
    let path = manifest.display().to_string().replace('\\', "/");
    fs::write(&launcher, format!("{script}\n1 24 \"{path}\"\n")).unwrap();
    embed_resource::compile_for(&launcher, ["mira-shortcut"], embed_resource::NONE).manifest_required().unwrap();
}

// RC terminates the first string before the second. Reserve space after that terminator
// for the existing 11-character launch names without adding spaces to the displayed name.
const RESOURCES: &str = r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "080404b0"
    BEGIN
      VALUE "FileDescription", "Mira", "      "
      VALUE "ProductName", "Mira", "      "
      VALUE "InternalName", "Mira", "      "
      VALUE "OriginalFilename", "Mira.exe", "      "
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "LegalCopyright", "MIT"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x804, 1200
  END
END
"#;
