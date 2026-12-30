# Cham

Cham is a Rust command-line app for chatting with a local Ollama model.

## Run on Windows

Install [Rust](https://rustup.rs/) and [Ollama](https://docs.ollama.com/windows), then start Ollama and run these commands from the project directory:

```powershell
ollama pull qwen2.5-coder:1.5b
cargo run --locked
```

Type a question at the prompt. Type `history` to view all completed turns in the current session, or `exit` to quit. Each request sends up to four prior completed turns and the current prompt to Ollama at `127.0.0.1:11434`. When available, Ollama's token counts and total duration appear on stderr. If a request fails, Cham reports the error and returns to the prompt.

## Ask about local code

Launch Cham from the workspace you want it to inspect. Try asking, “Use `read_file` on `Cargo.toml`. What is this package's name?” You can also ask it to find a literal string using `search_text`. Cham sends tool results to the local Ollama server so the model can answer from the evidence. [Ollama tool calling](https://docs.ollama.com/capabilities/tool-calling)

- The two tools read visible `.rs`, `.toml`, `.md`, and `.txt` files. They exclude links and junctions, hidden names, common credential filenames, and directories such as `target` and `node_modules`.
- Files must be UTF-8 and at most 16 KiB. A read returns up to 8 KiB of text and marks longer results as truncated. Search scans up to 512 directory entries and 64 eligible files, and returns up to 10 matching lines.
- Cham executes at most three tool rounds per question, with up to two calls per round. If the model keeps asking for tools, Cham reports the limit and returns to the prompt.

Run Cham in a workspace you control. The path checks assume files and directories stay in place during a read. Keep secrets out of source and documentation files you make available to the model.

Run `cargo test --locked` to check the Ollama integration without running the model.
