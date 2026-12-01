use serde::Deserialize;
use std::{
    path::Path,
    process::{Command, Output},
};

#[derive(Default)]
pub struct Snapshot {
    pub repository: Option<String>,
    pub local: bool,
    pub branch: String,
    pub upstream: Option<String>,
    pub divergence: Option<(usize, usize)>,
    pub changes: Vec<Change>,
    pub commits: Vec<Commit>,
    pub unpushed: Vec<Commit>,
}

pub struct Change {
    pub code: String,
    pub path: String,
}

pub struct Commit {
    pub sha: String,
    pub subject: String,
    pub author: String,
    pub date: String,
}

pub fn github_repository(value: &str) -> Option<String> {
    let value = value.trim();
    let converted = value
        .strip_prefix("git@github.com:")
        .map(|path| format!("https://github.com/{path}"));
    let url = url::Url::parse(converted.as_deref().unwrap_or(value)).ok()?;
    if url.host_str() != Some("github.com")
        || !matches!(url.scheme(), "https" | "http" | "ssh" | "git")
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let (owner, repo) = url
        .path()
        .trim_end_matches('/')
        .strip_prefix('/')?
        .split_once('/')?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    };
    (valid(owner) && valid(repo)).then(|| format!("{owner}/{repo}"))
}

fn git(folder: &Path, args: &[&str]) -> Result<Output, String> {
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/git");
    #[cfg(not(target_os = "macos"))]
    let mut command = Command::new("git");
    command
        .current_dir(folder)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "--no-pager",
        ])
        .args(args)
        .output()
        .map_err(|error| format!("Git çalıştırılamadı. {error}"))
}

pub fn read(folder: Option<&Path>, linked: Option<&str>) -> Result<Snapshot, String> {
    if let Some(folder) = folder.filter(|folder| folder.is_dir()) {
        let probe = git(folder, &["rev-parse", "--is-inside-work-tree"])?;
        if probe.status.success() && probe.stdout.starts_with(b"true") {
            return local(folder, linked);
        }
        let error = String::from_utf8_lossy(&probe.stderr);
        if !probe.status.success() && !error.contains("not a git repository") {
            return Err(format!("Git çalışma alanı okunamadı. {}", error.trim()));
        }
    }
    match linked {
        Some(repo) => remote(repo),
        None => Ok(Snapshot::default()),
    }
}

fn local(folder: &Path, linked: Option<&str>) -> Result<Snapshot, String> {
    let status = git(
        folder,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--ahead-behind",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    if !status.status.success() {
        return Err(format!(
            "Git durumu okunamadı. {}",
            String::from_utf8_lossy(&status.stderr).trim()
        ));
    }
    let (mut snapshot, has_head) = parse_status(&status.stdout);
    snapshot.repository = linked.map(str::to_owned).or_else(|| {
        let remotes = git(folder, &["config", "--get-regexp", r"^remote\..*\.url$"]).ok()?;
        let remotes = String::from_utf8_lossy(&remotes.stdout);
        let upstream = snapshot
            .upstream
            .as_deref()
            .and_then(|name| name.split_once('/'))
            .map(|(name, _)| name);
        remotes
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(' ')?;
                let name = key.strip_prefix("remote.")?.strip_suffix(".url")?;
                let priority = if Some(name) == upstream {
                    0
                } else if name == "origin" {
                    1
                } else {
                    2
                };
                Some((priority, github_repository(value)?))
            })
            .min_by_key(|(priority, _)| *priority)
            .map(|(_, repo)| repo)
    });
    if has_head {
        snapshot.commits = log(folder, "HEAD")?;
    }
    if snapshot.divergence.is_some_and(|(ahead, _)| ahead > 0) {
        snapshot.unpushed = log(folder, "@{upstream}..HEAD")?;
    }
    Ok(snapshot)
}

fn parse_status(output: &[u8]) -> (Snapshot, bool) {
    let mut snapshot = Snapshot {
        local: true,
        ..Snapshot::default()
    };
    let mut has_head = false;
    let mut records = output.split(|byte| *byte == 0);
    while let Some(record) = records.next() {
        let record = String::from_utf8_lossy(record);
        if let Some(head) = record.strip_prefix("# branch.oid ") {
            has_head = head != "(initial)";
        } else if let Some(branch) = record.strip_prefix("# branch.head ") {
            snapshot.branch = if branch == "(detached)" {
                "Ayrık HEAD".into()
            } else {
                branch.into()
            };
        } else if let Some(upstream) = record.strip_prefix("# branch.upstream ") {
            snapshot.upstream = Some(upstream.into());
        } else if let Some(divergence) = record.strip_prefix("# branch.ab ") {
            snapshot.divergence = divergence.split_once(' ').and_then(|(ahead, behind)| {
                Some((
                    ahead.strip_prefix('+')?.parse().ok()?,
                    behind.strip_prefix('-')?.parse().ok()?,
                ))
            });
        } else if let Some(path) = record.strip_prefix("? ") {
            snapshot.changes.push(Change {
                code: "??".into(),
                path: path.into(),
            });
        } else {
            let field_count = match record.as_bytes().first() {
                Some(b'1') => 9,
                Some(b'2') => 10,
                Some(b'u') => 11,
                _ => continue,
            };
            let mut fields = record.splitn(field_count, ' ');
            let _kind = fields.next();
            let code = fields.next().unwrap_or("").to_owned();
            let path = fields.last().unwrap_or("");
            let path = if field_count == 10 {
                format!(
                    "{} → {path}",
                    String::from_utf8_lossy(records.next().unwrap_or_default())
                )
            } else {
                path.into()
            };
            snapshot.changes.push(Change { code, path });
        }
    }
    (snapshot, has_head)
}

fn log(folder: &Path, range: &str) -> Result<Vec<Commit>, String> {
    let output = git(
        folder,
        &[
            "log",
            "-5",
            "--format=%H%x00%as%x00%an%x00%s",
            "-z",
            range,
            "--",
        ],
    )?;
    if !output.status.success() {
        return Err("Commit geçmişi okunamadı.".into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .split_terminator('\0')
        .collect::<Vec<_>>()
        .chunks_exact(4)
        .map(|fields| Commit {
            sha: fields[0].into(),
            date: fields[1].into(),
            author: fields[2].into(),
            subject: fields[3].into(),
        })
        .collect())
}

fn remote(repo: &str) -> Result<Snapshot, String> {
    #[derive(Deserialize)]
    struct Repository {
        default_branch: String,
    }
    #[derive(Deserialize)]
    struct RemoteCommit {
        sha: String,
        commit: Metadata,
    }
    #[derive(Deserialize)]
    struct Metadata {
        message: String,
        author: Option<Author>,
    }
    #[derive(Deserialize)]
    struct Author {
        name: String,
        date: String,
    }

    fn request<T: for<'de> Deserialize<'de>>(url: &str) -> Result<T, String> {
        let output = Command::new("curl")
            .args([
                "-q",
                "--fail",
                "--silent",
                "--show-error",
                "--proto",
                "=https",
                "--connect-timeout",
                "5",
                "--max-time",
                "12",
                "--max-filesize",
                "2097152",
                "-H",
                "Accept: application/vnd.github+json",
                "-A",
                "StudioCraft",
                url,
            ])
            .output()
            .map_err(|error| format!("GitHub isteği başlatılamadı. {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "GitHub geçmişi alınamadı. {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        serde_json::from_slice(&output.stdout).map_err(|_| "GitHub yanıtı okunamadı.".into())
    }

    let endpoint = format!("https://api.github.com/repos/{repo}");
    let metadata: Repository = request(&endpoint)?;
    let history: Vec<RemoteCommit> = request(&format!("{endpoint}/commits?per_page=5"))?;
    let commits = history
        .into_iter()
        .map(|row| {
            let (author, date) = row
                .commit
                .author
                .map(|author| {
                    let date = author.date.split('T').next().unwrap_or("").to_owned();
                    (author.name, date)
                })
                .unwrap_or_default();
            Commit {
                sha: row.sha,
                subject: row.commit.message.lines().next().unwrap_or("").into(),
                author,
                date,
            }
        })
        .collect();
    Ok(Snapshot {
        repository: Some(repo.into()),
        branch: metadata.default_branch,
        commits,
        ..Snapshot::default()
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::fs;

    fn run(folder: &Path, args: &[&str]) {
        let output = git(folder, args).unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn reads_tracking_history_and_nul_delimited_changes() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path();
        run(folder, &["init", "-b", "main"]);
        run(folder, &["config", "user.name", "Studio QA"]);
        run(folder, &["config", "user.email", "studio@example.test"]);
        run(
            folder,
            &["remote", "add", "origin", "git@github.com:studio/demo.git"],
        );
        fs::write(folder.join("old name.txt"), "original").unwrap();
        fs::write(folder.join("tracked.txt"), "first version").unwrap();
        run(folder, &["add", "."]);
        run(
            folder,
            &["-c", "commit.gpgsign=false", "commit", "-m", "First"],
        );
        run(folder, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        run(folder, &["branch", "--set-upstream-to=origin/main"]);
        run(
            folder,
            &[
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-m",
                "Second",
            ],
        );
        run(folder, &["mv", "old name.txt", "new name.txt"]);
        fs::write(folder.join("tracked.txt"), "local work").unwrap();
        fs::write(folder.join("untracked\nfile.txt"), "new").unwrap();

        let data = read(Some(folder), None).unwrap();
        assert_eq!(data.repository.as_deref(), Some("studio/demo"));
        assert_eq!(data.branch, "main");
        assert_eq!(data.divergence, Some((1, 0)));
        assert_eq!(
            data.commits
                .iter()
                .map(|c| c.subject.as_str())
                .collect::<Vec<_>>(),
            ["Second", "First"]
        );
        assert_eq!(data.unpushed[0].subject, "Second");
        assert!(data
            .changes
            .iter()
            .any(|row| row.code == "R." && row.path == "old name.txt → new name.txt"));
        assert!(data
            .changes
            .iter()
            .any(|row| row.code == ".M" && row.path == "tracked.txt"));
        assert!(data
            .changes
            .iter()
            .any(|row| row.code == "??" && row.path == "untracked\nfile.txt"));
    }

    #[test]
    fn recognizes_repository_urls_without_retaining_credentials() {
        for url in [
            "https://github.com/Studio/Project.git/",
            "ssh://git@github.com/Studio/Project.git",
            "git@github.com:Studio/Project.git",
            "https://secret@github.com/Studio/Project",
        ] {
            assert_eq!(github_repository(url).as_deref(), Some("Studio/Project"));
        }
        for url in [
            "https://github.com.evil.test/Studio/Project",
            "https://github.com/Studio/Project/issues",
            "https://github.com/Studio/Project?key=value",
            "https://github.com/Studio/Proj%2Fect",
        ] {
            assert_eq!(github_repository(url), None);
        }
    }
}
