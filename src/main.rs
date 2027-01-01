use context_unfold::{baseline, codex_session, server};
use std::{env, path::PathBuf, process::ExitCode};

fn usage() -> ExitCode {
    eprintln!(
        "Usage: context-unfold baseline <workspace> [--codex-home <dir>] [--encoding <cl100k_base|o200k_base>]\n       context-unfold session <jsonl-file>\n       context-unfold serve <workspace> [--codex-home <dir>] [--encoding <cl100k_base|o200k_base>] [session.jsonl ...]"
    );
    ExitCode::from(2)
}

#[tokio::main]
async fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let Some(command) = args.next() else {
        return usage();
    };
    let Some(path) = args.next().map(PathBuf::from) else {
        return usage();
    };
    let mut home = None;
    let mut encoding = None;
    let mut sessions = Vec::new();
    let mut session_dirs = Vec::new();
    let mut workspaces = vec![path.clone()];
    while let Some(arg) = args.next() {
        if arg == "--codex-home" {
            let Some(value) = args.next() else {
                return usage();
            };
            home = Some(PathBuf::from(value));
        } else if arg == "--encoding" {
            let Some(value) = args.next().and_then(|value| value.into_string().ok()) else {
                return usage();
            };
            if !matches!(value.as_str(), "cl100k_base" | "o200k_base") {
                return usage();
            }
            encoding = Some(value);
        } else if command == "serve" && arg == "--workspace" {
            let Some(value) = args.next() else {
                return usage();
            };
            workspaces.push(PathBuf::from(value));
        } else if command == "serve" && arg == "--session-dir" {
            let Some(value) = args.next() else {
                return usage();
            };
            session_dirs.push(PathBuf::from(value));
        } else if command == "serve" {
            sessions.push(PathBuf::from(arg));
        } else {
            return usage();
        }
    }
    if command == "serve" {
        return match server::serve(workspaces, home, encoding, sessions, session_dirs).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Unable to start: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let result = if command == "baseline" {
        baseline::discover(&path, home.as_deref(), encoding.as_deref())
    } else if command == "session" && home.is_none() && encoding.is_none() {
        codex_session(&path)
    } else {
        return usage();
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
