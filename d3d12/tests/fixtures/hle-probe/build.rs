fn main() {
    println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:bobsvi-probe-delayed.dll");
    println!("cargo:rustc-link-lib=delayimp");
}
