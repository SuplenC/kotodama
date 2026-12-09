use super::*;

fn on(forge: Forge, path: &str) -> Repository {
    Repository {
        forge,
        path: path.to_owned(),
    }
}

#[test]
fn a_remote_on_github_is_read_in_each_form_git_writes_it() {
    for url in [
        "git@github.com:SuplenC/kotodama.git",
        "git@github.com:SuplenC/kotodama",
        "github.com:SuplenC/kotodama.git",
        "https://github.com/SuplenC/kotodama.git",
        "https://github.com/SuplenC/kotodama",
        "https://github.com/SuplenC/kotodama/",
        "http://github.com/SuplenC/kotodama",
        "ssh://git@github.com/SuplenC/kotodama.git",
        "ssh://git@ssh.github.com:443/SuplenC/kotodama.git",
        "git+ssh://git@github.com/SuplenC/kotodama.git",
        "git://github.com/SuplenC/kotodama.git",
        "https://GitHub.com/SuplenC/kotodama",
    ] {
        assert_eq!(
            Repository::from_remote(url),
            Some(on(Forge::GitHub, "SuplenC/kotodama")),
            "{url}"
        );
    }
}

#[test]
fn credentials_in_a_remote_are_never_kept() {
    let repository = Repository::from_remote("https://user:ghp_secret@github.com/o/r.git").unwrap();

    assert_eq!(repository.url(), "https://github.com/o/r");
    assert!(!format!("{repository:?}").contains("secret"));
}

#[test]
fn gitlab_keeps_its_subgroups_and_codeberg_is_known() {
    assert_eq!(
        Repository::from_remote("git@gitlab.com:group/sub/app.git"),
        Some(on(Forge::GitLab, "group/sub/app"))
    );
    assert_eq!(
        Repository::from_remote("https://codeberg.org/forgejo/forgejo.git"),
        Some(on(Forge::Codeberg, "forgejo/forgejo"))
    );
}

#[test]
fn a_remote_elsewhere_or_of_the_wrong_shape_is_on_no_forge() {
    for url in [
        "git@example.com:o/r.git",
        "https://github.com.example.com/o/r",
        "https://github.com/o",
        "https://github.com/o/r/tree/main",
        "git@gitlab.com:app.git",
        "https://github.com/../r",
        "/srv/git/app.git",
        "../app",
        "file:///srv/git/app.git",
        "",
    ] {
        assert_eq!(Repository::from_remote(url), None, "{url}");
    }
}

#[test]
fn each_forge_has_its_own_issue_address() {
    let github = on(Forge::GitHub, "o/r");
    let gitlab = on(Forge::GitLab, "g/sub/r");
    let codeberg = on(Forge::Codeberg, "o/r");

    assert_eq!(github.url(), "https://github.com/o/r");
    assert_eq!(github.issue(42), "https://github.com/o/r/issues/42");
    assert_eq!(gitlab.issue(42), "https://gitlab.com/g/sub/r/-/issues/42");
    assert_eq!(codeberg.issue(42), "https://codeberg.org/o/r/issues/42");
}

#[test]
fn a_config_names_the_remote_gh_would_pick_upstream_then_github_then_origin() {
    let config = "[core]\n\tbare = false\n\
                  [remote \"origin\"]\n\turl = git@github.com:me/app.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\
                  [remote \"upstream\"]\n\turl = https://github.com/them/app.git\n\
                  [branch \"main\"]\n\tremote = origin\n";

    assert_eq!(remote(config), Some(on(Forge::GitHub, "them/app")));
    assert_eq!(
        remote(
            "[remote \"origin\"]\n\turl = git@github.com:me/app.git\n[remote \"github\"]\n\turl = git@github.com:gh/app\n"
        ),
        Some(on(Forge::GitHub, "gh/app"))
    );
    assert_eq!(
        remote(
            "[remote \"fork\"]\n\turl = git@github.com:fork/app\n[remote \"origin\"]\n\turl = git@github.com:me/app\n"
        ),
        Some(on(Forge::GitHub, "me/app"))
    );
    assert_eq!(
        remote("[remote \"a\"]\n\turl = git@gitlab.com:g/a\n[remote \"b\"]\n\turl = git@github.com:o/b\n"),
        Some(on(Forge::GitLab, "g/a"))
    );
}

#[test]
fn a_remote_on_no_forge_gives_way_to_one_on_a_forge() {
    let config = "[remote \"origin\"]\n\turl = git@example.com:me/app.git\n\
                  [remote \"mirror\"]\n\turl = git@codeberg.org:me/app.git\n";

    assert_eq!(remote(config), Some(on(Forge::Codeberg, "me/app")));
    assert_eq!(remote("[remote \"origin\"]\n\turl = /srv/git/app.git\n"), None);
    assert_eq!(remote("[core]\n\tbare = true\n"), None);
}

#[test]
fn a_config_is_read_as_git_writes_it_by_hand_too() {
    let config = "# A comment\n[Remote \"origin\"] ; trailing\n  URL=\"git@github.com:o/r.git\"\n";

    assert_eq!(remote(config), Some(on(Forge::GitHub, "o/r")));
}

#[test]
fn a_remote_that_insteadof_or_an_ssh_host_alias_renames_is_on_no_forge() {
    let instead_of = "[url \"git@github.com:\"]\n\tinsteadOf = gh:\n[remote \"origin\"]\n\turl = gh:o/r.git\n";
    let alias = "[remote \"origin\"]\n\turl = git@github-work:o/r.git\n";

    assert_eq!(remote(instead_of), None);
    assert_eq!(remote(alias), None);
}

#[test]
fn of_a_remote_with_several_urls_the_first_names_the_repository() {
    let config = "[remote \"origin\"]\n\turl = git@github.com:first/app.git\n\turl = git@gitlab.com:second/app.git\n";

    assert_eq!(remote(config), Some(on(Forge::GitHub, "first/app")));
}
