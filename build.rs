use std::{env, fs, path::Path};

fn main() {
    if env::var_os("CARGO_FEATURE_SMALL").is_some() {
        // The C runtime that is part of Windows instead of a copy, and none of its start-up code.
        for arg in
            ["/NODEFAULTLIB:libucrt.lib", "/DEFAULTLIB:ucrt.lib", "/SUBSYSTEM:WINDOWS", "/ENTRY:start", "/IGNORE:4210"]
        {
            println!("cargo:rustc-link-arg-bins={arg}");
        }
    }
    println!("cargo:rerun-if-changed=assets");
    // The version lives in Cargo.toml only.
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let assets = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets");
    let script = fs::read_to_string(assets.join("app.rc"))
        .unwrap()
        .replace("@COMMAS@", &format!("{},0", version.replace('.', ",")))
        .replace("@VERSION@", &version)
        .replace("@ASSETS@", &assets.display().to_string().replace('\\', "/"));
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("app.rc");
    fs::write(&out, script).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_required().unwrap();
}
