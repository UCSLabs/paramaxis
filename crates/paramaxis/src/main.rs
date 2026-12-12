use paramaxis_core::APP_NAME;

fn main() {
    println!("{APP_NAME} {}", env!("CARGO_PKG_VERSION"));
}
