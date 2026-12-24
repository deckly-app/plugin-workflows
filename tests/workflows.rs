//! The build workflow as a contract: what a job that runs a plugin's code can
//! reach, and what the job that signs can be fed. These tests read the files;
//! only a run on GitHub shows that GitHub enforces them.

#![allow(clippy::unwrap_used)]

use serde_json::Value;

const BUILD: &str = include_str!("../.github/workflows/build-plugin.yml");
const SAMPLE: &str = include_str!("../.github/workflows/sample.yml");

fn parse(text: &str) -> Value {
    serde_saphyr::from_str(text).unwrap()
}

fn jobs(workflow: &Value) -> Vec<(&String, &Value)> {
    workflow["jobs"].as_object().unwrap().iter().collect()
}

fn steps(job: &Value) -> Vec<&Value> {
    job["steps"]
        .as_array()
        .map_or(vec![], |steps| steps.iter().collect())
}

/// What a job may do, as `name: level`. A job that does not say so itself
/// would get whatever its caller has.
fn permissions(job: &Value) -> Vec<String> {
    let stated = job["permissions"].as_object().unwrap();
    stated
        .iter()
        .map(|(name, level)| format!("{name}: {}", level.as_str().unwrap()))
        .collect()
}

#[test]
fn no_job_that_runs_code_can_sign_or_write() {
    let build = parse(BUILD);
    let mut signers = 0;
    for (name, job) in jobs(&build) {
        let allowed = permissions(job);
        if allowed.iter().any(|p| p.ends_with(": write")) {
            signers += 1;
            assert_eq!(allowed, ["attestations: write", "id-token: write"]);
            // Nothing of the plugin's is checked out or run beside the
            // permission to sign: only GitHub's own actions, by name.
            let used: Vec<_> = steps(job)
                .iter()
                .map(|step| {
                    assert!(step["run"].is_null(), "{name} runs a script");
                    step["uses"].as_str().unwrap().split('@').next().unwrap()
                })
                .collect();
            assert_eq!(used, ["actions/download-artifact", "actions/attest"]);
        } else {
            assert!(
                allowed.is_empty() || allowed == ["contents: read"],
                "{name}: {allowed:?}"
            );
        }
    }
    assert_eq!(signers, 1);
}

#[test]
fn the_caller_can_choose_only_the_plugins_folder() {
    let build = parse(BUILD);
    // Only another workflow starts it, and it can pass no secret.
    let on = build["on"].as_object().unwrap();
    assert_eq!(on.keys().collect::<Vec<_>>(), ["workflow_call"]);
    let call = on["workflow_call"].as_object().unwrap();
    assert_eq!(call.keys().collect::<Vec<_>>(), ["inputs", "outputs"]);
    let inputs = call["inputs"].as_object().unwrap();
    assert_eq!(inputs.keys().collect::<Vec<_>>(), ["project-dir"]);

    // The runner, the tools and the scripts are written here, not passed in.
    for (name, job) in jobs(&build) {
        let hosted = ["ubuntu-24.04", "windows-2025", "macos-26"];
        let runner = job["runs-on"].as_str().unwrap();
        if runner == "${{ matrix.os }}" {
            for system in job["strategy"]["matrix"]["include"].as_array().unwrap() {
                assert!(hosted.contains(&system["os"].as_str().unwrap()));
            }
        } else {
            assert!(hosted.contains(&runner), "{name} runs on {runner}");
        }
        for step in steps(job) {
            let script = step["run"].as_str().unwrap_or_default();
            assert!(!script.contains("${{"), "{name} pastes text into {script}");
        }
    }
}

#[test]
fn packs_are_taken_by_number_and_never_from_a_cache() {
    let build = parse(BUILD);
    for (name, job) in jobs(&build) {
        for step in steps(job) {
            let uses = step["uses"].as_str().unwrap_or_default();
            assert!(!uses.contains("cache"), "{name} uses a cache");
            if uses.starts_with("actions/download-artifact@") {
                let with = step["with"].as_object().unwrap();
                assert!(with["artifact-ids"].as_str().unwrap().contains("needs."));
                assert_eq!(with["digest-mismatch"], "error");
                assert!(!with.contains_key("name") && !with.contains_key("pattern"));
            }
        }
    }
    // An empty artifact-ids input would download everything in the run.
    assert_eq!(
        build["jobs"]["attest"]["if"],
        "needs.merge.outputs.package != ''"
    );
    // Nor a secret, passed in or inherited.
    assert!(!BUILD.contains("secrets"));
}

#[test]
fn the_signed_source_is_the_one_that_is_built() {
    let build = parse(BUILD);
    let checkouts: Vec<_> = jobs(&build)
        .iter()
        .flat_map(|(_, job)| steps(job))
        .filter(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|uses| uses.starts_with("actions/checkout@"))
        })
        .collect();
    assert_eq!(checkouts.len(), 1);
    let with = checkouts[0]["with"].as_object().unwrap();
    assert_eq!(with["ref"], "${{ github.sha }}");
    assert_eq!(with["persist-credentials"], false);
    assert!(!with.contains_key("repository"));
}

/// Git for Windows writes text files with CRLF unless told not to. The same
/// icon then differs between the packs, and they cannot be joined.
#[test]
fn every_system_builds_the_same_source_bytes() {
    let build = parse(BUILD);
    let steps = steps(&build["jobs"]["build"]);
    let at = |found: &dyn Fn(&Value) -> bool| steps.iter().position(|step| found(step));
    let kept = at(&|step| {
        step["run"]
            .as_str()
            .is_some_and(|run| run.trim() == "git config --global core.autocrlf false")
    });
    let checkout = at(&|step| {
        step["uses"]
            .as_str()
            .is_some_and(|uses| uses.starts_with("actions/checkout@"))
    });
    assert!(kept.is_some() && kept < checkout, "{kept:?} {checkout:?}");
}

#[test]
fn every_action_is_pinned_to_a_commit() {
    for text in [BUILD, SAMPLE] {
        let workflow = parse(text);
        for (name, job) in jobs(&workflow) {
            let of_job = job["uses"].as_str();
            let of_steps = steps(job).into_iter().filter_map(|s| s["uses"].as_str());
            for uses in of_job.into_iter().chain(of_steps) {
                let pinned = uses.split_once('@').is_some_and(|(_, commit)| {
                    commit.len() == 40 && commit.chars().all(|c| c.is_ascii_hexdigit())
                });
                assert!(pinned, "{name} uses {uses}");
            }
        }
    }
}

#[test]
fn the_sample_shows_an_accepted_and_a_refused_build() {
    let sample = parse(SAMPLE);
    // Started by hand only: pushing the file runs nothing.
    let on = sample["on"].as_object().unwrap();
    assert_eq!(on.keys().collect::<Vec<_>>(), ["workflow_dispatch"]);
    let jobs = sample["jobs"].as_object().unwrap();
    assert_eq!(
        jobs["build"]["uses"],
        "deckly-app/plugin-workflows/.github/workflows/build-plugin.yml@b107a84c893c38c190ba75a5cd7f03a78bddf7a7"
    );
    // The other job signs too, but as the sample's own workflow.
    let own = &jobs["impostor"];
    assert!(own["uses"].is_null());
    assert!(permissions(own).contains(&"id-token: write".to_owned()));
}
