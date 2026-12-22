#[no_mangle]
pub extern "C" fn smoke() -> i32 {
    let prog = "{ s += $1 } END { print s }";
    let mut lexer = awk_rs::Lexer::new(prog);
    let tokens = match lexer.tokenize() { Ok(t) => t, Err(_) => return 2 };
    let mut parser = awk_rs::Parser::new(tokens);
    let program = match parser.parse() { Ok(p) => p, Err(_) => return 3 };
    let mut interp = awk_rs::Interpreter::new(&program);
    let input: &[u8] = b"1\n2\n3\n";
    let readers = vec![std::io::BufReader::new(input)];
    let mut out = Vec::new();
    let status = match interp.run(readers, &mut out) { Ok(s) => s, Err(_) => return 4 };
    if status == 0 && out == b"6\n" { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn smoke_processes_fixed_input() {
        assert_eq!(super::smoke(), 0);
    }
}
