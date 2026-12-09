// Builds the C core and, on x86-64, the GNU assembly fast path.
fn main() {
    println!("cargo:rerun-if-changed=c");
    let mut b = cc::Build::new();
    b.file("c/creativity.c").include("c").flag_if_supported("-std=c11")
        .flag_if_supported("-ffp-contract=off").opt_level(2);
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    // .S needs a GNU-compatible assembler (gcc/clang); MSVC keeps the C path.
    if arch == "x86_64" && env != "msvc" {
        b.file("c/lerp_x86_64.S").define("CR_HAVE_ASM", "1");
    }
    b.compile("creativity_native");
}
