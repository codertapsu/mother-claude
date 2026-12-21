//! Text as the board keeps it.

use super::*;

#[test]
fn text_is_cleaned_and_bounded() {
    let mut b = Board::new("/p");
    let c = b
        .create(
            TaskDraft {
                title: format!("  bell\u{7} {}", "x".repeat(500)),
                acceptance: vec!["".into(), " one ".into()],
                priority: Some(1),
                class: Some("implement".into()),
                ..Default::default()
            },
            &Actor::User("mac".into()),
            &roles(),
            1,
        )
        .unwrap();
    assert!(!c.task.title.contains('\u{7}'));
    assert_eq!(c.task.title.chars().count(), 200);
    assert_eq!(c.task.acceptance, vec!["one".to_string()]);
    assert_eq!(
        b.create(
            TaskDraft {
                title: "x".into(),
                class: Some("dance".into()),
                ..Default::default()
            },
            &lead(),
            &roles(),
            1
        )
        .unwrap_err()
        .code(),
        "invalid_arguments"
    );
    assert_eq!(
        b.create(
            TaskDraft {
                title: "x".into(),
                priority: Some(9),
                ..Default::default()
            },
            &lead(),
            &roles(),
            1
        )
        .unwrap_err()
        .code(),
        "invalid_arguments"
    );
}
