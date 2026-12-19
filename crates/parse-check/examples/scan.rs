//! Prints the check result for each file given on the command line, with the
//! time of a fresh parse and of an incremental check after a one-character
//! edit in the middle of the file.
//!
//!     cargo run --release -p parse-check --example scan -- spike/grammars/*/UserParser.hs
use std::time::Instant;

fn main() {
    let mut c = parse_check::Checker::new();
    for path in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&path).expect("read");
        let n = 200;
        let t = Instant::now();
        let mut r = c.check_fresh(&src);
        for _ in 1..n {
            r = c.check_fresh(&src);
        }
        let fresh = t.elapsed().as_micros() as f64 / n as f64;
        let mut mid = src.len() / 2;
        while !src.is_char_boundary(mid) {
            mid += 1;
        }
        let edited = format!("{} {}", &src[..mid], &src[mid..]);
        let t = Instant::now();
        for i in 0..n {
            c.check(if i % 2 == 0 { &edited } else { &src });
        }
        let incr = t.elapsed().as_micros() as f64 / n as f64;
        println!(
            "{path}: {} lines, fresh {fresh:.0} us, after a 1-char edit {incr:.0} us, {}",
            src.lines().count(),
            if r.is_clean() { "clean".to_string() } else { format!("{r:?}") }
        );
    }
}
