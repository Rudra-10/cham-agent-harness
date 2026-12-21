use std::io;
use std::io::Write;

enum Role {
    User,
    Assistant,
}

struct Message {
    role: Role,
    text: String,
}

fn main() {
    println!("==============Cham v0.1.0=========");
    let mut history: Vec<Message> = Vec::new();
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
        let reply = format!("You said: {input}");   // format! builds the string that can be used later
        println!("Agent >> {reply}");
        history.push(Message {
            role: Role::User,
            text: input.to_owned(),
        });
        history.push(Message {
            role: Role::Assistant,
            text: reply,
        });
    }
    println!("Session terminated!");
}

fn print_history(messages: &[Message]) {
    for message in messages {
        let label = match message.role {
            Role::User => "You",
            Role::Assistant => "Agent",
        };
        println!("{label} >> {}", message.text);
    }
}
