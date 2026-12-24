# Cham

Cham is a Rust command-line app for chatting with a local Ollama model.

## Run on Windows

Install [Rust](https://rustup.rs/) and [Ollama](https://docs.ollama.com/windows), then start Ollama and run these commands from the project directory:

```powershell
ollama pull qwen2.5-coder:1.5b
cargo run --locked
```

Type a question at the prompt. Type `history` to view all completed turns in the current session, or `exit` to quit. Each request sends up to four prior completed turns and the current prompt to Ollama at `127.0.0.1:11434`. When available, Ollama's token counts and total duration appear on stderr. If a request fails, Cham reports the error and returns to the prompt.

Run `cargo test --locked` to check the Ollama integration without running the model.
