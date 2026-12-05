# Design prototypes

Three structurally different layouts were built on the real renderer and the real focus and motion modules, each with blur, glass, spring focus, glow in a colour sampled from the artwork, a one time shine, parallax inside the focused card, a slow backdrop drift and eased backdrop crossfades. Source: `crates/tv-app/src/proto.rs`. Regenerate with `cargo run --release -p tv-app --bin protos out/proto`, which also writes the 1920x1080 and 3840x2160 stills and the APNG frame sequences (fixed 60 Hz time step) for a focus move and a backdrop crossfade.

Stills at 1080 and contact sheets are in `docs/prototypes`. The 4K stills and the APNGs are large and are attached to the issue instead.

## A: hero on top, rows below (Google TV layout)

Hero title, meta line, two lines of overview and Play and More info on a blurred backdrop, a frosted tab bar, rows of cards below with the focused card scaling up with a ring, soft growing shadow and a glow.

- Legibility at 3 m: strong. The title is 88 px, row titles 34 px, card captions 26 px. Text sits on a left side scrim.
- Focus clarity: very good. The ring, scale and glow read instantly. Buttons use the same treatment so the language is one.
- Density: highest of the three. Three rows are reachable and part of the second shows under the first, which hints at more.
- Long titles and missing artwork: titles end in an ellipsis on one line under a card, the hero wraps to two. A card with no artwork gets a seeded gradient and an initial. Both hold up.
- Cost: the largest scene (about 136 quads, 40 text runs) but still one blurred snapshot per frame.

## B: full screen backdrop, one dock of cards (Apple TV like)

The backdrop is the whole screen with the title large over it, and one glass dock at the bottom holds a single row.

- Legibility: the best title of the three at 104 px, with the most empty space.
- Focus clarity: good, the dock is calm. Because the dock is the only thing to move through, there is nothing to learn.
- Density: lowest. Eleven items are one scroll away, but nothing else is visible, so browsing a library is slow. Rows by genre do not fit.
- Long titles and missing artwork: long titles are cut in the dock caption and the hero wraps to two lines, which is fine. Missing artwork looks the same as in A.

## C: left rail, grid, detail panel (Plex like)

A glass rail on the left, a poster grid in the middle and a detail panel on the right that follows focus.

- Legibility: the weakest. Captions drop to 26 px in 168 px wide cards and long titles are cut hard ("Winter Kitc...").
- Focus clarity: good, though a scaled card overlaps the next row's caption.
- Density: high for a library, and the detail panel gives the most information per screen. It also spends a third of the width on the panel, so posters shrink.
- Long titles and missing artwork: the worst of the three, because the card is narrow. The placeholder works.

## Pick: A

A is the layout people expect from a TV home screen, it reads best from 3 m, it holds the most rows, and it gives the hero a large backdrop to show the blur and the crossfade, which is where the premium feel comes from. B is a good idea for a later single purpose screen such as the details view. C is the right shape for the Movies and Shows library pages, and its panel is reused there. The pick can be vetoed on the issue.

Rendering numbers from software Vulkan on a desktop CPU (llvmpipe) are not Pi numbers: 1080p frames took 4 to 8 ms CPU and 7 to 35 ms GPU wait, 4K 27 to 55 ms GPU wait, for scenes with an 8 pass blur.
