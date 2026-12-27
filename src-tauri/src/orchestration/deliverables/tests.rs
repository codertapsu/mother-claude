//! How a delivered file is shown: text (Markdown by its name) or an image
//! told by its first bytes, and never a web page, a secret's name or
//! anything else.

use super::*;

fn text(path: &str, body: &[u8]) -> (String, bool) {
    match shown(path, body) {
        Ok(Shown::Text { text, markdown }) => (text, markdown),
        other => panic!("{path}: {other:?}"),
    }
}

fn refused(path: &str, body: &[u8]) -> &'static str {
    match shown(path, body) {
        Err(e) => e.code(),
        Ok(s) => panic!("{path}: shown as {s:?}"),
    }
}

#[test]
fn text_is_shown_as_markdown_by_its_name() {
    assert_eq!(
        text("docs/report.md", b"# Findings\n"),
        ("# Findings\n".to_string(), true)
    );
    assert!(text("NOTES.Markdown", b"x").1);
    assert_eq!(
        text("data/rows.csv", b"a,b\n1,2\n"),
        ("a,b\n1,2\n".to_string(), false)
    );
    // A byte-order mark is left out; a drawing is its text.
    assert_eq!(text("a.txt", b"\xEF\xBB\xBFhello").0, "hello");
    assert!(!text("logo.svg", b"<svg></svg>").1);
    // A page about pages is still Markdown.
    assert!(text("guide.md", b"# Pages\n\nWrite `<html>` first.\n").1);
    assert_eq!(text("empty.md", b"").0, "");
}

#[test]
fn an_image_is_told_by_its_first_bytes() {
    let image = |b: &[u8]| match shown("drawing.md", b) {
        Ok(Shown::Image { mime }) => mime,
        other => panic!("{other:?}"),
    };
    assert_eq!(image(b"\x89PNG\r\n\x1a\n\0\0"), "image/png");
    assert_eq!(image(b"\xFF\xD8\xFF\xE0"), "image/jpeg");
    assert_eq!(image(b"GIF89a\x01\0"), "image/gif");
    assert_eq!(image(b"RIFF\x10\0\0\0WEBPVP8 "), "image/webp");
    let mut large = b"\x89PNG\r\n\x1a\n".to_vec();
    large.resize(IMAGE_MAX as usize + 1, 0);
    assert_eq!(refused("pic.png", &large), "deliverable_too_large");
}

#[test]
fn a_web_page_or_anything_else_is_never_shown() {
    for name in ["site/index.html", "a.HTM", "page.xhtml", "saved.mhtml"] {
        assert_eq!(
            refused(name, b"plain words"),
            "deliverable_not_shown",
            "{name}"
        );
    }
    for body in [
        b"<!DOCTYPE html><p>x</p>".as_slice(),
        b"\n  <html lang=\"en\">",
        b"<?xml version=\"1.0\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\">",
        b"\xEF\xBB\xBF<!doctype HTML>",
    ] {
        assert_eq!(refused("notes.md", body), "deliverable_not_shown");
    }
    assert_eq!(
        refused("doc.pdf", b"%PDF-1.7\n\0\0"),
        "deliverable_not_shown"
    );
    assert_eq!(
        refused("a.txt", b"\xC3\x28 not UTF-8"),
        "deliverable_not_shown"
    );
    let mut long = vec![b'a'; TEXT_MAX];
    assert_eq!(text("long.txt", &long).0.len(), TEXT_MAX);
    long.push(b'a');
    assert_eq!(refused("long.txt", &long), "deliverable_too_large");
}

#[test]
fn a_secrets_name_is_refused_before_anything_is_read() {
    for path in [
        ".env",
        "config/.env.local",
        "keys/id_rsa",
        "server.pem",
        "credentials.json",
    ] {
        let e = refuse_name(path).unwrap_err();
        assert_eq!(e.code(), "deliverable_refused", "{path}");
    }
    // (A web page is handed out to be saved, and never shown.)
    assert!(refuse_name("site/index.html").is_ok());
    assert_eq!(
        refused("site/index.html", b"hello"),
        "deliverable_not_shown"
    );
    assert!(refuse_name("docs/environment.md").is_ok());
}

#[test]
fn a_place_of_claude_codes_or_ours_is_refused() {
    let config = PathBuf::from("/home/me/.claude");
    let forbidden = vec![config.clone()];
    let inside = joined(Path::new("/home/me"), ".claude/settings.json");
    assert_eq!(
        refuse_place(&forbidden, &inside, ".claude/settings.json")
            .unwrap_err()
            .code(),
        "deliverable_refused"
    );
    let project = joined(Path::new("/home/me/shop"), ".claude/notes.md");
    assert!(refuse_place(&forbidden, &project, ".claude/notes.md").is_ok());
}

#[test]
fn each_refusal_has_its_status() {
    use axum::http::StatusCode;
    let status = |e: ReadError| e.into_api().status;
    assert_eq!(status(ReadError::NoTask(1)), StatusCode::NOT_FOUND);
    assert_eq!(
        status(ReadError::NoFile(String::new())),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(ReadError::Refused(String::new())),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status(ReadError::NotDelivered(String::new())),
        StatusCode::CONFLICT
    );
    assert_eq!(
        status(ReadError::Elsewhere(String::new())),
        StatusCode::CONFLICT
    );
    assert_eq!(
        status(ReadError::TooLarge(String::new())),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        status(ReadError::NotShown(String::new())),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(
        status(ReadError::Failed(String::new())),
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[test]
fn a_file_that_came_is_said_once_and_never_for_another_round() {
    let found = |sha: &str| Delivered {
        state: DeliveredState::Ok,
        sha256: Some(sha.to_string()),
        ..Delivered::unchecked("film.mp4")
    };
    let of = |sha: &str| ("team".to_string(), 3, found(sha));
    let shelf = Shelf::default();
    let put = |sha: &str, ended: Option<Ended>| {
        let file = Coming {
            of: of(sha),
            to: PathBuf::from(sha),
            size: 9,
            ended: ended.map(|how| (how, Instant::now())),
        };
        shelf.coming().insert(sha.to_string(), file);
    };
    put("one", None);
    assert!(matches!(
        on_its_way(&shelf, &of("one")),
        Some(Way::Coming(0, 9))
    ));
    assert_eq!(shelf.parts().len(), 1, "what came of it is kept");
    put("one", Some(Ended::Came));
    assert!(shelf.parts().is_empty());
    // The next round's file is another one, whatever came of the first.
    assert!(on_its_way(&shelf, &of("two")).is_none());
    let Some(Way::Came(at)) = on_its_way(&shelf, &of("one")) else {
        panic!("it came");
    };
    assert_eq!(at, Path::new("one"));
    // Asked again, its computer says what it is now.
    assert!(on_its_way(&shelf, &of("one")).is_none());
    put("two", Some(Ended::Failed("off".into())));
    assert!(matches!(on_its_way(&shelf, &of("two")), Some(Way::Failed(why)) if why == "off"));
    assert!(on_its_way(&shelf, &of("two")).is_none());
}
