//! `cargo run -p ob-testcity --example gen -- DIR`: writes the test city's game folder into DIR (created).
fn main() {
    let dir = std::env::args().nth(1).expect("usage: gen DIR");
    ob_testcity::write_folder(std::path::Path::new(&dir)).expect("write the folder");
    println!("wrote {dir}");
}
