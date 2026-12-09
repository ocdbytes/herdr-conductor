//! Checks how a repository names files and scopes from its root.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use conductor_core::entry::ScopeError;
use conductor_core::repository::{Repository, normalize};

// The root.

#[test]
fn root_is_the_nearest_folder_upwards_that_passes_the_check() {
    let is_root =
        |folder: &Path| folder == Path::new("/home/me") || folder == Path::new("/home/me/repo");

    let inside = Repository::containing(Path::new("/home/me/repo/src/parser"), is_root);
    let at_the_root = Repository::containing(Path::new("/home/me/repo"), is_root);

    assert_eq!(inside.root(), Path::new("/home/me/repo"));
    assert_eq!(at_the_root.root(), Path::new("/home/me/repo"));
}

#[test]
fn folder_in_no_repository_names_files_and_scopes_by_their_full_paths() {
    let in_project = Repository::containing(Path::new("/home/me/notes"), |_| false);
    // A file in a deeper folder of the same project, seen from there.
    let in_folder = Repository::containing(Path::new("/home/me/notes/src/parser"), |_| false);

    assert_eq!(in_project.root(), Path::new("/"));
    assert_eq!(in_folder.root(), Path::new("/"));
    let scope = in_project
        .scope(["src/parser/*"], Path::new("/home/me/notes"))
        .unwrap();
    let file = in_folder
        .file(Path::new("/home/me/notes/src/parser/lex.rs"))
        .unwrap();
    assert_eq!(scope.patterns(), ["home/me/notes/src/parser/*"]);
    assert_eq!(file.as_str(), "home/me/notes/src/parser/lex.rs");
}

#[test]
fn dots_in_a_folder_are_resolved_before_the_check() {
    // `/repo/src` is not above `/repo/docs`, so it is never checked.
    let is_root = |folder: &Path| folder == Path::new("/repo/src");

    let repository = Repository::containing(Path::new("/repo/src/../docs"), is_root);

    assert_eq!(repository.root(), Path::new("/"));
    assert_eq!(
        Repository::new(Path::new("/repo/./a/..")).root(),
        Path::new("/repo")
    );
}

// Files.

#[test]
fn file_below_the_root_is_named_from_the_root() {
    let repository = Repository::new(Path::new("/repo"));

    let file = repository
        .file(Path::new("/repo/src/parser/lex.rs"))
        .unwrap();
    let dotted = repository
        .file(Path::new("/repo/docs/../src/./lex.rs"))
        .unwrap();

    assert_eq!(file.as_str(), "src/parser/lex.rs");
    assert_eq!(file.full_path(), "/repo/src/parser/lex.rs");
    assert_eq!(dotted.as_str(), "src/lex.rs");
    assert_eq!(dotted.full_path(), "/repo/src/lex.rs");
}

#[test]
fn path_that_is_no_file_of_the_repository_has_no_name() {
    let repository = Repository::new(Path::new("/repo"));

    assert_eq!(repository.file(Path::new("/etc/hosts")), None);
    // A folder whose name only starts like the root is outside.
    assert_eq!(repository.file(Path::new("/repository/x.rs")), None);
    assert_eq!(repository.file(Path::new("/repo/../x.rs")), None);
    // The root is a folder, not a file.
    assert_eq!(repository.file(Path::new("/repo")), None);
    // A scope has text, so a name that is not valid UTF-8 is in none.
    let odd = Path::new("/repo").join(OsStr::from_bytes(b"\xff.rs"));
    assert_eq!(repository.file(&odd), None);
}

// Scope paths as an agent types them.

/// Returns the stored patterns for `typed`, typed in `/repo/src/parser`.
fn stored(typed: &[&str]) -> Result<Vec<String>, ScopeError> {
    Repository::new(Path::new("/repo"))
        .scope(typed, Path::new("/repo/src/parser"))
        .map(|scope| scope.patterns().to_vec())
}

#[test]
fn typed_path_is_stored_relative_to_the_root_of_the_repository() {
    assert_eq!(stored(&["lex.rs"]).unwrap(), ["src/parser/lex.rs"]);
    assert_eq!(stored(&["./tokens/*"]).unwrap(), ["src/parser/tokens/*"]);
    assert_eq!(stored(&["../ast.rs"]).unwrap(), ["src/ast.rs"]);
    assert_eq!(
        stored(&["/repo/docs/grammar.md"]).unwrap(),
        ["docs/grammar.md"]
    );
}

#[test]
fn scope_has_the_root_that_its_patterns_are_named_from() {
    let cwd = Path::new("/repo/src/parser");
    let in_repository = Repository::new(Path::new("/repo")).scope(["lex.rs"], cwd);
    let in_no_repository = Repository::containing(cwd, |_| false).scope(["lex.rs"], cwd);

    assert_eq!(in_repository.unwrap().root(), "/repo");
    assert_eq!(in_no_repository.unwrap().root(), "/");
}

#[test]
fn star_alone_stays_the_whole_bucket_wherever_it_is_typed() {
    assert_eq!(stored(&["*"]).unwrap(), ["*"]);
    // The root itself covers everything too.
    assert_eq!(stored(&["../.."]).unwrap(), ["*"]);
}

#[test]
fn path_outside_the_repository_is_refused() {
    assert_eq!(
        stored(&["../../../other/x.rs"]),
        Err(ScopeError::OutsideRoot)
    );
    assert_eq!(stored(&["/etc/hosts"]), Err(ScopeError::OutsideRoot));
    // A folder whose name only starts like the root is outside too.
    assert_eq!(stored(&["/repository/x.rs"]), Err(ScopeError::OutsideRoot));
}

#[test]
fn rules_of_a_scope_hold_for_typed_paths_too() {
    assert_eq!(stored(&[]), Err(ScopeError::Empty));
    assert_eq!(stored(&["lex.rs", " "]), Err(ScopeError::EmptyPattern));
    assert_eq!(stored(&["*", "lex.rs"]), Err(ScopeError::StarWithPaths));
}

#[test]
fn normalize_resolves_dots_by_their_names() {
    assert_eq!(
        normalize(Path::new("/repo/src/./parser/../lex.rs")),
        Path::new("/repo/src/lex.rs")
    );
    assert_eq!(normalize(Path::new("/../x")), Path::new("/x"));
    assert_eq!(normalize(Path::new("a/b/../../c")), Path::new("c"));
}

#[test]
fn normalize_keeps_the_dots_that_lead_out_of_a_relative_path() {
    assert_eq!(normalize(Path::new("../x")), Path::new("../x"));
    assert_eq!(normalize(Path::new("a/../../b")), Path::new("../b"));
    assert_eq!(normalize(Path::new("../../a/../b")), Path::new("../../b"));
}
