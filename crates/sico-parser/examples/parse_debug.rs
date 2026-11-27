fn main() {
    let path = std::env::args().nth(1).expect("path");
    let bytes = std::fs::read(&path).unwrap();
    let source =
        sico_source::SourceFile::from_bytes(sico_source::SourceId::new(0), path, &bytes).unwrap();
    let parsed = sico_parser::parse(&source);
    for error in parsed.errors() {
        println!("{error:?} at {:?}", error.range);
    }
    for error in parsed.lex_errors() {
        println!("lex: {error:?}");
    }
}
