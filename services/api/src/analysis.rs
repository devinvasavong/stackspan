//! Runs change analysis (PRD FR-03) for one run: reads the pull request's
//! files through the GitHub App, then classifies them in `stackspan-core`.

use std::time::Duration;

use stackspan_core::change_analysis::{
    ChangeAnalysis, ChangedFile, MAX_FILES, PushChanges, analyze,
};
use stackspan_github::{GitHubError, PullRequestFile};

use crate::GitHub;
use crate::store::StoredRun;

/// GitHub waits 10 s for a webhook answer; analysis must finish well before.
const TIME_LIMIT: Duration = Duration::from_secs(7);

/// The analysis, or a sentence saying why there is none and what to do.
pub async fn analyze_run(
    github: Option<&GitHub>,
    installation_id: u64,
    run: &StoredRun,
) -> Result<ChangeAnalysis, String> {
    let Some(github) = github else {
        return Err(
            "GitHub isn't configured on the API, so the pull request's files can't be read.".into(),
        );
    };
    if installation_id == 0 {
        return Err("This run has no GitHub App installation. Reconnect the repository, then analyze again.".into());
    }
    let read = async {
        let token = github
            .client
            .pull_request_token(&github.config, installation_id, run.repository_id)
            .await?;
        // What this push changed is extra reading: if GitHub can't say, the
        // run is analyzed without it.
        let push = async {
            let before = run.before_sha.as_deref()?;
            github
                .client
                .compare_files(&token, &run.repository, before, &run.head_sha, MAX_FILES)
                .await
                .inspect_err(|err| eprintln!("push comparison: {err}"))
                .ok()
                .map(|compared| PushChanges {
                    before_sha: before.to_owned(),
                    total_files: compared.total_files,
                    files: compared.files.into_iter().map(changed_file).collect(),
                    rewrote_history: compared.diverged,
                })
        };
        let files =
            github
                .client
                .pull_request_files(&token, &run.repository, run.number, MAX_FILES);
        let (files, push) = tokio::join!(files, push);
        files.map(|listing| (listing, push))
    };
    let (listing, push) = match tokio::time::timeout(TIME_LIMIT, read).await {
        Err(_) => {
            return Err(
                "GitHub took too long to list the changed files. Analyze again in a moment.".into(),
            );
        }
        Ok(Err(err)) => return Err(explain(&err)),
        Ok(Ok(read)) => read,
    };
    // The list describes the pull request as it is now. If it moved on, it
    // isn't evidence about this run's commit; the newer commit has its own run.
    if !listing.head_sha.eq_ignore_ascii_case(&run.head_sha) {
        return Err(format!(
            "The pull request moved to {} before its files were read, so they don't describe this commit.",
            &listing.head_sha[..listing.head_sha.len().min(7)]
        ));
    }
    let files: Vec<ChangedFile> = listing.files.into_iter().map(changed_file).collect();
    let mut analysis = analyze(&files, listing.changed_files);
    analysis.push = push;
    Ok(analysis)
}

fn changed_file(f: PullRequestFile) -> ChangedFile {
    ChangedFile {
        path: f.filename,
        status: f.status,
        additions: f.additions,
        deletions: f.deletions,
        previous_path: f.previous_filename,
    }
}

fn explain(err: &GitHubError) -> String {
    match err {
        GitHubError::Api { status: 403 | 422, endpoint } if endpoint.contains("access_tokens") => {
            "The GitHub App can't read pull requests yet. In the app's settings, under Permissions → Repository, set Pull requests to Read-only, then accept the new permission on the installation.".into()
        }
        GitHubError::Api { status: 404, endpoint } if endpoint.contains("access_tokens") => {
            "The GitHub App installation that sent this event no longer exists. Reconnect the repository, then analyze again.".into()
        }
        GitHubError::Api { status: 404, .. } => "GitHub couldn't find this pull request.".into(),
        other => {
            eprintln!("change analysis: {other}");
            "GitHub couldn't list the changed files right now. Analyze again in a moment.".into()
        }
    }
}
