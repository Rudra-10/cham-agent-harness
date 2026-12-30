mod agent;
mod ollama;
mod tools;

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

fn main() -> io::Result<()> {
    let workspace = std::env::current_dir()?.canonicalize()?;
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

        let reply = match agent::run_turn(&workspace, &history, input) {
            Ok(reply) => reply,
            Err(error) => {
                eprintln!("Agent turn failed: {error}");
                continue;
            }
        };

        println!("Agent >> {}", reply.message.content);
        print_usage(&reply);
        history.push(Message {
            role: Role::User,
            text: input.to_owned(),
        });

        history.push(Message {
            role: Role::Assistant,
            text: reply.message.content,
        });
    }
    println!("Session terminated!");
    Ok(())
}

fn print_usage(reply: &ollama::ChatResponse) {
    let fields = [
        reply
            .prompt_eval_count
            .map(|count| format!("{count} prompt tokens")),
        reply
            .eval_count
            .map(|count| format!("{count} reply tokens")),
        reply
            .total_duration
            .map(|ns| format!("{:.1} ms", ns as f64 / 1_000_000.0)),
    ];
    let fields: Vec<_> = fields.into_iter().flatten().collect();
    if !fields.is_empty() {
        eprintln!("Ollama usage: {}", fields.join(", "));
    }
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
