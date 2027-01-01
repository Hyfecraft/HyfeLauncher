use std::{env, fs, path::Path};

/// El mod (HyfeClient) no esta en este repositorio. Con HYFE_MOD_JAR y HYFE_MOD_VERSION se mete dentro;
/// sin ellas el launcher compila igual, pero sin mod ni modelos de cosmeticos.
fn main() {
    for v in ["HYFE_MOD_JAR", "HYFE_MOD_VERSION", "HYFE_MS_CLIENT_ID", "HYFE_API"] { println!("cargo:rerun-if-env-changed={v}"); }
    let jar = env::var("HYFE_MOD_JAR").map(|p| fs::read(&p).unwrap_or_else(|e| panic!("no puedo leer {p}: {e}"))).unwrap_or_default();
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("HyfeClient-mod.jar"), jar).unwrap();
    println!("cargo:rustc-env=HYFE_MOD_VERSION={}", env::var("HYFE_MOD_VERSION").unwrap_or("0.0.0".into()));
    println!("cargo:rerun-if-changed=recursos/icon.ico");
    winresource::WindowsResource::new().set_icon("recursos/icon.ico").set("ProductName", "HyfeLauncher").set("FileDescription", "HyfeLauncher").compile().expect("icono");
}
