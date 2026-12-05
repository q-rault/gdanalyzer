use gdanalyzer::tokenizer::{TokenType, Tokenizer};

fn main() {
    let mut files = 0;
    let mut errors = 0;
    for path in std::env::args().skip(1) {
        let source = std::fs::read_to_string(&path).unwrap();
        let mut t = Tokenizer::new(&source);
        files += 1;
        let mut n = 0;
        loop {
            let tok = t.scan();
            n += 1;
            if tok.ty == TokenType::Error {
                errors += 1;
                println!("{path}:{}: {:?}", tok.start_line, tok.literal);
            }
            if tok.ty == TokenType::Eof || n > 1_000_000 {
                break;
            }
        }
    }
    println!("{files} files, {errors} tokenizer errors");
}
