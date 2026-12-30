# Secret Technique font preview from PC game data

On PC data 1.12.0.3, the built-in package `15` asset `B5EE23E4BC924036` decoded as the 404 × 564 BC7 Symphony of Tides card face. Built-in package `19` supplied its current English title sprite, `Image_608660137` in atlas `0B4DA7A85D27E87A`.

At a matched capital height of about 25 px, the current Barlow sprite is 276 px wide and the Ace Heading Bold draft at render size 34 is 400 px wide. The draft reaches the card trim at native texture scale. The comparison was an offline composite. A live check would need to cover the zoomed preview and the in-match hand separately.

Barlow Medium at render size 35.5 measures 25 px in capital height and gives Symphony of Tides a 336 × 36 px sprite. The four-way preview includes the original Chinese card face, `潮汐的交响`, as a separate reference.

`sub.ttf` identifies itself as HYQiHei 60S. At render size 33.5, its capital height is 25 px and the Symphony of Tides sprite measures 376 × 36 px.

Barlow Condensed Bold at the current render size of 36 matches ExtraBold's 25.25 px capital height and gives Symphony of Tides a 268 × 36 px sprite. The preview used the [Google Fonts copy](https://github.com/google/fonts/blob/main/ofl/barlowcondensed/BarlowCondensed-Bold.ttf).

The offline comparison decoded all 32 named PC card faces from the built-in package `15` via `hand_titles.json`. All 32 English overlays fit within the 404 px texture at render size 36. The widest is Paranormal Detection Mod at 396 px for the sprite box and 392 px for its visible outline. The preview reused the existing two-line breaks and restored the background under the baked Chinese lettering. No package was patched or checked in game.

The revised comparison follows the user's title change for `Image_1012260797` (`命运馈赠`): FATE'S FAVOR. At size 36, its Bold title sprite is 188 px wide.

The patch now uses Bold at 36 for the collection atlas and the 32 captured Android hand faces. The November 25 offline `clean-game` snapshot had all 32 original package `15` faces, but its package `19` atlas was already translated. The new atlas layout preserves the recorded pristine geometry and repacks the Bold sprites. All new hand edits were applied to verified source hashes and decoded for visual review.

Live in-game verification of the Bold size-36 zoomed preview and in-match hand on S2 data remains **Unverified** — check both screens in-game during a live [device cycle](../../../../runbooks/device-cycle.md#steps) or [PC cycle](../../../../runbooks/pc-cycle.md#steps) (prior in-game Secret Technique verification in [ADR 0009](../../../../adr/0009-re-lay-the-secret-technique-title-sprites.md) was on 1.9.2.4 ExtraBold).
