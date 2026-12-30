# Themed decks

The plan for finding art for a **themed deck**: a Commander deck where every card is reskinned as
something from a game, a show or a book, and each needs art of its own. Sol Ring becomes the
Triforce; Command Tower becomes Hyrule Castle.

The app already finds Magic's own art. Here the art isn't Magic's: it's official art of the theme,
or fan art by a real person. Finding it is slow because it's done a card at a time, on five or six
sites, with the results kept in browser tabs and a spreadsheet. The app should hold the list, open
the right search for each card, save what the user picks, and keep who made it and where it's from.

**Status:** see [Build order](#build-order).

## What it does and doesn't do

- The user brings a **wish list**: the deck, and what each card should show. The app never invents
  the theme's ideas.
- It searches for the **subject** (a character, an item, a place), where the rest of the app
  searches for a card's artist.
- The user chooses every image. Nothing is saved because a search ranked it first.
- **No generated art.** Search with it left out where a site allows, warn about what looks likely,
  and never call an image generated on a detector's word alone. See [Generated art](#generated-art).
- Every saved image keeps its **artist, page and address**, so a credits list can be written for
  the deck. This is for a person's own proxies: the app gives no licence to use the art, and it
  says so.

Out of scope: making or editing the card (that's Card Anvil's), matching ideas to cards, and
sites that forbid automated searches, which the user browses by hand in the finder window.

## The wish list

Three ways in, all read by the core (`crates/core/src/themed/wishlist.rs`):

1. **A spreadsheet**, exported as CSV or TSV, or copied from Google Sheets or Excel and pasted (a
   paste is TSV). The header row is found by its words, so title rows above the table and extra
   columns beside it do no harm.
2. **JSON**, which a chatbot or another program can write.
3. **A plain card list**, as everywhere else in the app. The wishes are then typed in on the board.

### Spreadsheet columns

Only the card's name is required. A header is matched by the words in it, in any case. Where two
match, the one that can't mean something else wins: `Reskin Name` over `Reskin`, `Game` over
`Game Plan`.

| Column      | Header has                                    | Example                         |
| ----------- | --------------------------------------------- | ------------------------------- |
| Card name   | `card name`, or is `card` or `name`           | `Sol Ring`                      |
| Quantity    | `qty`, `quantity`, `count`                    | `1`                             |
| Set, number | is `set` or `set code`; is `collector number` | `TRC`, `499`                    |
| Nickname    | `nickname`, `reskin…`, `flavor name`          | `The Triforce`                  |
| Kind        | is `kind`                                     | `item`                          |
| From        | `game`, `lore`, `episode`, `book`             | `Ocarina of Time`               |
| Idea        | `flavor status`, or is `idea` or `status`     | `Locked`, `Draft`, `Needs Idea` |
| Notes       | `art concept`, `art notes`, `art idea`        | `Gold, on black`                |
| Link        | `art source`, `art link`, or is `link`        | `https://…`                     |
| Artist      | `artist`                                      | `Jane Doe`                      |

A nickname is read as the things to look for: `Morpha / Gyorg` is two wishes, `Sage of Light (Rauru)`
is another two, and `Ganondorf, King of Evil` looks for `Ganondorf`. A double-faced card whose nickname also has `//`
gives each face its own.

A file can be UTF-8, UTF-16 or, for Excel's plain CSV, in the encoding of the computer's language.

### JSON

```json
{
  "schemaVersion": 1,
  "title": "Hyrule",
  "theme": { "name": "The Legend of Zelda", "search": "zelda" },
  "cards": [
    {
      "name": "Sol Ring",
      "set": "trc",
      "collectorNumber": "499",
      "quantity": 1,
      "nickname": "The Triforce",
      "from": "Ocarina of Time",
      "idea": "decided",
      "wishes": [{ "name": "Triforce", "kind": "item", "aliases": ["Golden Power"] }],
      "notes": "Gold, on black"
    },
    { "name": "Command Tower", "wishes": ["Hyrule Castle"] }
  ]
}
```

- Only a card's `name` is required. The file may also be the list of cards alone.
- `wishes` are in order of preference. Each is a name, or an object with `name`, `kind`
  (`character`, `creature`, `item`, `location`, `event`) and `aliases`, other names for the same thing.
- Without `wishes`, they're read from `nickname`, as a spreadsheet's are.
- `idea` is `decided`, `undecided`, or `keepOriginal` for a card that keeps Magic's art.
- `theme.search` is the word added to each search. A wish that has it already (`Princess Zelda`)
  is left alone.
- Fields the app doesn't know are ignored, so later ones can be added without a new version.

## The board

A wish list becomes a **board**: a row for each face that needs art. A row has its printing, its
wishes and the picture picked for it. Each printing is looked up in the card data first, then on
Scryfall, like any other. A name neither knows is kept on the board and marked, so one typo doesn't
lose a row. If Scryfall can't be asked, no board is made: every name would look like a typo.

A deck takes days to fill, so a board is kept: one JSON file each in the `themed` folder beside the
settings. It's saved after every change.

### Looking for a card's art

Each row opens the **finder window** on a search for its wish. The core builds the address
(`themed::search`), as it does for a larger copy:

| Site          | How it's searched                                                                                                                                                                       |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Google Images | The wish and theme. Can be limited to pages from before July 2022                                                                                                                       |
| ArtStation    | Artwork search. By hand only: its terms don't allow automated searching                                                                                                                 |
| DeviantArt    | Its search. Many recent results are generated                                                                                                                                           |
| Pixiv         | Its tag search. Needs a login for most of it. By hand only                                                                                                                              |
| Danbooru      | Its all-ages site, `safebooru.donmai.us`, by the wish's tag and the theme's. A visitor gets two tags, so generated art can't be left out as well; it was 66 of 43,517 pictures of Zelda |
| Wallhaven     | Its search, all-ages only. Large images; the artist is often missing                                                                                                                    |

Saving works as it does now: save an image in the window, or choose **Find the art on this page**.

### Saving a pick

A themed pick is **not checked against the card's art**, since it's meant to be different. This is
the one exception to "art from anywhere else goes through `verify`", and it's kept apart so it can't
leak into ordinary runs:

- It's saved by `themed::save`, never `manual::import`.
- It's **never written to the history**. A later ordinary run of the same card must not get it.
- It goes in a `themed` folder, even with source folders off, so a run can't replace it. It never
  takes the place of a file the board didn't save.

What is checked: that it's a JPEG, PNG or WebP; and its size, against a normal card's art box at
1200 DPI (2512 × 1839 pixels, from Card Anvil's M15 frame). After cropping to fill the box:

| Prints at      | Shown as                                     |
| -------------- | -------------------------------------------- |
| 600 DPI and up | Good                                         |
| 300 to 600 DPI | Usable                                       |
| Under 300 DPI  | Small: look for a larger copy, or enlarge it |

The artist is read from the page's address where that names them (DeviantArt, a subdomain of
ArtStation, X, Bluesky), and the user can always change it. The file is then renamed to match. A
page of search results isn't kept as the picture's page: the row says its page isn't known, and the
credits give the image's own address.

A row set to keep Magic's own art after a picture was picked keeps the pick in case the user changes
their mind, but it isn't shown, counted, credited or sent.

### Sending it on

- **Card Anvil** gets the board's picks through its inbox, as it gets a run's art. The artist is
  sent today, but "for show only": the card still credits the printing's own artist, and there's
  no field for a nickname. Both need a change to Card Anvil's inbox format first. Until then the
  user types them in. We don't invent fields here: the format is Card Anvil's.
- **A credits list**: each card, its nickname, the artist and the page, as text to keep or share.

## Generated art

In order of how much each can be trusted:

1. **The site's own label or tag.** Danbooru tags it (`ai-generated`, `ai-assisted`); drop
   those from an automatic search. DeviantArt and Pixiv label it on the page.
2. **The date it was first posted.** Before July 2022, almost nothing was generated. Some addresses
   hold the date: Pixiv's image paths, and the ids in X's.
3. **What the user sees.** The board says what isn't known, rather than that an image is fine.

A detector would only ever be a hint to look again: they're wrong too often to hide a real
person's work. None is planned.

## Searching for the user

Later, the app asks the sites that allow it and shows small pictures for every row at once, so the
user picks from a page instead of opening a search per card.

On a trial of 20 varied cards from a real themed deck, searching Danbooru, Safebooru.org and
Wallhaven found a picture good enough for 10. Adding DeviantArt's feed made it 13. The 20 took 39
seconds. Characters and famous items did well; places, small items and events did badly. So the
automatic search will never cover a whole deck, and the finder window comes first.

| Site              | Terms, as read in December 2026                                                                                     |
| ----------------- | ------------------------------------------------------------------------------------------------------------------- |
| Danbooru          | Has an API and help pages for it; `robots.txt` discourages crawlers. Two tags a search. Slowly, and stop if refused |
| Safebooru.org     | Its terms allow the API if it isn't hammered. Gives no artist                                                       |
| Wallhaven         | API, 45 requests a minute. Artist often missing                                                                     |
| DeviantArt        | Public feed, images about 900 pixels: enough to choose from, then open the page for the full one                    |
| ArtStation, Pixiv | By hand only                                                                                                        |
| Reddit            | Skipped: access is closing                                                                                          |

Each gets a limiter of its own in `http::Http`, like every other site.

## Build order

**1. The board, searched by hand** (`feat/themed-decks`)

- [x] `core`: read a wish list from a spreadsheet, JSON or a card list
- [x] `core`: build a board, a row for each face, and keep it on disk
- [x] `core`: build each site's search
- [x] `core`: save a pick, with its artist, page and size
- [x] `desktop`: commands, and the finder window saving to a board
- [x] `desktop`: the board
- [x] Send a board to Card Anvil, and write its credits list
- [ ] Correct a card's name on the board; today the list is corrected and the deck started again
- [ ] Try it in the real app: the finder window saving to a board, and Card Anvil taking one
- [ ] README and screenshots (the header has a new button)

**2. Search for the user:** Danbooru, Wallhaven, Safebooru.org and DeviantArt for every row; choose
from small pictures; the same picture on two sites shown once; words to leave out.

**3. More places:** Bluesky; a theme's official art from its wiki, where the wiki agrees.

**4. The hard cards:** a web image search, with the user's own key, for rows nothing was found for.

Not planned until asked for: reading `.xlsx` directly (a paste does the same), several pictures for
one card's copies (six Forests with six pictures), and suggesting ideas for cards that have none.

## Open questions

- Whether **Themed decks** in the header, which shows the boards in place of the downloader, is the
  right way in. A fifth tab doesn't fit the left panel's 400 pixels, and a board needs the whole
  window's width.
- Whether Card Anvil's inbox should take an artist to credit and a nickname.
