# data

Data the app reads at run time, kept up to date by a scheduled workflow. Nothing here is built
from `trunk`, and the two branches are never merged.

## `secret-lair.json`

Where each Secret Lair drop's product shot is on Wizards' Secret Lair store's image server, so the
app can show a drop by its cards without reading its page at the store. Each drop is keyed by
MTGJSON's name for its deck's file:

```json
{
  "meta": { "date": "2026-12-01", "mtgjson": "5.3.0+20261130" },
  "data": {
    "RiseOfThePolygons_SLD": {
      "secretLairId": "1256026",
      "image": "https://cdn-prod.scalefast.com/public/assets/…/e024….png",
      "checked": "2026-12-01"
    }
  }
}
```

- `image` is `null` when the drop's page named no picture; it's read again a week later.
- `checked` is when its page was last read.
- `meta.date` is when the drops last changed.

`.github/workflows/secret-lair.yml` on `trunk` brings it up to date daily, with
`cargo run -p mtg-art-core --example secret_lair_list -- secret-lair.json`, reading only the
pages of drops it doesn't have yet. See `crates/core/src/secret_lair.rs`.
