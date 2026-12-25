//! Compiles the settings schema, so that the program also runs without being installed.

use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=data");
    let out = std::env::var("OUT_DIR").expect("set by Cargo");
    let done = Command::new("glib-compile-schemas")
        .args(["--strict", "--targetdir", &out, "data"])
        .status()
        .expect("glib-compile-schemas is needed to build");
    assert!(done.success(), "the settings schema is invalid");
    println!("cargo::rustc-env=ECUMENE_SCHEMAS={out}");
}
