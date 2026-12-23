//! The evidence has the shape `gh attestation verify --format json` printed
//! for a real release (gh 2.108.0), with made-up names and digests. gh checks
//! the signatures; these tests are about what Deckly accepts after that.

#![allow(clippy::unwrap_used)]

use super::{Expected, check_evidence};

const EVIDENCE: &str = include_str!("../tests/fixtures/evidence.json");
const PACKAGE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const REPOSITORY: &str = "example/dice";
const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BUILDER: &str = "deckly-app/plugin-workflows/.github/workflows/build-plugin.yml@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn expected() -> Expected {
    Expected::new(REPOSITORY, COMMIT, BUILDER).unwrap()
}

#[test]
fn a_package_from_the_approved_builder_is_accepted_with_its_provenance() {
    let found = check_evidence(EVIDENCE.as_bytes(), PACKAGE, &expected()).unwrap();
    assert_eq!(found.package_sha256, PACKAGE);
    assert_eq!(found.repository, "example/dice");
    // The number stays with the repository when its name changes hands.
    assert_eq!(found.repository_id, "212613049");
    assert_eq!(found.commit, COMMIT);
    assert_eq!(found.builder, BUILDER);
    assert_eq!(
        found.runs,
        ["https://github.com/example/dice/actions/runs/49898843460/attempts/1"]
    );
}

/// The reason for refusing the evidence after `from` in it became `to`.
fn refusal(from: &str, to: &str) -> String {
    let changed = EVIDENCE.replace(from, to);
    assert_ne!(changed, EVIDENCE, "{from} is not in the evidence");
    check_evidence(changed.as_bytes(), PACKAGE, &expected()).unwrap_err()
}

#[test]
fn a_different_builder_is_refused() {
    // The publisher's own workflow, with every other fact right.
    let own = refusal(
        "deckly-app/plugin-workflows/.github/workflows/build-plugin.yml@",
        "example/dice/.github/workflows/release.yml@",
    );
    assert!(
        own.contains("example/dice/.github/workflows/release.yml"),
        "{own}"
    );
    // Another workflow of the approved repository.
    refusal("build-plugin.yml@", "sample.yml@");
    // A name that only starts like the approved one.
    refusal("build-plugin.yml@", "build-plugin.yml.evil.yml@");
    // A mutable reference is not a pin, even if it currently resolves correctly.
    refusal(
        "yml@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "yml@refs/heads/main",
    );
    // The approved workflow at a revision nobody approved.
    let revision = refusal(
        r#""buildSignerDigest": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb""#,
        r#""buildSignerDigest": "dddddddddddddddddddddddddddddddddddddddd""#,
    );
    assert!(revision.contains("dddddddd"), "{revision}");
}

#[test]
fn another_source_is_refused() {
    let repository = refusal(
        r#""sourceRepositoryURI": "https://github.com/example/dice""#,
        r#""sourceRepositoryURI": "https://github.com/example/dice-fork""#,
    );
    assert!(repository.contains("example/dice-fork"), "{repository}");
    let commit = refusal(
        r#""sourceRepositoryDigest": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa""#,
        r#""sourceRepositoryDigest": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee""#,
    );
    assert!(commit.contains("eeeeeeee"), "{commit}");
}

#[test]
fn a_build_on_the_publishers_own_computer_is_refused() {
    refusal("github-hosted", "self-hosted");
}

#[test]
fn evidence_for_another_file_is_refused() {
    refusal(PACKAGE, &"f".repeat(64));
    // The build signs one package and nothing beside it.
    refusal(
        r#""subject": ["#,
        r#""subject": [{"name": "other", "digest": {"sha256": "00"}},"#,
    );
    refusal(
        "https://slsa.dev/provenance/v1",
        "https://example.com/claim",
    );
}

/// `gh`'s output with the evidence and `other` in it.
fn with(other: &str) -> String {
    let one = |text: &str| text.trim().trim_matches(['[', ']']).to_owned();
    format!("[{},{}]", one(EVIDENCE), one(other))
}

#[test]
fn missing_or_unreadable_evidence_is_refused() {
    for nothing in ["[]", "", "null", "{}", "[{}]"] {
        check_evidence(nothing.as_bytes(), PACKAGE, &expected()).unwrap_err();
    }
    // A fact GitHub did not state is not a match.
    refusal(r#""sourceRepositoryDigest""#, r#""somethingElse""#);
}

#[test]
fn evidence_that_disagrees_with_itself_is_refused() {
    let elsewhere = EVIDENCE.replace("example/dice", "example/other");
    for both in [with(&elsewhere), {
        let first = elsewhere.trim().trim_matches(['[', ']']).to_owned();
        format!("[{first},{}]", EVIDENCE.trim().trim_matches(['[', ']']))
    }] {
        check_evidence(both.as_bytes(), PACKAGE, &expected()).unwrap_err();
    }
    let new_owner = with(&EVIDENCE.replace("212613049", "7"));
    check_evidence(new_owner.as_bytes(), PACKAGE, &expected()).unwrap_err();
}

#[test]
fn the_digest_and_approved_builder_must_be_in_one_verified_record() {
    let split = with(&EVIDENCE.replace("build-plugin.yml", "other.yml")).replacen(
        PACKAGE,
        &"f".repeat(64),
        1,
    );
    check_evidence(split.as_bytes(), PACKAGE, &expected()).unwrap_err();
}

#[test]
fn a_second_run_that_made_the_same_package_is_listed() {
    let again = with(&EVIDENCE.replace("attempts/1", "attempts/2"));
    let found = check_evidence(again.as_bytes(), PACKAGE, &expected()).unwrap();
    assert_eq!(
        found.runs,
        [
            "https://github.com/example/dice/actions/runs/49898843460/attempts/1",
            "https://github.com/example/dice/actions/runs/49898843460/attempts/2"
        ]
    );
}

#[test]
fn loose_approvals_are_refused() {
    let short = "aaaaaaa";
    let new = Expected::new;
    assert!(new(REPOSITORY, COMMIT, BUILDER).is_ok());
    for repository in [
        "",
        "dice",
        "example/",
        "/dice",
        "a/b/c",
        "--owner/x",
        "a b/c",
    ] {
        assert!(new(repository, COMMIT, BUILDER).is_err(), "{repository}");
    }
    for commit in ["", short, "main", &"A".repeat(40), &"a".repeat(41)] {
        assert!(new(REPOSITORY, commit, BUILDER).is_err(), "{commit}");
        let builder = format!("o/r/.github/workflows/b.yml@{commit}");
        assert!(new(REPOSITORY, COMMIT, &builder).is_err(), "{builder}");
    }
    for workflow in [
        "o/r",
        "o/r/b.yml",
        "o/r/.github/workflows/",
        "o/r/.github/workflows/b",
    ] {
        let builder = format!("{workflow}@{COMMIT}");
        assert!(new(REPOSITORY, COMMIT, &builder).is_err(), "{builder}");
    }
}
