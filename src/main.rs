use std::io;
use std::io::Write;

fn main() {
    println!("==============Cham v0.1.0=========");
    let mut history: Vec<String> = Vec::new();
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
        if input == "history" {
            print_history(&history);
            continue;
        }
        println!("Agent >> You said: {input}");
        history.push(input.to_owned());
    }
    println!("Session terminated!");
}

fn print_history(messages: &[String]) {
    for message in messages  {
        println!("{message}");
    }
}
