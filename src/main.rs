use std::io;
use std::io::Write;

fn main() {
    println!("==============Cham v0.1.0=========");
    loop {
        print!("You >> ");
        io::stdout().flush().expect("Failed to flush");

        let mut input = String::new();
        let bytes_read = io::stdin()
            .read_line(&mut input)
            .expect("Failed to read input");
        if bytes_read == 0 {
            break;
        }
        let input = input.trim();
        if input == "exit" {
            break;
        }
        if input.is_empty() {
            continue;
        }
        println!("Agent >> You said: {input}");
    }
    println!("Session terminated!");
}
