use std::env;
use std::path::PathBuf;

fn main() {
    for path in [
        "build.rs",
        "src/openfst_backend/fst_ops_ffi.rs",
        "bridge/fst_ops.h",
        "bridge/fst_ops.cc",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    for var in ["DOCS_RS", "OPENFST_OPT_LEVEL", "OPT_LEVEL", "CXXSTDLIB"] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    if env::var_os("DOCS_RS").is_some() {
        return;
    }

    assert!(
        env::var_os("DEP_OPENFST_ROOT").is_some(),
        "night-heron-normalizer requires a direct dependency on openfst-sys"
    );

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));

    let mut bridge = cxx_build::bridge("src/openfst_backend/fst_ops_ffi.rs");
    bridge
        .file("bridge/fst_ops.cc")
        .include(manifest_dir.join("bridge"))
        .cpp(true)
        .std("c++17")
        .opt_level(opt_level())
        .warnings(false)
        .flag_if_supported("-Wno-sign-compare")
        .flag_if_supported("-Wno-unused-parameter");

    if let Some(include_dirs) = env::var_os("DEP_OPENFST_INCLUDE") {
        for dir in env::split_paths(&include_dirs) {
            if !dir.as_os_str().is_empty() {
                bridge.include(dir);
            }
        }
    }

    if env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_none() {
        bridge.define("NDEBUG", None);
    }

    bridge.compile("night_heron_fst_ops");
}

fn opt_level() -> u32 {
    if let Some(level) = env::var("OPENFST_OPT_LEVEL")
        .ok()
        .and_then(|value| value.parse().ok())
    {
        return level;
    }
    match env::var("OPT_LEVEL").as_deref() {
        Ok("3") => 3,
        _ => 2,
    }
}
