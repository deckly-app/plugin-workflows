//! Decides whether a package came from an approved Deckly build.
//!
//! [`verify_package`] is the only way to accept a package: it has
//! `gh attestation verify` check GitHub's signatures for the actual file, then
//! holds what was verified against the repository, the source commit and the
//! exact revision of the build workflow that were approved.

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Command;

/// The kind of attestation the build makes.
const PREDICATE_TYPE: &str = "https://slsa.dev/provenance/v1";

/// What the reviewer approved.
pub struct Expected {
    /// `owner/repository` of the plugin's source.
    repository: String,
    /// The full source commit.
    commit: String,
    /// `owner/repository/path/to/workflow.yml` of the build workflow.
    workflow: String,
    /// The full commit of the build workflow.
    workflow_commit: String,
}

impl Expected {
    /// `builder` is `owner/repository/path/to/workflow.yml@<commit>`.
    pub fn new(repository: &str, commit: &str, builder: &str) -> Result<Self, String> {
        let (workflow, workflow_commit) = builder
            .split_once('@')
            .ok_or("the builder needs a commit: owner/repository/path.yml@<commit>")?;
        if !is_repository(repository) {
            return Err(format!("{repository:?} is not owner/repository"));
        }
        for commit in [commit, workflow_commit] {
            if !is_commit(commit) {
                return Err(format!("{commit:?} is not a full commit (40 hex digits)"));
            }
        }
        let known = workflow
            .split_once("/.github/workflows/")
            .is_some_and(|(owner, file)| {
                is_repository(owner)
                    && is_name(file)
                    && [".yml", ".yaml"].iter().any(|end| file.ends_with(end))
            });
        if !known {
            return Err(format!(
                "{workflow:?} is not owner/repository/.github/workflows/<file>.yml"
            ));
        }
        Ok(Self {
            repository: repository.into(),
            commit: commit.into(),
            workflow: workflow.into(),
            workflow_commit: workflow_commit.into(),
        })
    }
}

fn is_repository(text: &str) -> bool {
    text.split_once('/')
        .is_some_and(|(owner, name)| is_name(owner) && is_name(name))
}

/// A name GitHub allows, which also cannot be taken for an option.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ['-', '_', '.'].contains(&c))
}

/// Branches, tags and short commits can come to mean something else.
fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// What the verified evidence says about the package.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provenance {
    pub package_sha256: String,
    pub repository: String,
    /// GitHub's number for the repository, which a new owner of the same
    /// name does not get.
    pub repository_id: String,
    pub commit: String,
    pub builder: String,
    /// The workflow runs that made this package.
    pub runs: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attestation {
    verification_result: VerificationResult,
}

#[derive(Deserialize)]
struct VerificationResult {
    signature: Signature,
    statement: Statement,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Statement {
    predicate_type: String,
    subject: Vec<Subject>,
}

#[derive(Deserialize)]
struct Subject {
    digest: Digest,
}

#[derive(Deserialize)]
struct Digest {
    sha256: String,
}

#[derive(Deserialize)]
struct Signature {
    certificate: Certificate,
}

/// Filled in by GitHub, not by the workflow that ran.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Certificate {
    #[serde(rename = "buildSignerURI")]
    build_signer_uri: String,
    build_signer_digest: String,
    runner_environment: String,
    #[serde(rename = "sourceRepositoryURI")]
    source_repository_uri: String,
    source_repository_digest: String,
    source_repository_identifier: String,
    #[serde(rename = "runInvocationURI")]
    run_invocation_uri: String,
}

impl Certificate {
    fn check(&self, expected: &Expected) -> Result<(), String> {
        let pinned = format!(
            "https://github.com/{}@{}",
            expected.workflow, expected.workflow_commit
        );
        if self.build_signer_uri != pinned {
            return Err(format!(
                "it was built by {}, not by {}",
                self.build_signer_uri, pinned
            ));
        }
        if self.build_signer_digest != expected.workflow_commit {
            return Err(format!(
                "it was built by revision {} of the build workflow, not by the approved {}",
                self.build_signer_digest, expected.workflow_commit
            ));
        }
        if self.runner_environment != "github-hosted" {
            return Err(format!(
                "it was signed on a {} runner, not on GitHub's",
                self.runner_environment
            ));
        }
        if self.source_repository_uri != format!("https://github.com/{}", expected.repository) {
            return Err(format!(
                "its source is {}, not {}",
                self.source_repository_uri, expected.repository
            ));
        }
        if self.source_repository_digest != expected.commit {
            return Err(format!(
                "its source commit is {}, not {}",
                self.source_repository_digest, expected.commit
            ));
        }
        Ok(())
    }
}

impl Statement {
    fn check(&self, package_sha256: &str) -> Result<(), String> {
        if self.predicate_type != PREDICATE_TYPE {
            return Err(format!(
                "it is not a build record but {}",
                self.predicate_type
            ));
        }
        match self.subject.as_slice() {
            [subject] if subject.digest.sha256 == package_sha256 => Ok(()),
            [subject] => Err(format!(
                "it is about the file {}, not {package_sha256}",
                subject.digest.sha256
            )),
            subjects => Err(format!("it names {} files, not one", subjects.len())),
        }
    }
}

/// Accepts the package only when GitHub's signed evidence for exactly this
/// file matches what was approved.
pub fn verify_package(package: &Path, expected: &Expected) -> Result<Provenance, String> {
    // An absolute path is never an option or an `oci://` address to gh.
    let package = package
        .canonicalize()
        .map_err(|e| format!("cannot open {}: {e}", package.display()))?;
    let digest = sha256(&package).map_err(|e| format!("cannot read {}: {e}", package.display()))?;
    let evidence = gh_verify(&package, expected)?;
    // gh read the file again by itself: this ties what it checked to the
    // digest above, so a file swapped in between is refused.
    check_evidence(&evidence, &digest, expected)
}

fn sha256(path: &Path) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut file = BufReader::new(File::open(path)?);
    loop {
        let bytes = file.fill_buf()?;
        if bytes.is_empty() {
            break;
        }
        hasher.update(bytes);
        let read = bytes.len();
        file.consume(read);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Lets `gh` find the package's evidence on GitHub and check its signatures.
fn gh_verify(package: &Path, expected: &Expected) -> Result<Vec<u8>, String> {
    let output = Command::new("gh")
        .args(["attestation", "verify"])
        .arg(package)
        .args(["--hostname", "github.com"])
        .args(["--repo", &expected.repository])
        .args(["--source-digest", &expected.commit])
        .args(["--signer-workflow", &expected.workflow])
        .args(["--signer-digest", &expected.workflow_commit])
        .args(["--predicate-type", PREDICATE_TYPE])
        .arg("--deny-self-hosted-runners")
        .args(["--format", "json"])
        .output()
        .map_err(|e| format!("cannot run gh ({e}); install it from https://cli.github.com"))?;
    if !output.status.success() {
        return Err(format!(
            "GitHub has no valid evidence that {} built this file from {}@{}\ngh: {}",
            expected.workflow,
            expected.repository,
            expected.commit,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod verify_tests;

// Only called with stdout from a successful gh verification. JSON alone
// isn't evidence, so this must not be a public entry point.
fn check_evidence(
    evidence: &[u8],
    package_sha256: &str,
    expected: &Expected,
) -> Result<Provenance, String> {
    let attestations: Vec<Attestation> = serde_json::from_slice(evidence)
        .map_err(|e| format!("cannot read the verified evidence: {e}"))?;
    let first = attestations.first().ok_or("there is no evidence")?;
    // Every record counts: one that says something else makes the evidence
    // ambiguous, whatever the others say.
    for attestation in &attestations {
        let result = &attestation.verification_result;
        result.signature.certificate.check(expected)?;
        result.statement.check(package_sha256)?;
    }
    let certificate = |a: &Attestation| a.verification_result.signature.certificate.clone();
    let repository_id = certificate(first).source_repository_identifier;
    if attestations
        .iter()
        .any(|a| certificate(a).source_repository_identifier != repository_id)
    {
        return Err("the evidence is about two repositories of the same name".into());
    }
    Ok(Provenance {
        package_sha256: package_sha256.into(),
        repository: expected.repository.clone(),
        repository_id,
        commit: expected.commit.clone(),
        builder: format!("{}@{}", expected.workflow, expected.workflow_commit),
        runs: attestations
            .iter()
            .map(|a| certificate(a).run_invocation_uri)
            .collect(),
    })
}
