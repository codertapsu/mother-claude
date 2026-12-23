//! What speaks in the person's name (docs/BROWSER.md §6): on a social site,
//! pressing *Publish*, *Comment* or *Send* is asked about first, as other
//! risky actions are, with what is written on the page on the card.
//!
//! Judged from what the extension tells of the page at that moment
//! (`inspect`, 0.1.7: what a press lands on, what has the focus, what the
//! editors hold), else from the last snapshot; never from what a session
//! says. What nobody can tell is asked about while a text is written there.

use serde::Deserialize;
use serde_json::Value;

use super::page::RefInfo;

/// Sites where people speak in public or to each other, by domain suffix.
pub const SOCIAL: &[&str] = &[
    "facebook.com",
    "messenger.com",
    "instagram.com",
    "threads.net",
    "threads.com",
    "x.com",
    "twitter.com",
    "linkedin.com",
    "tiktok.com",
    "youtube.com",
    "reddit.com",
    "pinterest.com",
    "zalo.me",
];

pub fn is_social(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    SOCIAL
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// What a button says that publishes, schedules, pays to be seen or sends.
/// Compared whole, without case and without a "(Public)" at the end.
const WORDS: &[&str] = &[
    // English
    "publish",
    "publish now",
    "post",
    "post now",
    "post all",
    "tweet",
    "repost",
    "share",
    "share now",
    "schedule",
    "schedule post",
    "boost post",
    "boost now",
    "promote",
    "send",
    "send now",
    "send message",
    "press enter to send",
    "press enter to post",
    // Vietnamese
    "đăng",
    "đăng ngay",
    "đăng bài",
    "đăng lại",
    "xuất bản",
    "xuất bản ngay",
    "chia sẻ",
    "chia sẻ ngay",
    "lên lịch",
    "lên lịch đăng",
    "quảng cáo bài viết",
    "gửi",
    "gửi ngay",
    "gửi tin nhắn",
    "nhấn enter để gửi",
    "nhấn enter để đăng",
    // Spanish, Portuguese
    "publicar",
    "publicar ahora",
    "publicar agora",
    "postar",
    "compartir",
    "compartir ahora",
    "compartilhar",
    "compartilhar agora",
    "partilhar",
    "programar",
    "agendar",
    "enviar",
    // French, German, Italian
    "publier",
    "publier maintenant",
    "partager",
    "partager maintenant",
    "programmer",
    "envoyer",
    "posten",
    "veröffentlichen",
    "teilen",
    "jetzt teilen",
    "planen",
    "senden",
    "pubblica",
    "condividi",
    "programma",
    "invia",
    // Indonesian, Thai, Russian
    "posting",
    "terbitkan",
    "bagikan",
    "bagikan sekarang",
    "jadwalkan",
    "kirim",
    "โพสต์",
    "เผยแพร่",
    "แชร์",
    "ส่ง",
    "опубликовать",
    "поделиться",
    "отправить",
    // Chinese, Japanese, Korean
    "发布",
    "立即发布",
    "发帖",
    "分享",
    "发送",
    "發佈",
    "發布",
    "張貼",
    "傳送",
    "公開",
    "公開する",
    "投稿",
    "投稿する",
    "シェア",
    "シェアする",
    "送信",
    "게시",
    "게시하기",
    "공유",
    "공유하기",
    "보내기",
];

/// What a button says that sends what is written — and, while nothing is,
/// mostly opens the field for it.
const WHILE_WRITING: &[&str] = &[
    "submit",
    "save",
    "save changes",
    "update",
    "done",
    "lưu",
    "lưu thay đổi",
    "cập nhật",
    "xong",
    "reply",
    "comment",
    "trả lời",
    "phản hồi",
    "bình luận",
    "responder",
    "comentar",
    "répondre",
    "commenter",
    "antworten",
    "kommentieren",
    "rispondi",
    "commenta",
    "balas",
    "komentari",
    "ตอบกลับ",
    "ответить",
    "回复",
    "评论",
    "回覆",
    "留言",
    "返信",
    "コメント",
    "답글 달기",
    "댓글 달기",
];

/// Fields of one line that are for speaking, by what their name has in it.
const SPOKEN_IN: &[&str] = &[
    "comment",
    "reply",
    "message",
    "bình luận",
    "trả lời",
    "phản hồi",
    "tin nhắn",
];

/// The languages whose words above are all of them, as far as we know. In
/// another one, any button asks while a text is written.
const SURE: &[&str] = &["en", "vi"];

/// An element, as the extension tells of it now or as a snapshot named it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct What {
    pub role: String,
    pub name: String,
    /// It takes typed text.
    pub editable: bool,
    /// … on several lines: a comment, a message, a post. One line is mostly a
    /// search.
    pub lines: bool,
    /// On one line: the button of its form that *Enter* presses.
    pub submits: Option<Box<What>>,
    /// A press sets it off, whatever its role says.
    pub press: bool,
    /// What a click on it sets off around it.
    pub within: Vec<What>,
}

impl From<&RefInfo> for What {
    fn from(r: &RefInfo) -> Self {
        let field = |roles: &[&str]| roles.contains(&r.role.as_str());
        Self {
            role: r.role.clone(),
            name: r.name.clone(),
            editable: field(&["textbox", "searchbox", "combobox", "spinbutton"]),
            // A snapshot does not say; a search has roles of its own.
            lines: field(&["textbox"]),
            ..Self::default()
        }
    }
}

/// What one of a page's fields holds.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Editor {
    pub text: String,
    pub name: String,
    pub focused: bool,
    /// Of one line: a title, a link, a name.
    pub one: bool,
}

/// What the extension tells of a page (`inspect`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Seen {
    /// Where the action lands.
    pub on: Option<What>,
    /// What has the focus; nothing: the page itself.
    pub focus: Option<What>,
    pub editors: Vec<Editor>,
    /// The page's language.
    pub lang: String,
}

impl Seen {
    /// What is written on the page, for a person to read: where the caret is
    /// first, the fields of one line last.
    pub fn written(&self) -> Vec<&Editor> {
        let texts = self.editors.iter().filter(|e| !e.text.trim().is_empty());
        let mut written: Vec<&Editor> = texts.collect();
        written.sort_by_key(|e| (!e.focused, e.one));
        written
    }

    /// A post, a comment or a message is begun: a field of one line is mostly
    /// a search, unless its name says otherwise.
    fn writing(&self) -> bool {
        let mut written = self.written().into_iter();
        written.any(|e| !e.one || for_speaking(&e.name))
    }

    /// Whether `action` would still do on the page as it is `now` what a
    /// person read about: land where it did, with the same text there.
    pub fn same(&self, now: &Seen, action: &str) -> bool {
        let lands = if action == "press" {
            self.focus == now.focus
        } else {
            self.on == now.on
        };
        let texts = |s: &Seen| -> Vec<(String, String)> {
            let all = s
                .editors
                .iter()
                .map(|e| (e.name.clone(), e.text.trim().to_string()));
            all.filter(|(_, text)| !text.is_empty()).collect()
        };
        lands && texts(self) == texts(now)
    }
}

/// What the session did on a page since it opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Did {
    /// Typed or filled something in.
    pub wrote: bool,
    /// Handed it files: a picture alone is a post or an answer too.
    pub gave: bool,
}

/// What is known of the page, for what its words do not say.
struct Page<'a> {
    seen: Option<&'a Seen>,
    did: Did,
}

impl Page<'_> {
    /// Something is there that could go out.
    fn writing(&self) -> bool {
        self.did.gave || self.seen.map_or(self.did.wrote, Seen::writing)
    }

    /// The words above are all there are in its language.
    fn knows_its_words(&self) -> bool {
        let lang = self.seen.map_or("", |s| s.lang.as_str());
        let lang = lang.split(['-', '_']).next().unwrap_or_default();
        SURE.iter().any(|l| l.eq_ignore_ascii_case(lang))
    }

    /// Why it asks when nobody can tell.
    fn unsure(&self) -> &'static str {
        if self.seen.is_some() {
            UNSURE
        } else {
            BLIND
        }
    }
}

const SAYS: &str = "It publishes or sends something in your name.";
const UNSURE: &str =
    "Something is written or attached on this page, and Mother Claude cannot tell whether this \
     sends it in your name.";
const BLIND: &str =
    "Mother Claude cannot tell whether this publishes or sends something in your name. With the \
     extension 0.1.7 or later in this browser it can, and asks only when it has to.";

/// A button's name without case, a "(Public)" or dots at its end.
fn plain(name: &str) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = match name.rfind(" (") {
        Some(at) if name.ends_with(')') => &name[..at],
        _ => &name[..],
    };
    name.trim_end_matches(['.', '…', '!']).trim().to_lowercase()
}

/// Roles a press sets off.
fn pressable(role: &str) -> bool {
    matches!(
        role,
        "button" | "link" | "menuitem" | "menuitemcheckbox" | "menuitemradio" | "option" | "tab"
    )
}

/// Roles that are there to be read: a press on one does nothing by itself.
fn inert(role: &str) -> bool {
    matches!(
        role,
        "heading" | "paragraph" | "article" | "main" | "region" | "dialog" | "list" | "listitem"
    )
}

/// One of the words, with more after it: "Reply to Anna", "Post to all".
fn begins_with_one(name: &str) -> bool {
    let words = WORDS.iter().chain(WHILE_WRITING);
    words
        .filter_map(|w| name.strip_prefix(w))
        .any(|rest| rest.starts_with([' ', ':', ',']))
}

/// What a press on `on` does.
fn press_on(on: &What, page: &Page<'_>) -> Option<&'static str> {
    // A field only gets the focus, unless it is in a button.
    if on.editable && on.within.is_empty() {
        return None;
    }
    let chain: Vec<&What> = std::iter::once(on)
        .chain(&on.within)
        .filter(|w| !w.editable && !inert(&w.role))
        .collect();
    let names: Vec<String> = chain.iter().map(|w| plain(&w.name)).collect();
    if names.iter().any(|n| WORDS.contains(&n.as_str())) {
        return Some(SAYS);
    }
    // Whether anything could go out is known from what is written there.
    if !page.writing() {
        return None;
    }
    let known = page.knows_its_words();
    let could = |(w, name): (&&What, &String)| {
        WHILE_WRITING.contains(&name.as_str())
            || begins_with_one(name)
            || ((pressable(&w.role) || w.press) && (!known || name.is_empty()))
    };
    chain.iter().zip(&names).any(could).then(|| page.unsure())
}

/// A field for speaking, by its name; not one to search in what was said.
fn for_speaking(name: &str) -> bool {
    let name = name.to_lowercase();
    let looks_for = name.contains("search") || name.contains("tìm");
    !looks_for && SPOKEN_IN.iter().any(|w| name.contains(w))
}

/// What *Enter* does in a field of one line: it presses the button of its
/// form, or a page takes it as *Send*.
fn enter_in(field: &What, page: &Page<'_>) -> Option<&'static str> {
    if field.role == "searchbox" {
        return None;
    }
    let button = field.submits.as_deref();
    if let Some(why) = button.and_then(|b| press_on(b, page)) {
        return Some(why);
    }
    for_speaking(&field.name).then_some(SAYS)
}

/// *Enter* or *Space*, with or without others held: they press what has the
/// focus. `Some(true)`: *Enter*.
fn presses(params: &Value) -> Option<bool> {
    let key = params.get("key").and_then(Value::as_str)?;
    // As the extension reads it (`parseKey`): "+" alone, or at the end, is
    // the key itself.
    let last = match key.rsplit('+').next() {
        Some(last) if !last.is_empty() => last,
        _ => "+",
    };
    match last.to_ascii_lowercase().as_str() {
        "enter" | "return" | "\n" | "\r" => Some(true),
        "space" | "spacebar" | " " => Some(false),
        _ => None,
    }
}

/// Whether `action` can say something in the person's name on a social site;
/// why, for the card. `seen`: what the extension tells of the page now;
/// `known`: what the last snapshot said of the element, for an extension that
/// cannot tell (before 0.1.7); `did`: what the session did on the page.
pub fn says(
    action: &str,
    params: &Value,
    seen: Option<&Seen>,
    known: Option<&RefInfo>,
    did: Did,
) -> Option<&'static str> {
    let page = Page { seen, did };
    let on = match seen {
        Some(s) => s.on.clone(),
        None => known.map(What::from),
    };
    let is = |key: &str| params.get(key).and_then(Value::as_bool) == Some(true);
    match action {
        // A drag begins with a press, and one that ends where it began is a
        // click.
        "click" | "dblclick" | "upload" | "drag" => match on {
            Some(on) => press_on(&on, &page),
            None => Some(BLIND),
        },
        "press" => {
            let enter = presses(params)?;
            let Some(seen) = seen else {
                return Some(BLIND);
            };
            match &seen.focus {
                None => None,
                Some(f) if f.editable && f.lines => enter.then_some(SAYS),
                Some(f) if f.editable => enter.then(|| enter_in(f, &page)).flatten(),
                Some(f) => press_on(f, &page),
            }
        }
        "type" => {
            let text = params.get("text").and_then(Value::as_str);
            // An older extension presses Enter for each new line.
            let lines = seen.is_none() && text.is_some_and(|t| t.contains('\n'));
            let sends = is("submit") || lines;
            match on {
                // Real keys go to whatever has the focus.
                Some(on) if is("trusted") && !on.editable => Some(page.unsure()),
                Some(on) if on.editable && !on.lines => {
                    sends.then(|| enter_in(&on, &page)).flatten()
                }
                _ => sends.then_some(SAYS),
            }
        }
        "fill" => is("submit").then_some(SAYS),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOTHING: Did = Did {
        wrote: false,
        gave: false,
    };
    const WROTE: Did = Did {
        wrote: true,
        ..NOTHING
    };

    fn seen(v: Value) -> Seen {
        serde_json::from_value(v).unwrap()
    }

    fn button(name: &str) -> Value {
        json!({ "role": "button", "name": name })
    }

    /// A click on this, on a page in `lang` where this is written.
    fn click(on: Value, lang: &str, text: &str) -> Option<&'static str> {
        let s = seen(json!({ "on": on, "lang": lang, "editors": [{ "text": text }] }));
        says("click", &json!({}), Some(&s), None, NOTHING)
    }

    #[test]
    fn social_sites_by_their_domain() {
        for yes in [
            "facebook.com",
            "business.facebook.com",
            "WWW.X.COM",
            "chat.zalo.me",
        ] {
            assert!(is_social(yes), "{yes}");
        }
        for no in [
            "facebook.com.evil.test",
            "netflix.com",
            "github.com",
            "x.com.vn",
        ] {
            assert!(!is_social(no), "{no}");
        }
    }

    #[test]
    fn a_button_is_known_by_what_it_says() {
        for name in [
            "Publish",
            " Đăng ngay ",
            "Share now (Public)",
            "Send…",
            "公開する",
        ] {
            assert_eq!(click(button(name), "en", ""), Some(SAYS), "{name}");
        }
        for name in [
            "Add photo/video",
            "Published posts",
            "Create post",
            "Cancel",
            "Posts",
        ] {
            assert_eq!(click(button(name), "en", "Hi"), None, "{name}");
        }
        // The word in the button is the button; a heading of that name isn't.
        let word = json!({ "role": "span", "name": "Post", "within": [button("Post")] });
        assert_eq!(click(word, "en", ""), Some(SAYS));
        assert_eq!(
            click(json!({ "role": "heading", "name": "Post" }), "en", ""),
            None
        );
        let field = json!({ "role": "textbox", "name": "Post", "editable": true, "lines": true });
        assert_eq!(click(field, "en", "Hi"), None);
    }

    #[test]
    fn what_nobody_can_tell_asks_only_while_something_is_written() {
        // An icon without a name, a language whose words we may not know.
        for (on, lang) in [
            (button(""), "en"),
            (button("Opublikuj"), "pl"),
            (button("x"), ""),
        ] {
            assert_eq!(click(on.clone(), lang, "Hello"), Some(UNSURE), "{lang}");
            assert_eq!(click(on, lang, " "), None, "{lang}");
        }
        assert_eq!(click(button("Menu"), "en-GB", "Hello"), None);
        assert_eq!(click(button("Menu"), "vi_VN", "Hello"), None);
        // A bare box a page made clickable has no role to go by.
        let icon = json!({ "role": "i", "name": "", "within": [
            { "role": "div", "name": "", "press": true }] });
        assert_eq!(click(icon.clone(), "en", "Hello"), Some(UNSURE));
        assert_eq!(click(icon, "en", ""), None);
        assert_eq!(
            click(json!({ "role": "div", "name": "" }), "en", "Hello"),
            None
        );
    }

    #[test]
    fn a_word_that_opens_a_field_asks_only_once_something_is_written() {
        for (name, lang) in [
            ("Comment", "en"),
            ("Bình luận", "vi"),
            ("Submit", "en"),
            ("Save", "en"),
            ("Reply to Anna's comment", "en"),
            ("Post to all groups", "en"),
            ("Gửi cho Anna", "vi"),
        ] {
            assert_eq!(click(button(name), lang, ""), None, "{name}");
            assert_eq!(click(button(name), lang, "Hello"), Some(UNSURE), "{name}");
        }
        // Another word that only begins the same is another word.
        assert_eq!(click(button("Posts"), "en", "Hello"), None);
        // Nor does a search make a page one that is written on.
        let s = seen(json!({ "on": button("Comment"), "lang": "en",
            "editors": [{ "text": "cats", "one": true }] }));
        assert_eq!(says("click", &json!({}), Some(&s), None, NOTHING), None);
    }

    #[test]
    fn a_picture_alone_or_a_comment_on_one_line_goes_out_too() {
        let gave = Did {
            gave: true,
            ..NOTHING
        };
        let act = |did: Did, name: &str, editors: Value| {
            let s = seen(json!({ "on": button(name), "lang": "en", "editors": editors }));
            says("click", &json!({}), Some(&s), None, did)
        };
        assert_eq!(act(gave, "Reply", json!([])), Some(UNSURE));
        assert_eq!(act(gave, "", json!([])), Some(UNSURE));
        assert_eq!(act(gave, "Menu", json!([])), None);
        assert_eq!(act(NOTHING, "Reply", json!([])), None);
        let line = |name: &str| json!([{ "text": "Nice", "name": name, "one": true }]);
        let comment = act(NOTHING, "Comment", line("Add a comment…"));
        assert_eq!(comment, Some(UNSURE));
        assert_eq!(act(NOTHING, "Comment", line("Search comments")), None);
    }

    #[test]
    fn a_drag_is_judged_by_what_it_presses() {
        let act = |name: &str| {
            let s = seen(json!({ "on": button(name), "lang": "en" }));
            says("drag", &json!({ "toRef": "e2" }), Some(&s), None, NOTHING)
        };
        assert_eq!(act("Publish"), Some(SAYS));
        assert_eq!(act("Card 3"), None);
    }

    #[test]
    fn a_person_reads_first_what_is_being_written() {
        let s = seen(json!({ "editors": [
            { "text": "A title", "name": "Title", "one": true },
            { "text": " ", "name": "Empty" },
            { "text": "Old", "name": "Draft" },
            { "text": "Hi", "name": "Post", "focused": true },
        ] }));
        let names: Vec<&str> = s.written().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Post", "Draft", "Title"]);
    }

    #[test]
    fn enter_sends_a_comment_and_starts_a_search() {
        let press = |key: &str, focus: Value| {
            let s = seen(json!({ "focus": focus, "lang": "en" }));
            says("press", &json!({ "key": key }), Some(&s), None, NOTHING)
        };
        let comment = json!({ "role": "textbox", "editable": true, "lines": true });
        let search = json!({ "role": "combobox", "editable": true });
        for key in ["Enter", "Shift+Enter", "Control+Enter"] {
            assert_eq!(press(key, comment.clone()), Some(SAYS), "{key}");
            assert_eq!(press(key, search.clone()), None, "{key}");
        }
        for key in ["Enter", "Space", " "] {
            assert_eq!(press(key, button("Publish")), Some(SAYS), "{key}");
            assert_eq!(press(key, Value::Null), None, "{key}");
        }
        assert_eq!(press(" ", comment.clone()), None);
        assert_eq!(press("a", comment.clone()), None);
        // As the extension reads a key's name.
        assert_eq!(press("+\n", comment.clone()), Some(SAYS));
        assert_eq!(press("+", comment.clone()), None);
        assert_eq!(press("Shift++", comment), None);
        // In a field of one line it presses the button of its form.
        let field = |name: &str, form: &str| json!({ "role": "textbox", "name": name, "editable": true, "submits": button(form) });
        assert_eq!(press("Enter", field("Title", "Post")), Some(SAYS));
        assert_eq!(press("Enter", field("Group", "Find")), None);
        assert_eq!(press(" ", field("Title", "Post")), None);
        // Or the page takes it as *Send*.
        assert_eq!(press("Enter", field("Write a comment…", "")), Some(SAYS));
        assert_eq!(press("Enter", field("Search messages", "")), None);
    }

    #[test]
    fn a_yes_is_for_the_same_press_with_the_same_text() {
        let at = |on: &str, focus: &str, text: &str| {
            seen(json!({
                "on": button(on), "focus": button(focus), "editors": [{ "text": text }]
            }))
        };
        let read = at("Post", "Post", "Hi");
        assert!(read.same(&at("Post", "Menu", "Hi\n"), "click"));
        assert!(!read.same(&at("Post", "Post", "Hi, all"), "click"));
        assert!(!read.same(&at("Post to all", "Post", "Hi"), "click"));
        // A key goes to what has the focus.
        assert!(!read.same(&at("Post", "Menu", "Hi"), "press"));
    }

    #[test]
    fn typing_sends_only_when_told_to() {
        let on = |lines: bool| json!({ "role": "textbox", "editable": true, "lines": lines });
        let act = |action: &str, params: Value, on: Value| {
            let s = seen(json!({ "on": on, "lang": "en" }));
            says(action, &params, Some(&s), None, NOTHING)
        };
        assert_eq!(act("type", json!({ "text": "a\nb" }), on(true)), None);
        // Real keys on something that is no field go to what has the focus.
        let real = json!({ "text": " ", "trusted": true });
        let heading = json!({ "role": "heading", "name": "News" });
        assert_eq!(act("type", real.clone(), heading), Some(UNSURE));
        assert_eq!(act("type", real, on(true)), None);
        let sent = json!({ "text": "a", "submit": true });
        assert_eq!(act("type", sent.clone(), on(true)), Some(SAYS));
        assert_eq!(act("type", sent, on(false)), None, "a search");
        assert_eq!(
            act("fill", json!({ "submit": true }), Value::Null),
            Some(SAYS)
        );
        assert_eq!(act("fill", json!({}), Value::Null), None);
        assert_eq!(act("upload", json!({}), button("Add photo/video")), None);
        assert_eq!(act("upload", json!({}), button("Publish")), Some(SAYS));
        assert_eq!(act("scroll", json!({}), Value::Null), None);
    }

    #[test]
    fn an_older_extension_is_judged_by_the_last_snapshot() {
        let known = |role: &str, name: &str| RefInfo {
            role: role.into(),
            name: name.into(),
            ..RefInfo::default()
        };
        let act = |action: &str, params: Value, r: Option<&RefInfo>| {
            says(action, &params, None, r, NOTHING)
        };
        assert_eq!(
            act("click", json!({}), Some(&known("button", "Post"))),
            Some(SAYS)
        );
        assert_eq!(
            act("click", json!({}), Some(&known("button", "Menu"))),
            None
        );
        assert_eq!(act("click", json!({ "selector": "#x" }), None), Some(BLIND));
        for key in ["Enter", "Space"] {
            assert_eq!(act("press", json!({ "key": key }), None), Some(BLIND));
        }
        // Once the session wrote something there, nobody can tell a button.
        let wrote = |role: &str| says("click", &json!({}), None, Some(&known(role, "Menu")), WROTE);
        assert_eq!((wrote("button"), wrote("heading")), (Some(BLIND), None));
        let field = known("textbox", "Comment");
        assert_eq!(act("type", json!({ "text": "Hi" }), Some(&field)), None);
        // It presses Enter for a new line.
        assert_eq!(
            act("type", json!({ "text": "Hi\nyou" }), Some(&field)),
            Some(SAYS)
        );
        let search = known("searchbox", "Search");
        let go = json!({ "text": "cats", "submit": true });
        assert_eq!(act("type", go, Some(&search)), None);
    }
}
