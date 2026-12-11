Translate our app's interface from English into Vietnamese and Japanese.

The source is locales/en.json in this folder: a flat JSON object of about 400 keys, each with its text. Placeholders look like {name} and {count}; some texts contain <b>…</b>; plurals are separate keys ending in _one and _other.

1. The glossary first (glossary/terms.md): every product term in the texts (workspace, project, member, invoice, …) with its translation in each language, and a note where it stays in English. Ask me about the terms you are unsure of.
2. The style: Vietnamese polite but not stiff, addressing the user as "bạn"; Japanese in the です/ます form, with full-width punctuation. Dates and numbers stay placeholders.
3. locales/vi.json and locales/ja.json with exactly the keys of en.json, in the same order, every placeholder and tag kept as it is. Japanese has no plural: give _one and _other the same text.
4. Buttons and menu items (the keys that start with button. and menu.) are at most 20% longer than the English.

One task per language for the translator, Japanese after Vietnamese is accepted, so that what the glossary learned carries over. The language reviewer checks each file before you accept it.

Ask me to approve the plan and the glossary. Close the goal with a report of the keys left in English, and why.
