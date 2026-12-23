//! `deckly-verify-build`: checks one package against the source and the build
//! workflow that were approved, and prints its provenance as JSON.

use deckly_verify_build::{Expected, verify_package};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
deckly-verify-build --repo <owner/repository> --commit <commit>
                    --builder <owner/repository/.github/workflows/file.yml@commit>
                    <package>

Accepts the package only if GitHub's signed evidence says that exactly this
file was built on GitHub's runners by this revision of the build workflow from
this source commit. Needs the GitHub CLI, gh, signed in.";

fn main() -> ExitCode {
    match run() {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("refused: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<String, String> {
    let Some((package, expected)) = arguments().map_err(|e| format!("{e}\n\n{USAGE}"))? else {
        return Ok(USAGE.into());
    };
    let provenance = verify_package(&package, &expected)?;
    serde_json::to_string_pretty(&provenance).map_err(|e| e.to_string())
}

/// The package and what was approved, or nothing when help was asked for.
fn arguments() -> Result<Option<(PathBuf, Expected)>, lexopt::Error> {
    use lexopt::prelude::*;
    let (mut package, mut repository, mut commit, mut builder) = (None, None, None, None);
    let mut parser = lexopt::Parser::from_env();
    while let Some(argument) = parser.next()? {
        match argument {
            Long("repo") => repository = Some(parser.value()?.string()?),
            Long("commit") => commit = Some(parser.value()?.string()?),
            Long("builder") => builder = Some(parser.value()?.string()?),
            Long("help") | Short('h') => return Ok(None),
            Value(path) if package.is_none() => package = Some(PathBuf::from(path)),
            other => return Err(other.unexpected()),
        }
    }
    let expected = Expected::new(
        &repository.ok_or("--repo is missing")?,
        &commit.ok_or("--commit is missing")?,
        &builder.ok_or("--builder is missing")?,
    )?;
    Ok(Some((package.ok_or("the package is missing")?, expected)))
}
