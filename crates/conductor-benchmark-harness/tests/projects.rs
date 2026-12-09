//! Checks the projects for two agents: their hidden tests tell a reference
//! solution from an empty project, and the merge takes the right files.

use std::fs;
use std::path::Path;

use conductor_benchmark_harness::pair::{copy_tree, hidden_tests, merge};
use conductor_benchmark_harness::tasks::{PROJECTS, Project};
use conductor_fixtures::temp::TempDir;

/// Returns the project with the name `name`.
fn project(name: &str) -> &'static Project {
    PROJECTS
        .iter()
        .find(|project| project.name() == name)
        .unwrap()
}

/// Makes the copy of `project` that one agent leaves: the empty project,
/// with the files `own` taken from the reference solution.
fn copy_with(project: &Project, own: &[&str], folder: &Path) {
    copy_tree(&project.folder().join("template"), folder).unwrap();
    for file in own {
        let target = folder.join(file);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(project.folder().join("reference").join(file), target).unwrap();
    }
}

#[test]
fn hidden_tests_fail_on_the_empty_project_and_pass_on_the_reference() {
    for project in &PROJECTS {
        let dir = TempDir::new().unwrap();
        copy_tree(&project.folder().join("template"), dir.path()).unwrap();

        let (empty, _) = hidden_tests(project, dir.path()).unwrap();
        copy_tree(&project.folder().join("reference"), dir.path()).unwrap();
        let (reference, line) = hidden_tests(project, dir.path()).unwrap();

        assert!(!empty, "{}", project.name());
        assert!(reference, "{}: {line}", project.name());
    }
}

#[test]
fn every_project_has_a_task_for_each_agent() {
    for project in &PROJECTS {
        for task in ["task_a.txt", "task_b.txt"] {
            let text = fs::read_to_string(project.folder().join(task)).unwrap();
            assert!(text.contains("Another agent"), "{} {task}", project.name());
        }
    }
}

#[test]
fn merge_takes_the_files_of_each_agent_from_its_own_copy() {
    let stock = project("stock");
    let dir = TempDir::new().unwrap();
    let (a, b, merged) = (
        dir.path().join("a"),
        dir.path().join("b"),
        dir.path().join("merged"),
    );
    copy_with(stock, &["shop/inventory.py"], &a);
    copy_with(stock, &["shop/checkout.py"], &b);
    // The second agent also wrote a helper file of its own.
    fs::write(
        b.join("shop/errors.py"),
        "class Oops(Exception):\n    pass\n",
    )
    .unwrap();

    let crossed = merge(stock, &a, &b, &merged).unwrap();

    assert!(!crossed);
    let read = |file: &str| fs::read_to_string(merged.join(file)).unwrap();
    assert!(read("shop/inventory.py").contains("def reserve("));
    assert!(read("shop/checkout.py").contains("def checkout("));
    assert!(read("shop/errors.py").contains("Oops"));
    assert!(hidden_tests(stock, &merged).unwrap().0);
}

#[test]
fn file_of_the_first_agent_that_the_second_one_changed_is_not_merged() {
    let stock = project("stock");
    let dir = TempDir::new().unwrap();
    let (a, b, merged) = (
        dir.path().join("a"),
        dir.path().join("b"),
        dir.path().join("merged"),
    );
    copy_with(stock, &["shop/inventory.py"], &a);
    copy_with(stock, &["shop/checkout.py"], &b);
    // The second agent wrote its own guess of the module of the first one.
    fs::write(
        b.join("shop/inventory.py"),
        "def take(sku, quantity):\n    pass\n",
    )
    .unwrap();

    let crossed = merge(stock, &a, &b, &merged).unwrap();

    assert!(crossed);
    let inventory = fs::read_to_string(merged.join("shop/inventory.py")).unwrap();
    assert!(inventory.contains("def reserve("), "{inventory}");
}

#[test]
fn work_that_does_not_fit_fails_the_hidden_tests() {
    let stock = project("stock");
    let dir = TempDir::new().unwrap();
    let (a, b, merged) = (
        dir.path().join("a"),
        dir.path().join("b"),
        dir.path().join("merged"),
    );
    copy_with(stock, &["shop/inventory.py"], &a);
    copy_with(stock, &["shop/checkout.py"], &b);
    // The first agent named its function in another way than the second
    // one expects.
    let inventory = fs::read_to_string(a.join("shop/inventory.py")).unwrap();
    fs::write(
        a.join("shop/inventory.py"),
        inventory.replace("def reserve(", "def take_out("),
    )
    .unwrap();

    merge(stock, &a, &b, &merged).unwrap();

    let (passed, line) = hidden_tests(stock, &merged).unwrap();
    assert!(!passed, "{line}");
}
