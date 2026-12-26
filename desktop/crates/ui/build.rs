//! Compiles the shaders of `src/gpu` with the Windows SDK's `fxc.exe`.

use std::{env, path::PathBuf, process::Command};

/// File, entry point, profile, name of the compiled shader.
const SHADERS: [(&str, &str, &str, &str); 12] = [
    ("sprites.hlsl", "vertex", "vs_4_1", "sprites_vs"),
    ("sprites.hlsl", "pixel", "ps_4_1", "sprites_ps"),
    ("mesh/mesh.hlsl", "mesh_vertex", "vs_4_1", "mesh_vs"),
    ("mesh/mesh.hlsl", "mesh_pixel", "ps_4_1", "mesh_ps"),
    ("mesh/mesh.hlsl", "grid_vertex", "vs_4_1", "grid_vs"),
    ("mesh/mesh.hlsl", "grid_pixel", "ps_4_1", "grid_ps"),
    ("mesh/mesh.hlsl", "finish_vertex", "vs_4_1", "finish_vs"),
    ("mesh/mesh.hlsl", "finish_pixel", "ps_4_1", "finish_ps"),
    ("mesh/mesh.hlsl", "place_vertex", "vs_4_1", "place_vs"),
    ("mesh/mesh.hlsl", "place_pixel", "ps_4_1", "place_ps"),
    ("versus.hlsl", "vertex", "vs_4_1", "versus_vs"),
    ("versus.hlsl", "pixel", "ps_4_1", "versus_ps"),
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=GPUI_FXC_PATH");
    let sources = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("src/gpu");
    let output = PathBuf::from(env::var("OUT_DIR").unwrap());
    let compiler = compiler();
    for (file, entry, profile, name) in SHADERS {
        let source = sources.join(file);
        println!("cargo:rerun-if-changed={}", source.display());
        let result = Command::new(&compiler)
            .args(["/nologo", "/O3", "/WX", "/T", profile, "/E", entry, "/Fo"])
            .arg(output.join(format!("{name}.cso")))
            .arg(&source)
            .output()
            .unwrap_or_else(|error| panic!("{}: {error}", compiler.display()));
        if !result.status.success() {
            panic!("{file}, {entry}:\n{}", String::from_utf8_lossy(&result.stderr));
        }
    }
}

fn compiler() -> PathBuf {
    if let Some(path) = env::var_os("GPUI_FXC_PATH").map(PathBuf::from).filter(|path| path.exists()) {
        return path;
    }
    let architecture = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let sdk = find_msvc_tools::find_windows_sdk(&architecture).expect("Windows SDK not found");
    sdk.path()
        .map(|folder| folder.join("fxc.exe"))
        .find(|path| path.is_file())
        .expect("fxc.exe not found in the Windows SDK; set GPUI_FXC_PATH")
}
