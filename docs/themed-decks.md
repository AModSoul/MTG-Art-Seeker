# Themed decks

How the app finds art for a **themed deck**: a Commander deck where every card is reskinned as
something from a game, a show or a book, and each needs art of its own. Sol Ring becomes the
Triforce; Command Tower becomes Hyrule Castle.

The app already finds Magic's own art. Here the art isn't Magic's: it's official art of the theme,
or fan art by a real person. Finding it is slow because it's done a card at a time, on five or six
sites, with the results kept in browser tabs and a spreadsheet. The app holds the list, makes the
search for each card, saves what the user picks, and keeps who made it and where it's from.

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

Out of scope: making or editing the card (that's Card Anvil's), and matching ideas to cards. Sites
that forbid automated searches are only browsed by hand, in the finder window.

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
  "theme": {
    "name": "The Legend of Zelda",
    "search": "zelda",
    "leaveOut": "chibi, cosplay",
    "wikis": "zelda.fandom.com, zeldawiki.wiki"
  },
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
- `idea` is `decided`, `undecided`, or `keepOriginal` for a card that keeps Magic's art. In a
  spreadsheet with no column for it, a card with a nickname counts as decided.
- `theme.search` is the word added to each search. A wish that has it already (`Princess Zelda`)
  is left alone.
- `theme.leaveOut` is what no picture may be called or tagged, and `theme.wikis` where its official
  art is. Both are lists separated by commas, and can be changed in the board's search options.
- `theme.shape` is the only shape of picture to look for: `wide`, `square` or `tall`. Without it, any.
  A card's own `shape` comes before it, and can be `any` too.
- Fields the app doesn't know are ignored, so later ones can be added without a new version.

## The board

A wish list becomes a **board**: a row for each face that needs art. A row has its printing, its
wishes and the picture picked for it. Each printing is looked up in the card data first, then on
Scryfall, like any other. A name neither knows is kept on the board and marked, so one typo doesn't
lose a row: the user types the right one there. A card with more than one picture then gets its
other rows at the end of the board, as a row is known by its place and none may move; it's shown
beside the first. If Scryfall can't be asked, no board is made: every name would look like a typo.

A deck takes days to fill, so a board is kept: one JSON file each in the `themed` folder beside the
settings. It's saved after every change.

### On the screen

One card is open at a time, in three parts:

- **The cards**, on the left: all of them, those still to find or those picked. They're in the deck's
  order or sorted by either name or by what's left to do, in one list or in groups by what each shows,
  which is what its first wish with a kind says. A card with pictures to choose from shows the first,
  dimmed, until one is picked. A deck opens on the first card that needs art.
- **The preview**, in the middle: the card's pick, or else the first picture found. The rest are an
  arrow, or an arrow key, away. The picked art's artist is typed here.
- **The pictures**, on the right: what to look for, and what was found, two to four side by side, as
  they fit. The pick is among them, and first if it was saved from a site or found before.

The line between the last two can be dragged. Where it is, the order and the grouping are kept in the
window's own storage (`useThemedLayout`), not with the deck.

### Looking on a site

Each card can open the **finder window** on a search for its wish. The core builds the address
(`themed::search`), as it does for a larger copy:

| Site          | How it's searched                                                                                                                                                                       |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Google Images | The wish and theme, with its SafeSearch on. Can be limited to pages from before July 2022                                                                                               |
| ArtStation    | Artwork search. By hand only: its terms don't allow automated searching                                                                                                                 |
| DeviantArt    | Its search. Many recent results are generated                                                                                                                                           |
| Pixiv         | Its tag search, all-ages only. Needs a login for most of it. By hand only                                                                                                               |
| Danbooru      | Its all-ages site, `safebooru.donmai.us`, by the wish's tag and the theme's. A visitor gets two tags, so generated art can't be left out as well; it was 66 of 43,517 pictures of Zelda |
| Wallhaven     | Its search, all-ages only. Large images; the artist is often missing                                                                                                                    |

These are with Safe Search on; see [Safe Search](#safe-search).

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
page of search results isn't kept as the picture's page: the preview says its page isn't known, and the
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

How a picture is judged, by how much each can be trusted:

1. **The site's own label or tag.** Danbooru tags it (`ai-generated`, `ai-assisted`), and those are
   dropped, as is any picture whose title or post says so. DeviantArt and Pixiv label it on the
   page, which a search doesn't see.
2. **The date it was first posted.** Before July 2022, almost nothing was generated. Some addresses
   hold the date: Pixiv's image paths, and the ids in X's.
   A search shows DeviantArt's older pictures first.
3. **What the user sees.** The board says when a picture was posted, and that many of DeviantArt's
   newer ones are generated, rather than that a picture is fine.

A detector would only ever be a hint to look again: they're wrong too often to hide a real
person's work. None is planned.

## Searching for the user

The app asks the sites that allow it, and shows small pictures to choose from beside the card:
**Search for all** looks for every row that needs art, and **Search** for one, in the words typed
there. `themed::find` does it. Only the one in the preview is downloaded whole, as it's looked at. The one that's chosen is saved as any pick is, with the artist and page the site gave.

**Find more** adds what a row's search didn't show: each site's next six, then those on its next page,
and then the web's, with a key. The first time, each site is asked again; after that, only once
fewer than six are left of what it gave. A site with nothing of use on three pages in a row has no
more. Bluesky gives no second page to a visitor, so its newest posts stand in
for one.

A picture has one of three shapes, by its width over its height:

| Shape  | Width over height | Fits                               |
| ------ | ----------------- | ---------------------------------- |
| Wide   | 1.17 to 2.05      | A normal card's art box (1.37)     |
| Square | 0.85 to 1.17      |                                    |
| Tall   | 0.49 to 0.85      | A full-art card, with bleed (0.74) |

Anything longer would lose over a third of itself on a card, and has none. Where a site doesn't give a
picture's size, its small picture's is used. There are two ways to choose by shape:

- **Before a search**, in the deck's search options (`theme.shape`), or under a card's words for that
  card alone (`shape`): any other shape is left out, and
  doesn't take the place of one that fits. Danbooru and Wallhaven are asked for only that shape,
  except for square ones on Wallhaven, which has no word for them.
- **After it**, in the menu above the pictures: only that shape is shown of what was found, for every
  card, and it says how many fit. The pick is shown whatever its shape.

| Site          | What's asked                                                                                                             | What it says of a picture                                   |
| ------------- | ------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------- |
| Wikis         | The files that show the wish, artwork first. Any that runs MediaWiki; Fandom's, by the theme's name, if none is given    | Its size. Marked **Official**, if it's filed as artwork     |
| Danbooru      | The wish's and the theme's tags; with too few, what the artist called it. Its all-ages site                              | Its artist, their page, its size, and whether it's official |
| Wallhaven     | The words, at least 1000 × 700, all-ages. It takes no generated art                                                      | Its size, and sometimes the artist's page                   |
| Bluesky       | The words and `fanart`, only with Safe Search off. Posts that don't name the wish are left out                           | The poster, the post and its size                           |
| Safebooru.org | The wish's tag, liked most first. The theme's tag is looked for in what comes back                                       | The artist's page and its size                              |
| DeviantArt    | The words, through its public feed: about 1,000 pixels, so the page is worth a look. Only for rows the others can't fill | Its artist and page                                         |
| The web       | Brave's image search, with the user's own key, only for a row nothing usable was found for                               | The page it's on                                            |

### Safe Search

It's on until the user turns it off, which they're warned about and have to confirm. It's one of the
app's settings (`allowNsfw`), not the deck's, so a wish list can't turn it off.

| Site          | On                                                                                                                | Off                                                                    |
| ------------- | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Danbooru      | Its all-ages site, rated general, without swimsuits or underwear                                                  | All of Danbooru                                                        |
| Safebooru.org | The same, by its own ratings                                                                                      | All of it                                                              |
| Wallhaven     | Safe for work                                                                                                     | Its "sketchy" too. The rest needs a key, or signing in on its own site |
| DeviantArt    | What it rates as not for adults only                                                                              | Anything it doesn't blur                                               |
| Bluesky       | Not asked: only a poster, or a moderator after the fact, says what isn't safe                                     | Asked. Posts whose author hides them from visitors are left out        |
| The web       | Brave's strict filter                                                                                             | No filter                                                              |
| Wikis         | As they are                                                                                                       | The same                                                               |
| By hand       | Google's SafeSearch, Pixiv's all-ages search, Danbooru's all-ages site, and what Wallhaven rates as safe for work | No filter. ArtStation and DeviantArt always go by the user's account   |

- **It goes by what each site says.** The app doesn't look at the pictures, so one that's rated
  wrongly gets through.
- **What's labelled as sexualising the young is left out of every search the app makes**, on or off,
  and so is a picture whose tags or words speak of a child, unless it's rated for everyone
  (`themed::young`). So with it off, a wish such as Kid Icarus can find less on Bluesky and the web.
  Wallhaven doesn't say what's in a picture, so its search is asked to leave those out, and is only
  asked for what's safe for work if the wish itself speaks of a child.
- **Turning it back on** stops the searches still going without it, and removes what they and others
  found (`find::kept`). What was picked stays.

ArtStation and Pixiv are by hand only, and Reddit is skipped, since access to it is closing.

- **Slowly.** Each site is asked at most once every 1.4 seconds, all at the same time as each other
  (`Http::search`). A 100-card deck takes about four minutes, and rows fill as it goes.
- **A site that refuses is left alone** for the rest of the search, and the user is told which and
  why. DeviantArt refused after about 25 searches in a trial, which is why it's asked last.
- **Up to three names** are tried for a row, its wishes first, until six pictures print at 300 DPI.
- **What kind of thing it is** changes the search. Under the words, the user says whether they're a
  character, a creature, an item, a place or an event, if the list didn't. Most pictures tagged with
  an item have someone holding it, so for an item or a place Danbooru and Safebooru.org are asked
  first for those tagged `no_humans`.
- **The same picture is shown once**: by its checksum or its looks. The largest copy is kept, with
  whoever any of them credits.
- **Wikis.** Some disallow their API to crawlers in `robots.txt`. This isn't one: it asks for one
  subject at a time when the user says to, and stops if it's refused.
- **Nothing found is kept** after the app closes, only what's picked. Brave's terms ask for that.

On a trial of 20 varied cards from a real themed deck, an earlier version without wikis or Bluesky
found a picture good enough for 13. Characters and famous items did well; places, small items and
events did badly, so the finder window still matters.

## Build order

**1. The board, searched by hand** (`feat/themed-decks`)

- [x] `core`: read a wish list, build a board and keep it on disk, build each site's search, save a pick
- [x] `desktop`: the board, and the finder window saving to it
- [x] Send a board to Card Anvil, and write its credits list
- [x] Correct a card's name on the board

**2. Search for the user**

- [x] Danbooru, Wallhaven, Safebooru.org and DeviantArt for every row, to choose from small pictures
- [x] The same picture on two sites shown once; words to leave out
- [x] Say on the board what kind of thing a wish is; see a picture large before choosing it
- [x] Look for, or show, only wide, square or tall pictures; find more than the first few

**3. More places**

- [x] Bluesky, and a theme's official art from any wiki
- [x] Safe Search, on unless the user turns it off

**4. The hard cards**

- [x] A web image search, with the user's own key, for rows nothing was found for

Not planned until asked for: reading `.xlsx` directly (a paste does the same), several pictures for
one card's copies (six Forests with six pictures), and suggesting ideas for cards that have none.

## Open questions

- Whether **Themed decks** in the header, which shows the boards in place of the downloader, is the
  right way in. A fifth tab doesn't fit the left panel's 400 pixels, and a board needs the whole
  window's width.
- Whether Card Anvil's inbox should take an artist to credit and a nickname.
