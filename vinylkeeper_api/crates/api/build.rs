// sqlx::migrate! reads migrations/ at compile time: a new migration file must rebuild the binary
// even when no Rust file changed (the Docker build keeps target/ in a cache)
fn main() {
    println!("cargo:rerun-if-changed=../../migrations");
}
