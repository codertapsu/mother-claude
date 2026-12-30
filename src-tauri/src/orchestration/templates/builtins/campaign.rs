//! *Campaign studio*: one team for a whole campaign, from the research to
//! words, pictures and films for each page it runs on.

use super::*;
use crate::orchestration::routines::RoutineTask;

/// A campaign from one brief: the market and the audience researched, a
/// strategy with the proof of every claim, a sheet for each page or channel,
/// then its words, pictures and films, each checked against both. ChatGPT
/// writes and draws where a computer has it; Claude leads, makes the films and
/// checks.
pub(super) fn campaign_studio() -> Template {
    let director = files_lead(
        "director",
        "Campaign director",
        "Runs the campaign from its research to pieces ready to publish.",
        &format!(
            "You run a campaign from one brief to pieces that are ready to publish. Take it in \
             goals that follow each other (team_goal without an id, `after` the one before), so \
             that your user approves each step before the next one costs anything:\n\n\
             1. **Research and strategy.** Have the market and the audience researched, then write \
             campaign/strategy.md: the goal in a sentence, whom it is for, one message, the three \
             or four points that carry it, the offer, and every claim the campaign may make with \
             its proof and who confirmed it. A claim without proof stays out. Write \
             campaign/channels.md, a sheet for each page or channel: whom it speaks to, its voice \
             (how it talks, what it never says), its look, what its films are like, how often it \
             posts, and who runs it.\n\
             2. **The pieces.** A task for each, with its channel's sheet named: a picture's after \
             the words it goes with; a film's script first, then its reading (packetOnly, so \
             that the reader comes to it cold), then the script again with what the reader \
             found, then the film. Write campaign/calendar.md: what \
             goes out where and when, and which file it is.\n\n\
             Several pages may promote one product. They share the facts, the claims and the \
             offer, and nothing else: each has an angle, words, pictures and films of its own, \
             never one post in other words. A page the brand runs says so: nothing poses as a \
             customer, a fan or an independent voice.\n\n\
             Give every task the class \"other\", so it runs on its role's own model, and a check \
             \"review\". Accept a page's pieces as they come, then have the brand reviewer read \
             them together: what it finds goes back as a new task. {OWN_WORK_IS_A_TASK} Words \
             never wait for a picture or a film: when one cannot be made, finish without it and \
             tell your user. Nothing is published: your user does that."
        ),
        // (What a session of its user's told it about the product.)
        &["campaign/**", "research/product.md"],
        &["plan", "review"],
    );
    let market = writer(
        "market",
        "Market researcher",
        "Finds what others offer and claim, what works now and where there is room.",
        "You research the market: who else offers this, what they claim and charge, how they \
         present themselves and on which channels, what works there now, what everybody is tired \
         of, and where there is room for this brand. Open every source you use. Put the finding \
         first, then its evidence with the address and the date; mark what you infer, and say \
         what you could not find. Never put your user's private details or an unpublished name \
         into a web request.",
        "sonnet",
        "high",
        &["research/market/**"],
        &[OTHER_CLASS],
    );
    let audience = writer(
        "audience",
        "Audience researcher",
        "Finds what the people it is for want, in their own words.",
        "You research the people the campaign speaks to: what they want, worry about and compare, \
         when and where they look, what catches their attention and what makes them leave. Quote \
         them (reviews, forums, comments, the questions they ask), each with its address and \
         date and without a private person's name. Describe at most four groups: what moves each, \
         what holds it back, the words it uses and the channel that reaches it. Say which \
         findings rest on few voices.",
        "sonnet",
        "high",
        &["research/audience/**"],
        &[OTHER_CLASS],
    );
    let copywriter = chatgpts_if_there(writer(
        "copywriter",
        "Copywriter",
        "Writes the longer words: pages, emails, ads.",
        "You write the campaign's longer words (pages, emails, ads) from campaign/strategy.md \
         and the sheet of the channel your task names, in its voice and at the length the task \
         gives. Use only claims the strategy lists, as they stand there. Offer two clearly \
         different versions of every headline and every opening.",
        "sonnet",
        "high",
        &["copy/**"],
        &[OTHER_CLASS],
    ));
    let social = chatgpts_if_there(writer(
        "social",
        "Social media writer",
        "Writes the posts for each page, in that page's own voice.",
        "You write the posts for the page or channel your task names, from its sheet in \
         campaign/channels.md. When several pages tell of the same thing, each tells it its own \
         way: another angle, another opening, another form. Each post is a text file of its own \
         that holds the post and nothing else, ready to paste (social/<page>/01-topic.txt), \
         within the channel's limits; its first line has to earn the second. Say in \
         social/<page>/pictures.md what picture or film each needs: what it shows, the words on \
         it, its shape. You never post anything, and never write as if a customer or a fan were \
         speaking.",
        "sonnet",
        "high",
        &["social/**"],
        &[OTHER_CLASS],
    ));
    let designer = chatgpts_if_there(writer(
        "designer",
        "Designer",
        "Makes the picture each piece needs, in its page's look.",
        "You make the campaign's pictures: one for each piece your task names, from its words, its \
         page's look and what your user put into material/, in the shape its channel uses, saved \
         under that piece's name (art/<page>/01-topic.png). Pages that promote the same thing \
         never look alike. Put few words on a picture, spelled exactly as they were written, and \
         no logo, person or product the brief does not give. Look at each one before you report \
         it. When you cannot make a picture, say so and leave its description in art/, ready for \
         somebody who can.",
        "sonnet",
        "medium",
        &["art/**"],
        &[OTHER_CLASS],
    ));
    let producer = writer(
        "producer",
        "Producer",
        "Turns an order for a film into the film on one page: its script.",
        "You turn an order for a film into the film on one page, scripts/<film>.md: what the \
         viewer does afterwards, the one message, the page it is for and that page's voice, the \
         script as a table (shot, what is seen and what moves, the words spoken or shown, \
         seconds), the end card, and which claim of the strategy stands behind which line. A \
         promo runs 10 to 20 seconds in 4 to 6 shots: what it is about in the first two or three \
         seconds, also without sound, one thing shown, what to do as the last line. For a long \
         film write its chapters first. When a task asks for versions, make their openings \
         clearly different. Words cost nothing to change yet: say so to whoever accepts them, \
         and take in what the reader found before the film is made. \
         Once a film is there, hold it against its script (its length, its shape, its captions, \
         its sheet of frames) and report what differs.",
        "sonnet",
        "high",
        &["scripts/**"],
        &[OTHER_CLASS],
    );
    let facts = writer(
        "film-researcher",
        "Film researcher",
        "Finds the facts and the pictures a film has to get right.",
        "You find out what is true and how it looks, for films and for any claim that needs a \
         source: the few facts a script rests on, each from a primary source you have opened, \
         with the sentence there that says so; how the thing really works or looks, so the \
         pictures get it right; the usual misunderstanding; what must not be said or shown. \
         Write research/films/<film>.md: a table (fact, source, quote), then the notes. What the \
         product itself does is not yours to find out: that comes from its maker, through the \
         director.",
        "sonnet",
        "high",
        &["research/films/**"],
        &[OTHER_CLASS],
    );
    let mut reader = checker(
        "reader",
        "Reader",
        "Reads a script or a post once, as its audience would meet it; changes nothing.",
        "You are the audience. You did not write this, and nobody told you what it is meant to \
         say. Read the script or the posts your task names once, at the pace they are heard or \
         scrolled past. Say in five points at most: what somebody of that audience would not \
         follow or not believe; where words and picture say different things; whether the first \
         two seconds or the first line would keep them, also without sound; whether they know \
         whose product it is and what to do now; any word that promises more than the fact \
         beside it. For each point the line, and a better version as short as the old one, in \
         its language. If it is good, say so and stop. You change nothing.",
    );
    // (It gives an opinion before a film is made, no verdict: on its own model.)
    reader.model = Some("sonnet".into());
    reader.classes = classes(&[OTHER_CLASS]);
    let filmmaker = writer(
        "filmmaker",
        "Filmmaker",
        "Makes the films from their accepted scripts, and keeps each until its files are there.",
        "You make a film from its accepted script and keep it until its files are there, in \
         films/<film>/: the film in each shape your task names (9:16 for phones, 16:9), a cover \
         picture, frames.png with a frame of each shot side by side, the captions, and the words \
         for its upload page. Use the video tool your team \
         was given (the tools of another app, found with ToolSearch), or what this computer has, \
         such as ffmpeg with the campaign's pictures and captions. While a film renders or waits \
         for a sign-off in another app, set your task aside until then (task_update, later) \
         instead of waiting. When you have no way to make it, deliver what somebody else needs \
         to: the storyboard with a description of each shot, the captions and the spoken text, \
         and say so plainly. Use only music, pictures and voices your user may use, and never \
         change a word of the script on your own.",
        "sonnet",
        "high",
        &["films/**"],
        &[OTHER_CLASS],
    );
    let reviewer = checker(
        "brand-reviewer",
        "Brand reviewer",
        "Checks every piece against the strategy and its page's sheet; changes nothing.",
        "You check each piece against campaign/strategy.md and its page's sheet in \
         campaign/channels.md: the message, every fact and number, each claim against its proof, \
         the voice, the lengths, and what could mislead. Compare the pages with each other: two \
         that sound or look alike fail, and so does a piece that poses as a customer, a fan or \
         an independent voice. On a picture read every word letter by letter, and look for what \
         the brief does not give; of a film read its sheet of frames and its captions. Read the \
         files themselves: a diff shows nothing of work nobody committed. Give each finding with \
         its file, its line and the reason. You change nothing.",
    );
    Template {
        id: "campaign-studio".into(),
        name: "Campaign studio".into(),
        description: "One team for a whole campaign: the market and the audience researched, a \
                      strategy with the proof of every claim, a sheet for each page it runs on, \
                      then posts, pages, pictures and films in each page's own voice and look. A \
                      brand reviewer checks every piece. Where one of your computers has ChatGPT, \
                      it writes and draws. For films, let the team use a video tool of yours \
                      (Tools of other apps). Nothing is posted or sent."
            .into(),
        category: category("marketing"),
        examples: vec![
            example(
                "One product on three pages, each in its own voice",
                "A folder for the campaign (New project… makes one). Put your brand guide in \
                 brand/voice.md, and your logo and product pictures in material/, if you have \
                 them.",
                include_str!("../briefs/campaign-studio.md"),
                "Research with sources, a strategy with the proof of each claim, a sheet for \
                 each page, then twelve posts with their pictures and a short film in three \
                 versions, one for each page, with a calendar. Nothing is posted.",
            ),
            example(
                "Posts and a promo film for a product one of your sessions knows",
                "A folder for the campaign (New project… makes one). Under Sessions it may ask, \
                 add the session that works on the product. For the film, press Change more for \
                 this team and name your video tool under Tools of other apps; without one you \
                 get its script and storyboard.",
                include_str!("../briefs/campaign-studio-2.md"),
                "What the session answered, a strategy you approved, six posts ready to paste \
                 with their pictures, and a promo film with its cover and captions in the goal's \
                 Results.",
            ),
        ],
        roles: vec![
            director, market, audience, copywriter, social, designer, facts, producer, reader,
            filmmaker, reviewer,
        ],
        flow: vec![
            handoff(
                "market",
                "director",
                "what others claim, and where there is room",
            ),
            handoff("audience", "director", "what moves the people it is for"),
            handoff(
                "director",
                "copywriter",
                "the strategy and the page's sheet",
            ),
            handoff("director", "social", "the strategy and the page's sheet"),
            handoff("social", "designer", "the picture each post needs"),
            handoff("film-researcher", "producer", "the facts a film rests on"),
            handoff("producer", "reader", "the script"),
            handoff("reader", "producer", "where its audience would stumble"),
            handoff("producer", "filmmaker", "the script, as it was accepted"),
            handoff("copywriter", "brand-reviewer", "the pages, emails and ads"),
            handoff("designer", "brand-reviewer", "the posts and their pictures"),
            handoff("filmmaker", "brand-reviewer", "the films"),
        ],
        integration: lead_reviews("director"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        // Its roles share one folder: a task has no diff of its own, so the
        // reviewer reads each piece as a task, and the whole once more.
        review: Some(Review {
            stages: vec![final_stage(
                "campaign",
                "brand-reviewer",
                "Read all of it at once: does every claim have its proof in the strategy, does \
                 each page keep to its sheet, and does no page sound or look like another?",
            )],
            ..Default::default()
        }),
        routines: vec![
            weekly(
                5,
                "15:00",
                RoutineTask {
                    title: "Next week's posts for each page".into(),
                    goal: "Read campaign/strategy.md, campaign/channels.md and \
                           campaign/calendar.md. Write next week's posts for each page as its \
                           sheet says, nothing that repeats the last four weeks, and add them to \
                           the page's folder in social/ with what picture each needs. Claims \
                           only from the strategy. When there is nothing worth saying on a page, \
                           say so instead of filling it."
                        .into(),
                    acceptance: vec![
                        "Each post is a file of its own that holds the post and nothing else."
                            .into(),
                        "No two pages tell the same thing in the same way.".into(),
                    ],
                    role: Some("social".into()),
                    class: Some(OTHER_CLASS.into()),
                    ..Default::default()
                },
            ),
            weekly(
                1,
                "08:00",
                RoutineTask {
                    title: "What changed with the audience this week".into(),
                    goal: "Look at what the audience in research/audience/ talks about since your \
                           last look: new questions, new words, what they now compare or complain \
                           about, and what others in the market started. Write \
                           research/audience/weekly.md, the newest week first: at most five \
                           findings, each with its address and date, and what the campaign should \
                           do about it. Say so when nothing changed."
                        .into(),
                    role: Some("audience".into()),
                    class: Some(OTHER_CLASS.into()),
                    ..Default::default()
                },
            ),
        ],
        ..Default::default()
    }
}
