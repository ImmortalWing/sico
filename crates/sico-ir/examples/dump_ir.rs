use sico_ir::{canonical_json, lower_core};
use sico_source::{SourceFile, SourceId};

fn main() {
    let arguments: Vec<_> = std::env::args().collect();
    let path = arguments.get(1).expect("usage: dump_ir <source.sico>");
    let bytes = std::fs::read(path).expect("source must be readable");
    let source = SourceFile::from_bytes(SourceId::new(0), path.clone(), &bytes)
        .expect("source satisfies the source contract");
    let module = lower_core(&source).expect("oracle lowers source");
    print!(
        "{}",
        canonical_json(&module).expect("oracle emits canonical IR")
    );
}
