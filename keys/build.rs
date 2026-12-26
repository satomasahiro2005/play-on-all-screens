fn main() {
    println!("cargo:rerun-if-changed=effetune");
    cc::Build::new().cpp(true).std("c++20").include("effetune").file("effetune/beat.cpp").opt_level(2).flag_if_supported("/EHsc").warnings(false).compile("beats");
    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    for w in ["beat_calibration", "tc_tcn_weights", "rhythm_d_low", "rhythm_d_mid", "rhythm_d_high"] {
        println!("cargo:rustc-link-arg={here}/effetune/weights/{w}.obj");
    }
}
