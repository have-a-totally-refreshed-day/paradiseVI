fn main() {
    println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:paradisevi-probe-delayed.dll");
    println!("cargo:rustc-link-lib=delayimp");
}
