//! Compiles the settings schema, so that the program also runs without being installed, and the icons.

use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=data");
    let out = std::env::var("OUT_DIR").expect("set by Cargo");
    run("glib-compile-schemas", &["--strict", "--targetdir", &out, "data"]);
    let icons = format!("--target={out}/icons.gresource");
    run("glib-compile-resources", &["--sourcedir=data", &icons, "data/icons.gresource.xml"]);
    println!("cargo::rustc-env=ECUMENE_SCHEMAS={out}");
}

fn run(program: &str, args: &[&str]) {
    let done = Command::new(program).args(args).status();
    let done = done.unwrap_or_else(|error| panic!("{program} is needed to build: {error}"));
    assert!(done.success(), "{program} failed");
}
