//! Blackbox UI test: About shows what `loveletter version` reports: the
//! name, the version, the author and the repository. A screen reader can
//! also find the logo. The scenario reads the link to the repository and
//! never presses it, because the test machines have no web browser. A fact shown only in the GUI would be a bug, because About is the
//! CLI's `version` command with a picture.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

#[test]
fn about_shows_the_name_version_author_and_repository_the_cli_reports() {
    let version =
        loveletter_ui_blackbox::cli_ok(None, &["version"]).unwrap_or_else(|e| panic!("{e:#}"));
    let name = version["name"].as_str().unwrap().to_owned();
    let author = version["author"].as_str().unwrap().to_owned();
    let number = version["version"].as_str().unwrap().to_owned();
    assert_eq!(name, ids::APP_TITLE);
    let repository = version["repository"].as_str().unwrap().to_owned();
    assert_eq!(author, ids::APP_AUTHOR);
    assert_eq!(repository, ids::APP_REPOSITORY);

    let scenario = Scenario {
        name: "about",
        font: None,
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_ABOUT),
            Step::ExpectPresent(ids::ABOUT_WINDOW),
            // macOS: three labels, the link and the logo, each its own element.
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(ids::ABOUT_NAME, name.clone())),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(
                    ids::ABOUT_VERSION,
                    ids::about_version_line(&number),
                )),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(
                    ids::ABOUT_AUTHOR,
                    ids::about_author_line(&author),
                )),
            ),
            // The link shows the address, and a screen reader hears what a
            // press does.
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(ids::ABOUT_REPOSITORY, repository.clone())),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectHeard(
                    ids::ABOUT_REPOSITORY,
                    ids::about_repository_help().to_owned(),
                )),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectPresent(ids::ABOUT_LOGO)),
            ),
            Step::OnlyOn(Platform::MacOs, Box::new(Step::Press(ids::ABOUT_CLOSE))),
            // Linux: libadwaita's dialog puts the same facts into its
            // accessible description, as one string.
            Step::OnlyOn(
                Platform::Linux,
                Box::new(Step::ExpectValueContains(ids::ABOUT_WINDOW, author.clone())),
            ),
            Step::OnlyOn(
                Platform::Linux,
                Box::new(Step::ExpectValueContains(
                    ids::ABOUT_WINDOW,
                    repository.clone(),
                )),
            ),
            // libadwaita keeps the Website row on the Details page. A screen
            // reader hears the address as the row's description.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::ABOUT_DETAILS))),
            Step::OnlyOn(
                Platform::Linux,
                Box::new(Step::ExpectHeard(ids::ABOUT_REPOSITORY, repository.clone())),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
