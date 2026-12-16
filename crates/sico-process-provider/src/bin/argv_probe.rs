//! `argv_probe`: prints its argv (argv[1] onward) in a byte-exact,
//! length-prefixed form on stdout, one argument per line as `<len>:<bytes>`.
//! Used by the M28 literal-argv corpus to prove that shell metacharacters
//! (`;`, `&&`, `|`, backticks, `$()`, backslashes, newlines) reach the child
//! verbatim as one argument — the host never consults a shell and never
//! re-tokenizes (RFC-0061 §Arguments are literal bytes).

fn main() {
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    for (index, argument) in std::env::args().enumerate().skip(1) {
        let _ = write!(out, "{index}:{}:", argument.len());
        let _ = out.write_all(argument.as_bytes());
        let _ = out.write_all(b"\n");
    }
    let _ = out.flush();
}
