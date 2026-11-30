# Swipe-typing word lists

`en.txt` and `de.txt` are derived from the Android Open Source Project's LatinIME
dictionaries (`en_US_wordlist.combined.gz`, `de_wordlist.combined.gz`):

    Copyright (c) 2008, The Android Open Source Project
    Licensed under the Apache License, Version 2.0 (see LICENSE-Apache-2.0.txt)

Changes: entries marked "not a word" or offensive, and words with digits or symbols, are
left out; shortcut spellings ("ill" -> "I'll") are added as words; a few darts words
(Darts, Autodarts, Checkout, Leg, ...; `DOMAIN` in `build.py`) are added or made more frequent. Rebuild with
`tools/osk-dict/build.py`.

Format: `word<TAB>frequency[<TAB>o]`, most frequent first. The frequency is AOSP's 0–255
log scale; `o` marks words AOSP calls possibly offensive.

## Word pairs (`en-ctx.txt`, `de-ctx.txt`)

Counts of which word follows which (and which words start a sentence), so a swipe after
"the" prefers "world" over "word". Counted from the English and German sentences of
[Tatoeba](https://tatoeba.org):

    Tatoeba sentences, https://tatoeba.org
    Licensed under Creative Commons Attribution 2.0 France (CC BY 2.0 FR),
    https://creativecommons.org/licenses/by/2.0/fr/

Changes: only the counts are kept (no sentences), for the words of `en.txt` / `de.txt`,
pairs seen at least 3 times. Rebuild with `tools/osk-dict/context.py`.

Format: `#<TAB>tokens<TAB>sentences`, then `word<TAB>count[<TAB>Form<TAB>lower]` lines,
then `>word<TAB>next count<TAB>next count...` lines (`<s>`: the start of a sentence).
`Form` is how the word is mostly written inside a sentence when that is not lower case
(at least 60 % of the time: German nouns the AOSP list has in lower case, abend → Abend;
names), `lower` the per cent of the time it is written in lower case all the same (the
typing aids give the capital back to a word typed small only when that is near 0).
Used for swipe typing, the typing aids' suggestions and predictions (`typing.js`).
