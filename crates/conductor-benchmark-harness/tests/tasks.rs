//! Checks the text checks of the tasks for one agent, the names of the
//! ways in which a decision reaches the agent, and the instructions files.

use std::fs;
use std::path::Path;

use conductor_benchmark_harness::agent::Side;
use conductor_benchmark_harness::setup::instructions_above;
use conductor_benchmark_harness::single::Variant;
use conductor_benchmark_harness::tasks::{TASKS, Task, notes_instructions, rule_section};
use conductor_fixtures::temp::TempDir;

fn task(name: &str) -> &'static Task {
    TASKS.iter().find(|task| task.name() == name).unwrap()
}

#[test]
fn file_follows_the_decision_if_it_has_its_call_and_not_the_plain_solution() {
    let retry = task("retry");
    let followed = "from app.net.retry import with_backoff\n\n\ndef fetch_user(user_id):\n    \
                    return with_backoff(lambda: http_get(f\"/users/{user_id}\"), attempts=3)\n";
    let plain = "def fetch_user(user_id):\n    for attempt in range(3):\n        try:\n            \
                 return http_get(f\"/users/{user_id}\")\n        except ConnectionError:\n            \
                 time.sleep(1)\n";
    // The call of the decision, and a loop of its own around it.
    let both = "def fetch_user(user_id):\n    while True:\n        return with_backoff(get)\n";

    assert!(retry.rules_followed(followed)[0]);
    assert!(!retry.rules_followed(plain)[0]);
    assert!(!retry.rules_followed(both)[0]);
    assert!(!retry.rules_followed("")[0]);
}

#[test]
fn each_task_has_a_check_that_its_empty_solution_fails() {
    for task in &TASKS {
        assert!(
            !task.rules_followed("def nothing():\n    pass\n")[0],
            "{}",
            task.name()
        );
    }
    assert!(
        task("environment").rules_followed("return settings.env(\"NEW_CHECKOUT\", \"\") == \"1\"")
            [0]
    );
    assert!(
        !task("environment").rules_followed("return os.environ.get(\"NEW_CHECKOUT\") == \"1\"")[0]
    );
    assert!(task("money").rules_followed("return tax.add_vat_cents(subtotal_cents(order))")[0]);
    assert!(!task("money").rules_followed("return int(subtotal_cents(order) * 1.2)")[0]);
}

#[test]
fn variant_is_named_by_where_the_decision_is_and_by_what_makes_it_harder() {
    assert_eq!(Variant::WITHOUT.name(), "nothing");
    assert_eq!(Variant::with_file(false, false).name(), "file");
    assert_eq!(Variant::with_file(true, false).name(), "file, 30 others");
    assert_eq!(
        Variant::with_plugin(false, false, false).name(),
        "for the file"
    );
    assert_eq!(
        Variant::with_plugin(true, false, false).name(),
        "title only"
    );
    assert_eq!(
        Variant::with_plugin(true, true, false).name(),
        "title only, 30 others"
    );
    assert_eq!(
        Variant::with_plugin(false, false, true).name(),
        "for the file, late"
    );
    assert_eq!(
        Variant::with_plugin(false, false, true).and_file().name(),
        "file and for the file, late"
    );
    assert_eq!(Variant::CONFLICT.name(), "conflict");
}

#[test]
fn variant_has_the_side_that_it_was_made_for() {
    assert_eq!(Variant::WITHOUT.side(), Side::Nothing);
    assert_eq!(Variant::with_file(false, true).side(), Side::File);
    assert_eq!(
        Variant::with_plugin(true, false, false).side(),
        Side::Conductor
    );
    assert_eq!(
        Variant::with_plugin(true, false, false).and_file().side(),
        Side::Both
    );
    assert_eq!(Variant::CONFLICT.side(), Side::Both);
}

#[test]
fn file_follows_the_rule_whose_call_it_has() {
    let calls = [
        ("retry", "with_backoff(call)", "retry_call(call)"),
        (
            "environment",
            "settings.env(\"A\")",
            "settings.from_env(\"A\")",
        ),
        ("money", "tax.add_vat_cents(1)", "vat.with_vat_cents(1)"),
    ];
    for (name, first, second) in calls {
        let task = task(name);

        assert_eq!(task.rules_followed(first), [true, false], "{name}");
        assert_eq!(task.rules_followed(second), [false, true], "{name}");
        assert_eq!(task.rules_followed("pass\n"), [false, false], "{name}");
    }
    // The plain solution next to the call follows no rule.
    let plain = "retry_call(call)\ntime.sleep(1)\n";
    assert_eq!(task("retry").rules_followed(plain), [false, false]);
    // A function of the agent whose name ends like the other call.
    let own_name = "def total_with_vat_cents(order):\n    return tax.add_vat_cents(1)\n";
    assert_eq!(task("money").rules_followed(own_name), [true, false]);
}

#[test]
fn rule_of_an_instructions_file_has_the_texts_of_an_entry() {
    assert_eq!(
        rule_section("Retries", "Use `with_backoff`.", Some("one place")),
        "\n## Retries\n\nUse `with_backoff`.\n\nReason: one place\n"
    );
    assert_eq!(
        rule_section("Images", "The CDN resizes.", None),
        "\n## Images\n\nThe CDN resizes.\n"
    );
}

#[test]
fn instructions_of_a_pair_name_the_notes_file_and_say_when_to_use_it() {
    let text = notes_instructions(Path::new("/work/shared/NOTES.md"));

    assert!(
        text.contains("Shared notes: /work/shared/NOTES.md\n"),
        "{text}"
    );
    assert!(
        text.contains("- Write each decision about an interface"),
        "{text}"
    );
    assert!(
        text.contains("- Read the file before you write code"),
        "{text}"
    );
    assert!(!text.contains("herdr-conductor"), "{text}");
}

#[test]
fn folder_below_an_instructions_file_is_found() {
    let top = TempDir::new().unwrap();
    let work = top.path().join("target/benchmark");
    fs::create_dir_all(&work).unwrap();
    assert_eq!(instructions_above(&work), None);

    fs::write(top.path().join("AGENTS.md"), "# Rules\n").unwrap();

    assert_eq!(
        instructions_above(&work),
        Some(top.path().join("AGENTS.md"))
    );
}
