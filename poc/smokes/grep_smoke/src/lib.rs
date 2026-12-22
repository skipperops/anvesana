use grep_regex::RegexMatcher;
use grep_searcher::{Searcher, sinks::UTF8};

#[no_mangle]
pub extern "C" fn smoke() -> i32 {
    let matcher = match RegexMatcher::new("alpha") {
        Ok(m) => m,
        Err(_) => return 2,
    };
    let hay = b"alpha:beta:gamma\nzebra:123:hello\nalpha beta\n";
    let mut out: Vec<u8> = Vec::new();
    let searched = Searcher::new()
        .search_slice(&matcher, hay, UTF8(|_ln, line| {
            out.extend_from_slice(line.as_bytes());
            Ok(true)
        }))
        .is_ok();
    if searched && out == b"alpha:beta:gamma\nalpha beta\n" { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn smoke_processes_fixed_input() {
        assert_eq!(super::smoke(), 0);
    }
}
