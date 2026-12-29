//! Says what to do when the rules that the `srd` feature puts into the program
//! have not been built yet.

use std::{env, path::Path};

const RULES: &str = "data/srd2014";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if env::var_os("CARGO_FEATURE_SRD").is_none() {
        return;
    }
    println!("cargo::rerun-if-changed={RULES}");
    if !Path::new(RULES).join("index.json").is_file() {
        println!(
            "cargo::error=the free rules are not in crates/localtt-adapter/{RULES} yet: \
             run `just content`, which downloads and converts them"
        );
    }
}
