use std::{env, io, process::ExitCode};

fn main() -> ExitCode {
    if env::args().nth(1).as_deref() != Some("worker") {
        eprintln!(
            "Context Unfold is a VS Code extension. Run the bundled worker through its extension host."
        );
        return ExitCode::from(2);
    }
    match context_unfold::worker::run(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Context Unfold worker: {error}");
            ExitCode::FAILURE
        }
    }
}
