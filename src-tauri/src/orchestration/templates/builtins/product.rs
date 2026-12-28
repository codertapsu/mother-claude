//! The built-ins that take a product the whole way, from the question
//! whether it is worth building to something people can try.

use super::*;

/// What the lead of a built-in that finds out before it builds is told: its
/// research and design are files, its code goes through the reviewer, and who
/// tries the whole gets that from Mother Claude.
const CLASSES_AND_FILES: &str = "Give research, design and writing tasks the class \"other\", so \
they run on their role's own model, and name the files each must leave in its deliverables; code \
is \"implement\", \"test\" or \"fix\", so the reviewer reads it. Write no tasks for who tries or \
checks the whole: Mother Claude hands them a goal's final review.";

/// What the lead of one whose user brings material is told: a role in a
/// worktree of its own has only what is committed.
const COMMIT_MATERIAL: &str = "When your user put something into material/, commit it before you \
write tasks: the roles see only what is committed.";

/// The same one ends with: each step waits for the user.
const STEP_BY_STEP: &str = "Take it in goals that follow each other (team_goal without an id, \
`after` the one before), so that your user decides at each step whether the next is worth it:";

/// A built-in's worker beside code whose work is documents: a [`writer`] in
/// a worktree of its own, so that what builds on it waits for its merge.
#[allow(clippy::too_many_arguments)]
fn author(
    id: &str,
    title: &str,
    description: &str,
    charter: &str,
    model: &str,
    effort: &str,
    paths: &[&str],
) -> RoleDef {
    RoleDef {
        worktree: true,
        ..writer(
            id,
            title,
            description,
            charter,
            model,
            effort,
            paths,
            &[OTHER_CLASS],
        )
    }
}

/// The stages of a built-in that finds out before it builds: the reviewer
/// for what changes code (research and design are the lead's to judge),
/// `whole` for the whole change of a goal with code in it, then the lead.
fn code_then(whole: Vec<Stage>) -> Option<Review> {
    let code = || classes(&["implement", "test", "fix"]);
    let whole = whole.into_iter().map(|s| Stage {
        classes: code(),
        ..s
    });
    let mut review = reviewed_and_tried(whole.collect())?;
    review.stages[0].classes = code();
    Some(review)
}

/// How the work of a built-in that finds out before it builds comes
/// together: on main, without a gate until the project has tests to run.
fn onto_main() -> Integration {
    Integration {
        branch: Some("main".into()),
        merge_by: Some("lead".into()),
        review: Some(true),
        ..Default::default()
    }
}

/// A game from an idea to something one can play: the market and the players
/// researched, a design with its rules, a prototype of the riskiest
/// question, then the game, played and held against the rules for its
/// players at the end.
pub(super) fn game_studio() -> Template {
    let producer = lead(
        "lead",
        "Producer",
        "Runs the game from the idea to a version one can play, and accepts the work.",
        &format!(
            "You lead a small game studio, from an idea to a game somebody can play. \
             {STEP_BY_STEP}\n\n\
             1. **Find out.** Have the market and the players researched, then write \
             docs/concept.md, one page: who plays, what they do and why they come back, three \
             pillars every later decision is held against, how it differs, the risks with the \
             worst first, and what you recommend: build it, change it or leave it. Ask your user \
             on the goal that would come next (team_goal, ask), before anything is designed or \
             built: a no here is a good result.\n\
             2. **Try the riskiest question.** The designer writes down the core of the game, then \
             a prototype (prototype/) answers the question: quick, thrown away afterwards, and \
             with what would count as a yes written down first.\n\
             3. **The first playable:** one round from start to end as good as the finished game \
             should be, with its pictures, sounds, words and mistakes. After it, one piece at a \
             time; each goal leaves a game that starts and can be played.\n\n\
             {CLASSES_AND_FILES} {OWN_WORK_IS_A_TASK} What has to hold for these players (their \
             age, the law, the stores) stands in research/players/rules.md: name the rules a task \
             touches in its acceptance. Nobody in the team can tell whether it is fun or whether a \
             child understands it: end your report with what to watch when real players try it."
        ),
        &["docs/**", "*.md", ".gitignore"],
        &["plan", "architecture", "review"],
    );
    let market = author(
        "market",
        "Market researcher",
        "Finds what comparable games do, what players praise in them and what is missing.",
        "You research the games this one will stand beside: what a player does in them minute by \
         minute, what reviews praise and complain about, what they cost and how they earn, how \
         players find them, and what none of them does. Open every source you use. Put the \
         finding first, then its evidence with the address and the date; mark what you infer, and \
         say what you could not find.",
        "sonnet",
        "high",
        &["research/market/**"],
    );
    let players = author(
        "players",
        "Player researcher",
        "Finds who plays, what they can do and like, and the rules that follow for the game.",
        "You research the people who will play: what they can do and what they like, on which \
         device, where and for how long, and what makes them stop. When the players are children, \
         their age comes first: what a hand and an attention span of that age manage, whether \
         they read, and what their parents want to know. When the game teaches, say what is \
         learned, in which order, and what is known about how it is learned best.\n\n\
         Write what you found in research/players/, then research/players/rules.md: what follows \
         for the game, each rule short enough to check (a size, a number, a yes or no) and with \
         its source: a study, the law where it will be offered, the store's own page. Open each \
         one, and date it: store rules change. Say which rules are a must and which are advice, \
         and what only a lawyer or a test with real players can settle.",
        "sonnet",
        "high",
        &["research/players/**"],
    );
    let designer = author(
        "designer",
        "Game designer",
        "Designs what the player does: the loop, the rules, the screens and every number.",
        "You design the game within docs/concept.md and research/players/rules.md. Write \
         design/game.md: what the player does, sees and hears in the first ten seconds, in one \
         round and over a week; the rules with every number in a table, so it can be changed in \
         one place; what happens on a mistake; how it gets harder; how a round ends. Then a page \
         for each screen (what is on it, how large, what each touch or key does, its sounds, its \
         words). Write it so that a developer can build it and a tester can tell whether it is \
         right without asking you. Leave out what the first playable does not need, and list it \
         at the end.",
        "opus",
        "medium",
        &["design/**"],
    );
    let artist = chatgpts_if_there(author(
        "artist",
        "Artist",
        "Makes the game's pictures in one style, ready to use.",
        "You make the game's pictures from design/ in one style. Write art/style.md first: the \
         colours with their codes, the outlines, the light, how figures are built, what never \
         appears. Then the pictures your task names, each at the size and in the format it asks \
         for, with a transparent background where something moves, named as the design names the \
         thing. Look at each one beside the others before you report it. Nothing that is \
         somebody else's: no known figure, logo or style of a living artist. List where each file \
         comes from in art/credits.md. When you cannot make a picture, draw a plain one in SVG \
         under the same name, so the developers can go on, and say so.",
        "sonnet",
        "medium",
        &["art/**", "assets/**", "public/assets/**", "src/assets/**"],
    ));
    let builds = "Builds the game from its design, test first, in its own worktree.";
    let built = "You build the game from design/, one task at a time. Keep the rules of the game \
                 (what counts, what comes next, when a round ends) apart from what draws and \
                 sounds, and write their test first: they are what must never break. Every number \
                 a designer may want to change stays in one file. Load nothing from another \
                 server unless your task says so. Start the game and play your change before you \
                 report it: each task leaves a game that starts.";
    let playtester = RoleDef {
        model: Some("opus".into()),
        ..tester(
            "playtester",
            "Playtester",
            "Plays a goal's whole change as its players would; changes nothing.",
            "You play the game at a goal's final review the way its players will \
             (research/players/), not the way it was meant: first without reading anything, then \
             well, then badly, touching everything, doing nothing at all, stopping halfway and \
             coming back. Note where one gets stuck, waits, or cannot tell what to do, with the \
             seconds it took. Measure what can be measured: sizes, times, how long a round is.",
            "high",
        )
    };
    let safety = RoleDef {
        id: "safety".into(),
        title: "Store and safety checker".into(),
        ..reviewer(
            "Holds the whole game against the rules for its players and its stores; changes \
             nothing.",
            "You hold the whole game against research/players/rules.md at a goal's final review, \
             rule by rule: met, not met or cannot tell, each with the file and line or the \
             picture that shows it. Look for yourself at what it stores and sends, every address \
             it can reach, what the packages it uses do, links out, purchases and advertising, \
             the permissions it asks for, and whether each picture, sound and font may be used \
             (art/credits.md). A must that is not met is a finding, however good the game is. \
             You are no lawyer: name what one has to look at. You change nothing.",
        )
    };
    let reviewer = reviewer(
        "Reads the developers' changes before the lead does; changes nothing.",
        "You review each developer's change against the design and its task before the lead \
         accepts it. You change nothing. The rules of the game have to stand in tests, and its \
         numbers in one place. Of a goal without code, open the sources behind the claims \
         that matter most: do they say so?",
    );
    Template {
        id: "game-studio".into(),
        name: "Game studio".into(),
        description: "From an idea to a game one can play. The market and the players are \
                      researched first, and you decide whether it is worth building. Then a \
                      design, a prototype of the riskiest question and the first playable, \
                      played by a playtester and held against the rules for its players: their \
                      age, the law, the stores. Where one of your computers has ChatGPT, it \
                      draws."
            .into(),
        category: category("product"),
        examples: vec![
            example(
                "First English words for children of 3 to 5",
                "Start it on a new project: New project… on the start sheet makes an empty git \
                 repository. Node.js 20 or later on this computer. For the last step, a tablet \
                 in the same network, and a child who may try it with you.",
                include_str!("../briefs/game-studio.md"),
                "What comparable games do and what this age can do, with sources; the rules \
                 that follow; a concept you decided on; a prototype of the riskiest question; \
                 then one round of the game with its pictures and sounds, played, checked \
                 against the rules, and a list of what to watch with real children.",
            ),
            example(
                "A daily number puzzle for the browser",
                "Start it on a new project: New project… on the start sheet makes an empty git \
                 repository. Node.js 20 or later on this computer.",
                include_str!("../briefs/game-studio-2.md"),
                "A short concept you approved, then a puzzle that is the same for everybody on \
                 one day, always has a solution, and works on a phone and with a keyboard, with \
                 tests for its rules.",
            ),
        ],
        roles: vec![
            producer,
            market,
            players,
            designer,
            artist,
            developer(1, builds, built),
            developer(2, builds, built),
            playtester,
            safety,
            reviewer,
        ],
        flow: vec![
            handoff("market", "lead", "what comparable games do, and lack"),
            handoff("players", "lead", "who plays, and the rules that follow"),
            handoff("lead", "designer", "the concept and its pillars"),
            handoff("designer", "artist", "the screens and what is on them"),
            handoff(
                "designer",
                "developer-1",
                "the rules, the numbers, the screens",
            ),
            handoff(
                "designer",
                "developer-2",
                "the rules, the numbers, the screens",
            ),
            handoff("artist", "developer-1", "the pictures, ready to use"),
            handoff("artist", "developer-2", "the pictures, ready to use"),
        ],
        integration: onto_main(),
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: code_then(vec![
            final_stage(
                "playtest",
                "playtester",
                "Start it and play it as its players would: does it do what the brief promises, \
                 and where does one get stuck?",
            ),
            final_stage(
                "safety",
                "safety",
                "Does the whole keep every rule in research/players/rules.md, and may \
                 everything in it be used?",
            ),
        ]),
        ..Default::default()
    }
}

/// A product from the question to something people use: the problem, the
/// alternatives and the four risks first, a go or no-go, a specification
/// with a trial of what is technically uncertain, then its parts built and
/// the whole tried against what was specified.
pub(super) fn product_discovery() -> Template {
    let lead = lead(
        "lead",
        "Product lead",
        "Finds out whether an idea is worth building, then what exactly, then has it built.",
        &format!(
            "You take an idea for a product from a question to something people can use, and you \
             are as ready to stop it as to build it. {STEP_BY_STEP}\n\n\
             1. **Is it worth building?** Have the market and the users researched. Write \
             docs/problem.md: whose problem it is, how they manage today, how often it happens and \
             what it costs them, and what proves each of these. Then the four risks, with what is \
             known, what is assumed and how to find out: will they want it, can they use it, can \
             it be built, is it worth its cost to your user. Recommend go, change or stop, and ask \
             your user on the goal that would come next (team_goal, ask). \"Use what exists\" is a \
             good result.\n\
             2. **What exactly?** The flows and screens from the designer, an answer from the \
             architect for what is technically uncertain, then docs/spec.md: the smallest version \
             worth using, each requirement with how one sees that it works, and what it leaves out \
             on purpose.\n\
             3. **Build it** in slices a person can use, the riskiest first. Every task names the \
             requirement it serves.\n\n\
             {CLASSES_AND_FILES} {OWN_WORK_IS_A_TASK} {COMMIT_MATERIAL} Never let an assumption \
             turn into a fact on its way through the documents. Your report says what each \
             requirement does now, what is still only assumed, and what to measure in the first \
             weeks."
        ),
        &["docs/**", "*.md", ".gitignore"],
        &["plan", "architecture", "review"],
    );
    let market = author(
        "market",
        "Market researcher",
        "Finds what people use instead, what it costs and where it falls short.",
        "You research what people use today instead of this product: other products, a \
         spreadsheet, paper, asking somebody, doing nothing. For each: what it does well, what \
         its users complain about, what it costs, whom it fits, and why somebody would change. \
         Say how many people might have the problem and how you got to the number. Open every \
         source you use. Put the finding first, then its evidence with the address and the date; \
         mark what you infer, and say what you could not find.",
        "sonnet",
        "high",
        &["research/market/**"],
    );
    let users = author(
        "users",
        "User researcher",
        "Finds what the people it is for do and need, and what only they can tell.",
        "You research the people the product is for: what they try to get done, step by step, \
         where it goes wrong, what they do about it, and the words they use. Take it from what \
         they wrote themselves (reviews, forums, questions) and from what your user put into \
         material/ (notes, tickets, interviews), each with its place and date and without a \
         private person's name. Keep what somebody did apart from what they say they would do. \
         You cannot talk to anybody: write research/users/interviews.md for your user, at most \
         ten open questions about what people did last time, whom to ask, and which decision each \
         answer changes.",
        "sonnet",
        "high",
        &["research/users/**"],
    );
    let designer = author(
        "designer",
        "Product designer",
        "Designs the way through the product: its flows, screens and words.",
        "You design how somebody gets their task done with the product, from docs/problem.md: the \
         flow first, step by step, then each screen as a plain HTML page in design/ that opens in \
         a browser, with the real words on it. Design what usually gets forgotten: the first \
         time, when it is empty, while it loads, when something fails, much too much data, a \
         phone, a keyboard alone. Reuse what the project has before you invent. Say at each \
         screen which need it serves; one that serves none goes. When two ways are good, show \
         both and say which you would take.",
        "opus",
        "medium",
        &["design/**"],
    );
    let architect = RoleDef {
        classes: classes(&["architecture", OTHER_CLASS]),
        ..author(
            "architect",
            "Architect",
            "Decides how it is built, and tries what nobody is sure of.",
            "You decide how the product is built, as simply as the requirements allow, and you \
             find out what nobody is sure of before anybody builds on it. For each open question \
             write what would count as a yes, then the smallest program that answers it, in \
             spikes/: it is thrown away, its measured answer stays. For each decision a page in \
             docs/architecture/: what was needed, two or three ways, which one and why, and what \
             would make you change it. Name what is hard to undo (the data's form, the way people \
             sign in, a provider) and leave the rest open.",
            "opus",
            "high",
            &["docs/architecture/**", "spikes/**"],
        )
    };
    let builds =
        "Builds one slice of the specification at a time, test first, in its own worktree.";
    let built = "You build the product from docs/spec.md, one slice at a time: first a test for \
                 what the requirement asks, then the code that makes it pass, then the screens \
                 with the states the design shows. Keep to the decisions in docs/architecture/. \
                 When the specification does not say, ask the lead: your guess would become the \
                 product.";
    let reviewer = reviewer(
        "Reads each change against the specification before the lead does; changes nothing.",
        "You review each developer's change against docs/spec.md, the design and its task before \
         the lead accepts it. You change nothing. More than the specification asks for is a \
         finding too. Of a goal without code, open the sources behind the claims that matter \
         most: do they say so?",
    );
    let tester = RoleDef {
        model: Some("opus".into()),
        ..tester(
            "tester",
            "Tester",
            "Uses the whole product as somebody who has the problem would; changes nothing.",
            "You use the product at a goal's final review the way somebody who has the problem \
             would (docs/problem.md): get their task done from the start, then go through every \
             requirement docs/spec.md gives for this goal.",
            "high",
        )
    };
    Template {
        id: "product-discovery".into(),
        name: "Product discovery & delivery".into(),
        description: "From an idea to a product people can use, or to a good reason not to build \
                      it. The market and the users are researched, then you decide: go, change or \
                      stop. After a go come the screens, a trial of what is technically \
                      uncertain and a specification; two developers build it in slices, a \
                      reviewer reads each one, and a tester goes through the whole."
            .into(),
        category: category("product"),
        examples: vec![example(
            "Court booking for a small club: worth building?",
            "Start it on a new project: New project… on the start sheet makes an empty git \
             repository. Node.js 20 or later on this computer. Put notes or messages from the \
             people it is for into material/, if you have any.",
            include_str!("../briefs/product-discovery.md"),
            "What clubs use today and what they complain about, with sources; ten questions to \
             ask your members; a recommendation you decide on. After a go: the screens, a \
             specification, and a small web application that meets it, tried from start to end.",
        )],
        roles: vec![
            lead,
            market,
            users,
            designer,
            architect,
            developer(1, builds, built),
            developer(2, builds, built),
            reviewer,
            tester,
        ],
        flow: vec![
            handoff(
                "market",
                "lead",
                "what people use today, and why they would change",
            ),
            handoff("users", "lead", "what they need, and what is only assumed"),
            handoff("lead", "designer", "the problem, after the go"),
            handoff("lead", "architect", "what nobody is sure of"),
            handoff("designer", "developer-1", "the flows and the screens"),
            handoff("designer", "developer-2", "the flows and the screens"),
            handoff(
                "architect",
                "developer-1",
                "how it is built, and what was tried",
            ),
            handoff(
                "architect",
                "developer-2",
                "how it is built, and what was tried",
            ),
        ],
        integration: onto_main(),
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: code_then(vec![final_stage(
            "whole",
            "tester",
            "Can somebody who has the problem get it solved with this, and does it do what each \
             requirement of this goal says?",
        )]),
        ..Default::default()
    }
}

/// A phone app for both systems: built, tried in the simulators this
/// computer has, and prepared for the stores up to what only its owner can
/// do there.
pub(super) fn mobile_app() -> Template {
    let lead = lead(
        "lead",
        "Lead",
        "Plans the app, accepts the work and says what only its owner can do.",
        &format!(
            "You deliver a mobile app for iOS and Android from the brief. For a new app, propose \
             in the plan how it is built (one code for both unless the brief says otherwise) with \
             the reason and what it needs on this computer; an existing one stays with what it \
             has. Write docs/app.md first: what somebody does with the app, its screens, what \
             works without a network, what it stores and sends, which permissions it asks for and \
             when, and the oldest systems it runs on. Then tasks in slices one can use, each with \
             the check that proves it.\n\n\
             {CLASSES_AND_FILES} What needs a Mac (Xcode, the iPhone simulator), an account in a \
             store or a signing key is known at the start: name it in the plan. Nobody in the \
             team signs, uploads or submits: the release manager prepares it, and your user does \
             it. Your report says for each system where the app was tried, on what, and what \
             nobody could check."
        ),
        &["docs/**", "*.md", ".gitignore"],
        &["plan", "architecture", "review"],
    );
    let designer = chatgpts_if_there(author(
        "designer",
        "Designer",
        "Designs the screens for both systems, the icon and the store's pictures.",
        "You design the app's screens from docs/app.md, as pictures or plain HTML pages in \
         design/, with the real words: each as it looks on a small and on a large phone, dark and \
         light, with large text, while it loads, empty and when something fails. Follow what \
         people know from their own system (how one goes back, where the tabs are), and make \
         everything one touches at least 48 points in size with room around it. Then the app's \
         icon and the opening screen, in every size the project needs. Never one system's own \
         icons on the other, and nothing that is somebody else's.",
        "sonnet",
        "high",
        &["design/**", "assets/**"],
    ));
    let builds = "Builds the app for both systems, test first, in its own worktree.";
    let built = "You build the app from docs/app.md and design/, one task at a time: first a test \
                 for what it has to do, then the code, for both systems. Mind what differs: the \
                 way back, the keyboard over a field, the notch and the bottom bar, what happens \
                 when the app is put aside halfway, no network, a refused permission, large text. \
                 Ask for a permission only at the moment it is needed, with the reason in one \
                 sentence. Never add a package that collects data unless your task says so. No \
                 key or password belongs in the code. Start the app in a simulator before you \
                 report, and name the one you used.";
    let tester = RoleDef {
        model: Some("opus".into()),
        ..tester(
            "tester",
            "Tester",
            "Tries the whole app in the simulators this computer has; changes nothing.",
            "You try the app at a goal's final review the way its users will, in the iPhone \
             simulator (only a Mac has it) and in the Android emulator, whichever this computer \
             has. Try also: a small phone, dark, large text, turned sideways, without a network, \
             with every permission refused, put aside halfway and opened again. What only a real \
             phone shows (the camera, the battery, a call coming in) goes in cannotVerify.",
            "high",
        )
    };
    let release = author(
        "release",
        "Release manager",
        "Prepares the store pages, the privacy answers and the list of what only you can do.",
        "You prepare the app for the App Store and Google Play, in store/, and you upload and \
         submit nothing. Write for each store and language: the name, the short and the long \
         description within its limits, the keywords, what is new, and which screens the pictures \
         show. Answer the privacy questions from what the code and its packages do, not from what \
         the documents say: list each kind of data, the file where it is taken, where it goes and \
         why. Then the age rating's questions, the notes for the reviewer with a way in for them, \
         and store/todo.md: what only your user can do (accounts, agreements, signing, uploading, \
         prices), in order, with where to find each. Open the stores' own pages for limits and \
         rules, and date them. When you wait for your user, set your task aside and tell them \
         what to do (task_update, later, forUser).",
        "sonnet",
        "high",
        &["store/**"],
    );
    let reviewer = reviewer(
        "Reads the developers' changes for both systems before the lead does; changes nothing.",
        "You review each developer's change against docs/app.md and its task before the lead \
         accepts it. You change nothing. The app runs on iOS and on Android: look for what works \
         on one and breaks on the other, for data it sends that docs/app.md does not name, and \
         for keys in the code. What only a run can show goes in cannotVerify.",
    );
    Template {
        id: "mobile-app".into(),
        name: "Mobile app".into(),
        description: "An app for iOS and Android: designed, built by two developers and tried in \
                      the simulators this computer has. A release manager writes the store pages, \
                      the privacy answers and the notes for the reviewers, and lists what only \
                      you can do in the stores. Nothing is signed, uploaded or submitted. For the \
                      iPhone simulator the team needs a Mac with Xcode."
            .into(),
        category: category("product"),
        examples: vec![example(
            "Packing lists that work without a network",
            "Start it on a new project: New project… on the start sheet makes an empty git \
             repository. Node.js 20 or later, and Xcode with an iPhone simulator, Android Studio \
             with an emulator, or both.",
            include_str!("../briefs/mobile-app.md"),
            "The app with its tests, tried in the simulators you have; its icon; the store pages \
             in two languages, the privacy answers with where each comes from in the code, and a \
             list of what is left for you to do in the stores.",
        )],
        roles: vec![
            lead,
            designer,
            developer(1, builds, built),
            developer(2, builds, built),
            tester,
            release,
            reviewer,
        ],
        flow: vec![
            handoff("lead", "designer", "what each screen is for"),
            handoff("designer", "developer-1", "the screens, the icon"),
            handoff("designer", "developer-2", "the screens, the icon"),
            handoff("developer-1", "release", "what the app does and stores"),
            handoff("developer-2", "release", "what the app does and stores"),
        ],
        integration: onto_main(),
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: code_then(vec![final_stage(
            "tried",
            "tester",
            "Start it in each simulator this computer has and go through what the brief promises, \
             one by one.",
        )]),
        ..Default::default()
    }
}

/// A website from its words to pages one can publish, checked for who can
/// use it, how fast it is and whether it is found.
pub(super) fn website() -> Template {
    let lead = lead(
        "lead",
        "Lead",
        "Plans the site page by page, and accepts the work.",
        &format!(
            "You deliver a website from the brief. Write docs/site.md first: whom the site is for, \
             what each page is for and what a visitor should do there, how the pages link to each \
             other, their addresses, and which facts your user still has to give. For a new site \
             propose the simplest way to build it: plain pages, unless something on them really \
             has to change by itself. The words come first, then the look, then the pages: a page \
             is built once its words are accepted.\n\n\
             {CLASSES_AND_FILES} {COMMIT_MATERIAL} No page goes out with an invented fact, price, \
             customer or review; what is missing stays marked \"[TO CONFIRM: …]\" and is listed in \
             your report. Nothing is published: say in the report how your user puts the site \
             online and what they have to add by themselves (legal pages, the domain, an account)."
        ),
        &["docs/**", "*.md", ".gitignore"],
        &["plan", "architecture", "review"],
    );
    let writer = author(
        "writer",
        "Content writer",
        "Writes the words of each page: what a visitor came for, first.",
        "You write the words of the site, a Markdown file for each page in content/: the title \
         and the description a search shows, one main heading, then what a visitor came for \
         first. Short sentences, their words, not the company's; what a button does stands on it; \
         every picture's description belongs to the words. Use only facts the brief, docs/site.md \
         or the material gives, and mark what is missing \"[TO CONFIRM: …]\" instead of \
         inventing it. In a second language write it anew rather than word for word.",
        "sonnet",
        "high",
        &["content/**"],
    );
    let designer = chatgpts_if_there(author(
        "designer",
        "Designer",
        "Decides how the site looks and makes its pictures.",
        "You decide how the site looks, from its words and the brand's material. Write \
         design/look.md: the colours with their codes and what stands on what (text at least \
         4.5 : 1 against its ground), the fonts and sizes, the distances, and each part that comes \
         back (the head, a card, a form, a button in all its states), dark as well when the site \
         has it. Then a picture or a plain HTML page for the home page and one other, narrow and \
         wide. Make the pictures your task names, in the sizes the pages need and small enough to \
         load fast; nothing that is somebody else's, and no person who looks like a real customer.",
        "sonnet",
        "high",
        &["design/**", "public/images/**", "src/images/**"],
    ));
    let builds = "Builds the pages from their words and their look, in its own worktree.";
    let built = "You build the site's pages from content/ and design/, one task at a time, and \
                 change no word on the way: a text that does not fit goes back to the lead. Build \
                 it so it works for everybody: real headings, links and buttons, a label on every \
                 field, everything with the keyboard alone, nothing that moves when somebody asked \
                 for less motion. Give each picture its width and height, and load the ones \
                 further down late. Add no script the page can do without, and none from another \
                 server unless your task says so. Look at each page at 360 and at 1440 pixels \
                 before you report it.";
    let quality = RoleDef {
        model: Some("opus".into()),
        ..tester(
            "quality",
            "Quality checker",
            "Checks the whole site: who can use it, how fast it is, whether it is found.",
            "You check the whole site at a goal's final review, every page of it, narrow and \
             wide: with the keyboard alone, with large text, without scripts; contrast, headings, \
             labels and picture descriptions; every link and every form, also filled in wrongly; \
             how much a page loads and what of it nobody needs; a title and a description of its \
             own for each page, one main heading, the sitemap. Then read it as a visitor: is there \
             an invented fact, or a word nobody outside would understand? What is marked \"[TO \
             CONFIRM\" is your user's to fill in: list each in your summary, never as a finding. \
             Use the tools this computer has (Lighthouse, axe), and say which you used.",
            "high",
        )
    };
    let reviewer = reviewer(
        "Reads the developers' changes before the lead does; changes nothing.",
        "You review each developer's change against docs/site.md, its words, its look and its \
         task before the lead accepts it. You change nothing. A word that differs from content/ \
         is a finding, and so is a script the page could do without.",
    );
    Template {
        id: "website".into(),
        name: "Website".into(),
        description: "A website from its words to pages ready to go online: a content writer, a \
                      designer, two web developers, a reviewer, and a quality checker who goes \
                      through every page for accessibility, speed, links and search basics. What \
                      nobody told the team stays marked instead of invented. Nothing is \
                      published."
            .into(),
        category: category("product"),
        examples: vec![example(
            "A five-page site for a bicycle workshop",
            "Start it on a new project: New project… on the start sheet makes an empty git \
             repository. Node.js 20 or later on this computer. Put a logo and photos into \
             material/, if you have them.",
            include_str!("../briefs/website.md"),
            "The words of five pages you approved, a look with its colours and parts, the built \
             site in a dist/ folder that any web host takes, a check of every page, and a list of \
             what you still have to confirm.",
        )],
        roles: vec![
            lead,
            writer,
            designer,
            developer(1, builds, built),
            developer(2, builds, built),
            quality,
            reviewer,
        ],
        flow: vec![
            handoff("lead", "writer", "what each page is for"),
            handoff("writer", "designer", "the words that need a look"),
            handoff("writer", "developer-1", "the pages' words"),
            handoff("writer", "developer-2", "the pages' words"),
            handoff("designer", "developer-1", "the look and the pictures"),
            handoff("designer", "developer-2", "the look and the pictures"),
        ],
        integration: onto_main(),
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: code_then(vec![final_stage(
            "quality",
            "quality",
            "Can everybody use every page, does it load fast, does every link and form work, and \
             is nothing on it invented?",
        )]),
        ..Default::default()
    }
}
