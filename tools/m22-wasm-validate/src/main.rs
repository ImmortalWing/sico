use std::path::Path;

fn main() {
    let mut accepted = 0usize;
    for argument in std::env::args_os().skip(1) {
        let path = Path::new(&argument);
        let bytes = std::fs::read(path)
            .unwrap_or_else(|error| panic!("{}: read failed: {error}", path.display()));
        wasmparser::Validator::new()
            .validate_all(&bytes)
            .unwrap_or_else(|error| panic!("{}: validation failed: {error}", path.display()));
        accepted += 1;
    }
    println!("WASMPARSER_ACCEPTED files={accepted}");
}
