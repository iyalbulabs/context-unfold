use context_unfold::{codex_session, workspace_baseline};
use std::{env, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [command, path] if command == "baseline" => workspace_baseline(Path::new(path)),
        [command, path] if command == "session" => codex_session(Path::new(path)),
        _ => {
            eprintln!("Usage: context-unfold baseline <workspace> | session <jsonl-file>");
            return ExitCode::from(2);
        }
    };
    match result.and_then(|evidence| {
        serde_json::to_writer_pretty(std::io::stdout().lock(), &evidence)
            .map_err(std::io::Error::other)
    }) {
        Ok(()) => {
            println!();
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Unable to inspect evidence: {error}");
            ExitCode::FAILURE
        }
    }
}
