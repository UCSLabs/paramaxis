//! Reads requests on standard input, one to a line, and answers on standard output.

use std::io::{self, BufRead, Write};

use paramaxis_mcp::Server;

fn main() -> io::Result<()> {
    let mut server = Server::default();
    if let Some(path) = std::env::args().nth(1)
        && let Err(problem) = server.open(&path)
    {
        eprintln!("{problem}");
        std::process::exit(1);
    }
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().split(b'\n') {
        let line = line?;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if let Some(answer) = server.handle(&String::from_utf8_lossy(&line)) {
            writeln!(out, "{answer}")?;
            out.flush()?;
        }
    }
    Ok(())
}
