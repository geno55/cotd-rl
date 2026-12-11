// Points the crate at the generated routines in the gitignored .game_data/gen/ (derived from the
// user's ROM by tools/gen_rust.py). Override with COTD_GEN_DIR.
fn main() {
    let dir = std::env::var("COTD_GEN_DIR").unwrap_or_else(|_| {
        let here = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        here.join("../../.game_data/gen").to_string_lossy().replace('\\', "/")
    });
    println!("cargo:rustc-env=COTD_GEN_DIR={}", dir);
    println!("cargo:rerun-if-changed={}/game.rs", dir);
    println!("cargo:rerun-if-env-changed=COTD_GEN_DIR");
}
