use super::*;

fn github(path: &str) -> Repository {
    Repository {
        forge: Forge::GitHub,
        path: path.to_owned(),
    }
}

fn gitlab(path: &str) -> Repository {
    Repository {
        forge: Forge::GitLab,
        path: path.to_owned(),
    }
}

/// The page `text` reads as, with no project known.
fn page(text: &str) -> Page {
    page_knowing(text, &[])
}

fn page_knowing(text: &str, known: &[Repository]) -> Page {
    match read(text, known) {
        Some(Reference::Page(page)) => page,
        _ => panic!("{text:?} is no page"),
    }
}

fn is_none(text: &str) {
    assert!(
        read(text, &[github("o/r"), gitlab("g/sub/r")]).is_none(),
        "{text:?} was read"
    );
}

#[test]
fn owner_repo_number_is_an_issue_or_pull_request_on_github() {
    let page = page("  SuplenC/kotodama#42\n");

    assert_eq!(page.forge, Forge::GitHub);
    assert_eq!(page.thing, Thing::IssueOrPullRequest);
    assert_eq!(page.title, "SuplenC/kotodama#42");
    assert_eq!(page.url, "https://github.com/SuplenC/kotodama/issues/42");
}

#[test]
fn owner_repo_number_of_a_project_on_another_forge_opens_there() {
    let known = [github("o/other"), gitlab("Group/App"), gitlab("g/sub/app")];

    let two = page_knowing("group/app#3", &known);
    let three = page_knowing("g/sub/app#4", &known);

    assert_eq!(two.forge, Forge::GitLab);
    assert_eq!(two.thing, Thing::Issue);
    assert_eq!(two.url, "https://gitlab.com/Group/App/-/issues/3");
    assert_eq!(three.title, "g/sub/app#4");
    assert_eq!(three.url, "https://gitlab.com/g/sub/app/-/issues/4");
}

#[test]
fn owner_repo_number_on_several_forges_opens_on_github_then_gitlab_then_codeberg() {
    let codeberg = Repository {
        forge: Forge::Codeberg,
        path: "o/r".to_owned(),
    };
    let on_three = [codeberg.clone(), gitlab("O/R"), github("o/R")];
    let on_two = [codeberg.clone(), gitlab("o/r")];

    for known in [on_three.to_vec(), on_three.iter().rev().cloned().collect()] {
        let page = page_knowing("o/r#3", &known);

        assert_eq!(page.forge, Forge::GitHub);
        assert_eq!(page.url, "https://github.com/o/R/issues/3");
    }
    for known in [on_two.to_vec(), on_two.iter().rev().cloned().collect()] {
        assert_eq!(page_knowing("o/r#3", &known).forge, Forge::GitLab);
    }
}

#[test]
fn a_path_of_more_than_two_parts_is_read_only_for_a_known_project() {
    is_none("g/unknown/app#4");
    is_none("a/b/c/d#1");
}

#[test]
fn urls_of_issues_pull_requests_and_commits_open_the_page_they_name() {
    let sha = "0053d5e6f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6";
    for (url, forge, thing, title, opened) in [
        (
            "https://github.com/o/r/issues/5",
            Forge::GitHub,
            Thing::Issue,
            "o/r#5".to_owned(),
            "https://github.com/o/r/issues/5".to_owned(),
        ),
        (
            "https://github.com/o/r/pull/6/files",
            Forge::GitHub,
            Thing::PullRequest,
            "o/r#6".to_owned(),
            "https://github.com/o/r/pull/6/files".to_owned(),
        ),
        (
            "https://github.com/o/r/issues/5#issuecomment-1",
            Forge::GitHub,
            Thing::Issue,
            "o/r#5".to_owned(),
            "https://github.com/o/r/issues/5#issuecomment-1".to_owned(),
        ),
        (
            &format!("https://github.com/o/r/commit/{sha}"),
            Forge::GitHub,
            Thing::Commit,
            "o/r@0053d5e".to_owned(),
            format!("https://github.com/o/r/commit/{sha}"),
        ),
        (
            "http://www.github.com/o/r/pull/6",
            Forge::GitHub,
            Thing::PullRequest,
            "o/r#6".to_owned(),
            "https://github.com/o/r/pull/6".to_owned(),
        ),
        (
            "https://gitlab.com/g/sub/r/-/issues/7",
            Forge::GitLab,
            Thing::Issue,
            "g/sub/r#7".to_owned(),
            "https://gitlab.com/g/sub/r/-/issues/7".to_owned(),
        ),
        (
            "https://gitlab.com/g/r/-/merge_requests/8?tab=diffs",
            Forge::GitLab,
            Thing::MergeRequest,
            "g/r!8".to_owned(),
            "https://gitlab.com/g/r/-/merge_requests/8".to_owned(),
        ),
        (
            "https://gitlab.com/g/r/-/commit/0053d5e6",
            Forge::GitLab,
            Thing::Commit,
            "g/r@0053d5e".to_owned(),
            "https://gitlab.com/g/r/-/commit/0053d5e6".to_owned(),
        ),
        (
            "https://codeberg.org/o/r/pulls/9",
            Forge::Codeberg,
            Thing::PullRequest,
            "o/r#9".to_owned(),
            "https://codeberg.org/o/r/pulls/9".to_owned(),
        ),
        (
            "https://codeberg.org/o/r/issues/10",
            Forge::Codeberg,
            Thing::Issue,
            "o/r#10".to_owned(),
            "https://codeberg.org/o/r/issues/10".to_owned(),
        ),
    ] {
        let page = page(&format!(" {url}\n"));

        assert_eq!((page.forge, page.thing), (forge, thing), "{url}");
        assert_eq!(page.title, title, "{url}");
        assert_eq!(page.url, opened, "{url}");
    }
}

#[test]
fn a_url_opens_only_the_page_its_title_names_with_a_sub_page_or_a_plain_fragment() {
    for (url, opened) in [
        (
            "https://github.com/o/r/issues/1/../../../../evil/repo/issues/2",
            "https://github.com/o/r/issues/1",
        ),
        (
            "https://github.com/o/r/issues/1/%2e%2e/%2e%2e/%2e%2e/%2e%2e/evil/repo/issues/2",
            "https://github.com/o/r/issues/1",
        ),
        (
            "https://github.com/o/r/pull/6/../../../../login/oauth/authorize?client_id=x",
            "https://github.com/o/r/pull/6",
        ),
        (
            "https://gitlab.com/g/r/-/issues/1/../../../../../evil/r/-/issues/2",
            "https://gitlab.com/g/r/-/issues/1",
        ),
        (
            "https://codeberg.org/o/r/pulls/9/../../../evil/r/pulls/2",
            "https://codeberg.org/o/r/pulls/9",
        ),
        (
            "https://github.com/o/r/issues/5?x=1#top",
            "https://github.com/o/r/issues/5#top",
        ),
        (
            "https://github.com/o/r/issues/5#a/../../evil",
            "https://github.com/o/r/issues/5",
        ),
        ("https://github.com/o/r/issues/5#", "https://github.com/o/r/issues/5"),
        ("https://github.com/o/r/issues/5/", "https://github.com/o/r/issues/5"),
        (
            "https://github.com/o/r/issues/5/files",
            "https://github.com/o/r/issues/5",
        ),
        (
            "https://github.com/o/r/pull/6/commits/#discussion_r1",
            "https://github.com/o/r/pull/6/commits#discussion_r1",
        ),
        (
            "https://github.com/o/r/pull/6/checks",
            "https://github.com/o/r/pull/6/checks",
        ),
        (
            "https://github.com/o/r/pull/6/commits/0053d5e6",
            "https://github.com/o/r/pull/6",
        ),
        (
            "https://gitlab.com/g/r/-/merge_requests/8/diffs#note_3",
            "https://gitlab.com/g/r/-/merge_requests/8/diffs#note_3",
        ),
        (
            "https://codeberg.org/o/r/pulls/9/files",
            "https://codeberg.org/o/r/pulls/9/files",
        ),
        (
            "https://github.com/o/r/commit/0053d5e/files",
            "https://github.com/o/r/commit/0053d5e",
        ),
    ] {
        assert_eq!(page(url).url, opened, "{url}");
    }
}

#[test]
fn a_url_that_isnt_an_issue_pull_request_or_commit_of_a_known_forge_is_none() {
    for url in [
        "https://github.com/o/r",
        "https://github.com/o/r/issues",
        "https://github.com/o/r/issues/abc",
        "https://github.com/o/r/issues/0",
        "https://github.com/o/r/commit/xyz1234",
        "https://github.com/o/r/commit/abc12",
        "https://github.com/o/r/pulls/6",
        "https://example.com/o/r/issues/1",
        "https://gitlab.com/g/r/issues/1",
        "https://codeberg.org/o/r/pull/1",
        "ftp://github.com/o/r/issues/1",
        "https://github.com/o/r/issues/1 and more",
    ] {
        is_none(url);
    }
}

#[test]
fn a_url_is_on_a_forge_only_when_its_host_is_the_forge_itself() {
    for url in [
        "https://github.com@evil.example/o/r/issues/1",
        "https://user@github.com/o/r/issues/1",
        "https://github.com.evil.example/o/r/issues/1",
        "https://evil.example/github.com/o/r/issues/1",
        "https://evil.example/?github.com/o/r/issues/1",
        "https://github.com:443/o/r/issues/1",
        "https://gitlab.com:443/g/r/-/issues/1",
        "https://codeberg.org:443/o/r/issues/1",
    ] {
        is_none(url);
    }
}

#[test]
fn a_bare_number_is_read_whatever_projects_are_known() {
    assert!(matches!(read(" #123\n", &[]), Some(Reference::Number(123))));
    assert!(matches!(read("#1", &[]), Some(Reference::Number(1))));
}

#[test]
fn a_number_of_the_wrong_shape_is_none() {
    for text in ["#0", "#012", "# 12", "#12a", "#99999999999", "#", "##1", "12"] {
        is_none(text);
    }
}

#[test]
fn a_commit_sha_has_seven_to_forty_lowercase_hex_digits_with_a_letter_and_a_digit() {
    let full = "0053d5e6f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6";

    for sha in ["deadbee1", "0053d5e", full, "1234567a"] {
        match read(&format!("  {sha}\n"), &[]) {
            Some(Reference::Commit(read)) => assert_eq!(read, sha),
            _ => panic!("{sha} is no commit"),
        }
    }
}

#[test]
fn numbers_words_and_hex_of_the_wrong_length_or_case_are_no_commit() {
    for text in [
        "1234567",
        "deadbeef",
        "facaded",
        "a1b2c3",
        "0053D5E6",
        "0053d5e6f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d",
        "0053d5g",
    ] {
        is_none(text);
    }
}

#[test]
fn a_number_written_with_an_exponent_is_no_commit() {
    for text in ["1e10000", "1234e56", "0e123456", "12345678901234567890e1234567890"] {
        is_none(text);
    }
    for sha in ["1e1e100", "e123456", "1234567e", "1234e5a", "12f4e56"] {
        assert!(
            matches!(read(sha, &[]), Some(Reference::Commit(_))),
            "{sha} is no commit"
        );
    }
}

#[test]
fn prose_around_a_reference_is_none() {
    for text in [
        "see SuplenC/kotodama#42 for details",
        "fix #12 now",
        "commit 0053d5e",
        "https://github.com/o/r/issues/1 https://github.com/o/r/issues/2",
        "and/or",
        "",
        "   ",
    ] {
        is_none(text);
    }
}

#[test]
fn a_reference_prints_nothing_of_the_text() {
    let printed = format!(
        "{:?} {:?} {:?}",
        read("o/secret#42", &[]),
        read("#4242", &[]),
        read("deadbee1", &[])
    );

    for secret in ["secret", "42", "deadbee1"] {
        assert!(!printed.contains(secret), "{printed}");
    }
}
