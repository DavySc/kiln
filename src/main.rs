//! kiln: gates, plugins and evals layered over lab-maintained agent harnesses.

mod gate;
mod run;
mod verdict;

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};

use gate::Tier;

#[derive(Parser)]
#[command(name = "kiln", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a gate. Exit code: 0 pass, 1 fail, 2 could not tell.
    Gate(GateArgs),
}

#[derive(Args)]
struct GateArgs {
    /// Which gate to run.
    language: Language,
    /// Quick tier: fewer checks, inside a time budget. It gives feedback, not
    /// a final verdict; the full tier does that.
    #[arg(long)]
    fast: bool,
    /// Print the report as JSON instead of a short text digest.
    #[arg(long)]
    json: bool,
    /// Project directory.
    #[arg(long, default_value = ".")]
    dir: PathBuf,
    /// Time budget in seconds. Default: 60 for --fast, none for the full tier.
    #[arg(long)]
    budget_secs: Option<u64>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Language {
    Rust,
}

fn main() {
    // clap exits with code 2 on a usage error; kiln reserves 2 for "could not
    // tell", so usage errors are mapped to 3.
    let cli = Cli::try_parse().unwrap_or_else(|error| {
        let is_help = !error.use_stderr();
        let _ = error.print();
        std::process::exit(if is_help { 0 } else { 3 });
    });
    let code = match cli.command {
        Command::Gate(args) => run_gate(args),
    };
    std::process::exit(code);
}

fn run_gate(args: GateArgs) -> i32 {
    let tier = if args.fast { Tier::Fast } else { Tier::Full };
    let deadline = tier.deadline(args.budget_secs.map(Duration::from_secs));
    let report = match args.language {
        Language::Rust => gate::rust::gate(&args.dir, tier, deadline),
    };
    if args.json {
        match serde_json::to_string_pretty(&report) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("kiln: could not write the report: {error}");
                return 3;
            }
        }
    } else {
        println!("{}", report.digest);
    }
    report.verdict.exit_code()
}
