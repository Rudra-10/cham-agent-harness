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

        let reply = match ask_ollama(&history, input) {
            Ok(reply) => reply,
            Err(error) => {
                eprintln!("Ollama request failed: {error}");
                continue;
            }
        };
        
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

#[derive(serde::Deserialize)]
struct ChatMessage {
    content: String,
}

#[derive(serde::Deserialize)]
struct ChatResponse {
    message: ChatMessage,
}

fn ask_ollama(history: &[Message], prompt: &str) -> Result<String, reqwest::Error> {
    const MAX_HISTORY_MESSAGES: usize = 8;
    let start = history.len().saturating_sub(MAX_HISTORY_MESSAGES);
    let mut messages = Vec::new();

    for message in &history[start..] {
        let role = match message.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        messages.push(serde_json::json!({
            "role": role,
            "content": &message.text,
        }));
    }
    messages.push(serde_json::json!({"role": "user", "content": prompt}));

    let body = serde_json::json!({
        "model": "qwen2.5-coder:1.5b",
        "messages": messages,
        "stream": false,
    });
    
    
    let client = reqwest::blocking::Client::new();
    let request = client.post("http://127.0.0.1:11434/api/chat");
    let response = request.json(&body).timeout(std::time::Duration::from_secs(120)).send()?.error_for_status()?; // Send the JSON request to Ollama with a 120-second timeout.
                                                                                                                  // Return early if sending fails or Ollama returns a 4xx or 5xx status.
    let reply: ChatResponse = response.json()?;
    Ok(reply.message.content)
}


#[cfg(test)]
mod tests {
    use super::ChatResponse;

    #[test]
    fn decodes_assistant_reply() {     //testing valid reply decoding
        let json = r#"{"message":{"content":"hello"}}"#;
        let reply = serde_json::from_str::<ChatResponse>(json).expect("response with message content should decode");

        assert_eq!(reply.message.content, "hello");
    }

    #[test]
    fn rejects_response_without_message_content() {    //a required field is missing
        let json = r#"{"message":{}}"#;

        assert!(serde_json::from_str::<ChatResponse>(json).is_err());
    }
}
