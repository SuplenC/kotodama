use super::*;

#[test]
fn gitmodules_paths_are_read_from_submodule_sections_only() {
    let text = "[core]\n\tpath = no\n[submodule \"a\"]\n\tpath = vendor/a\n\turl = x\n\
                [submodule \"b\"]\n  Path = \"b c\"\n";
    assert_eq!(submodule_paths(text), ["vendor/a", "b c"]);
}

#[test]
fn a_file_named_index_in_the_working_tree_says_nothing_of_when_git_last_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let repository = dir.path().join("app");
    fs::create_dir_all(repository.join(".git")).unwrap();
    fs::write(repository.join("index"), "").unwrap();
    let site = dir.path().join("site");
    fs::create_dir_all(site.join(".git")).unwrap();
    fs::create_dir_all(site.join("index")).unwrap();
    let bare = dir.path().join("bare.git");
    fs::create_dir_all(&bare).unwrap();
    fs::write(bare.join("index"), "").unwrap();

    assert_eq!(last_work(&repository), None);
    assert_eq!(last_work(&site), None);
    assert!(last_work(&bare).is_some());
}
