//! Linux binary entry: a thin shim over the shell library, mirroring
//! the estate's platform-binary pattern (SPEC section 4).

fn main() {
    etrian_shell::run();
}
