# Find-the-place game: design

Date: 2026-12-26. Status: approved 2026-12-26.

Since 2026-12-28 Abkhazia, South Ossetia, Transnistria, Northern Cyprus and Somaliland are parts of their countries
and no longer places, so there are 261 places: Africa 59, Asia 58, Europe 60. The lists below are the original ones.

Items marked **(call)** are proposals the owner has not discussed.

## Intent

A game on the existing map: it names a place, the player clicks it, and the first mistake ends the game.
It is for learning where places are by replaying and beating one's best score.

## Goals

- The player picks one or more continents. Every one of the 266 places on the map can be asked.
- Places already found turn gray and can no longer be clicked by mistake.
- Each combination of game mode and continents has its own best score.
- Tiny places are fair to click.
- Later modes (capitals, flags, mountains, rivers) can be added without rewriting this one.

## Non-goals

- Those later modes, and any menu for choosing between modes while there is only one.
- Timer, hints, skipping, lives, online scores, sounds.

## Failure even if it works

- Something on the screen gives the answer away.
- A game ends through a click the player reasonably thinks was right.
- Exploring the map behaves differently after a game than before it.

## Approaches

| Approach | Trade-off |
|---|---|
| **A game mode in the main window (picked)** | Starts at once and needs almost no memory; exploring and playing must be kept apart in one window |
| A separate window with its own map | Leaves the explorer untouched; loads the map twice and lets the player look answers up |

## What the player sees

**Start.** A "Play" button in the top bar opens a dialog with a checkbox per continent, the number of places
in the selection, the best score for it, and "Start", which needs at least one continent. The last selection
is remembered; the first time nothing is ticked. **(call)**

**Round.** The map moves to show the chosen continents. The top bar shows "Quit", "Find: Mongolia" and
the number found, such as 12/57. The order is random and each place is asked once. The map does not move by
itself between questions, because that would be a hint. **(call)**

- No names, hover card, search, pane, legend, capital star, conflicts, towns or dispute hatching.
- The place under the pointer gets an outline, without a name. The name is also kept from screen readers'
  description of the map, so that nobody is told the answer.
- Found places are solid gray. Places outside the chosen continents fade towards the sea colour, clearly
  different from gray, and do not react. Dots of tiny places follow the same colours.
- Zooming and panning work as usual. Changing the projection and checking for new data are unavailable
  until the round ends; an automatic data update waits for the same moment. **(call)**

**End.** After a mistake, the map marks the clicked place, moves to the right one, outlines it and names both.
A panel over the map says what was clicked, the score and the best score, and offers "Play again" (same
continents), "Change continents" and "Close". Finding everything shows the same panel with a congratulation.

**Quit** and Close return to the explorer as it was, including its conflict setting. Escape does nothing
during a round, so it cannot be lost by accident. **(call)**

## What a click means

Only places in the chosen continents count. In this order:

1. The asked place is within reach: correct.
2. A place already found is what was clicked: nothing happens.
3. Any other place was clicked: the game ends.
4. Sea, or a place outside the chosen continents: nothing happens.

Within reach means on the place, or, if its largest part is under 28 pixels on screen, at most 14 pixels from
any of its parts or its dot. **(call: sizes)** For rules 2 and 3 and for the hover outline, the clicked place
is the dot right under the pointer, otherwise the land there, otherwise the nearest small place within reach.
So a gray place is safe to click even beside a small neighbour. Rule 1 comes first so that overlapping reach,
as with Vatican City and Italy, never costs a game. Clicks within reach of the place found last are ignored
unless they reach the next answer, which makes double-clicks safe.

## Scores

- The score is the number of places found. The best is saved as soon as it is beaten, so quitting keeps it.
- Scores are stored on this computer under the mode and the sorted list of continents, by stable names. A
  later selector adds a further part to that name, and is left out at its default so that old scores stay
  valid.

## Continents

Places are sorted by where they are, not by who owns them. The list lives in the app, keyed by each place's
stable code, because map data people already downloaded has no continents. A place added by a later data
update is not asked until the app knows it. A test fails if any place in the shipped data has no continent.

These 14 are in two continents and are asked once if both are chosen: Russia, Türkiye, Kazakhstan, Azerbaijan,
Georgia, Armenia, Cyprus, Northern Cyprus, Abkhazia, South Ossetia (Europe and Asia); Egypt (Africa and Asia);
Indonesia (Asia and Oceania); and the British bases Akrotiri and Dhekelia, following Cyprus **(call)**.

Remote islands are also calls: the French Southern Lands, Heard and McDonald Islands and Bouvet Island are
in Antarctica; the British Indian Ocean Territory in Asia; Christmas and the Cocos Islands in Oceania.

- **Europe (64):** Abkhazia, Akrotiri, Albania, Andorra, Armenia, Austria, Azerbaijan, Belarus, Belgium,
  Bosnia and Herzegovina, Bulgaria, Croatia, Cyprus, Czechia, Denmark, Dhekelia, Estonia, Faroe Islands,
  Finland, France, Georgia, Germany, Gibraltar, Greece, Guernsey, Hungary, Iceland, Ireland, Isle of Man,
  Italy, Jersey, Kazakhstan, Kosovo, Latvia, Liechtenstein, Lithuania, Luxembourg, Malta, Moldova, Monaco,
  Montenegro, Netherlands, North Macedonia, Northern Cyprus, Norway, Poland, Portugal, Romania, Russia, San
  Marino, Serbia, Slovakia, Slovenia, South Ossetia, Spain, Svalbard and Jan Mayen, Sweden, Switzerland,
  Transnistria, Türkiye, Ukraine, United Kingdom, Vatican City, Åland.
- **Asia (61):** Abkhazia, Afghanistan, Akrotiri, Armenia, Azerbaijan, Bahrain, Bangladesh, Bhutan, British
  Indian Ocean Territory, Brunei, Cambodia, China, Cyprus, Dhekelia, Egypt, Georgia, Hong Kong, India,
  Indonesia, Iran, Iraq, Israel, Japan, Jordan, Kazakhstan, Kuwait, Kyrgyzstan, Laos, Lebanon, Macao,
  Malaysia, Maldives, Mongolia, Myanmar, Nepal, North Korea, Northern Cyprus, Oman, Pakistan, Palestine,
  Philippines, Qatar, Russia, Saudi Arabia, Scarborough Shoal, Singapore, South Korea, South Ossetia, Spratly
  Islands, Sri Lanka, Syria, Taiwan, Tajikistan, Thailand, Timor-Leste, Turkmenistan, Türkiye, United Arab
  Emirates, Uzbekistan, Vietnam, Yemen.
- **Africa (60):** Algeria, Angola, Benin, Bir Tawil, Botswana, Burkina Faso, Burundi, Cameroon, Cape
  Verde, Central African Republic, Chad, Comoros, Côte d'Ivoire, DR Congo, Djibouti, Egypt, Equatorial
  Guinea, Eritrea, Eswatini, Ethiopia, Gabon, Gambia, Ghana, Guinea, Guinea-Bissau, Kenya, Lesotho, Liberia,
  Libya, Madagascar, Malawi, Mali, Mauritania, Mauritius, Mayotte, Morocco, Mozambique, Namibia, Niger,
  Nigeria, Republic of the Congo, Rwanda, Réunion, Saint Helena, Ascension and Tristan da Cunha, Senegal,
  Seychelles, Sierra Leone, Somalia, Somaliland, South Africa, South Sudan, Sudan, São Tomé and Príncipe,
  Tanzania, Togo, Tunisia, Uganda, Western Sahara, Zambia, Zimbabwe.
- **North America (45):** Anguilla, Antigua and Barbuda, Aruba, Bahamas, Bajo Nuevo Bank, Barbados, Belize,
  Bermuda, British Virgin Islands, Canada, Caribbean Netherlands, Cayman Islands, Clipperton Island, Costa
  Rica, Cuba, Curaçao, Dominica, Dominican Republic, El Salvador, Greenland, Grenada, Guadeloupe, Guantanamo
  Bay Naval Base, Guatemala, Haiti, Honduras, Jamaica, Martinique, Mexico, Montserrat, Nicaragua, Panama,
  Puerto Rico, Saint Barthélemy, Saint Kitts and Nevis, Saint Lucia, Saint Martin, Saint Pierre and Miquelon,
  Saint Vincent and the Grenadines, Serranilla Bank, Sint Maarten, Trinidad and Tobago, Turks and Caicos
  Islands, U.S. Virgin Islands, United States.
- **South America (15):** Argentina, Bolivia, Brazil, Chile, Colombia, Ecuador, Falkland Islands, French
  Guiana, Guyana, Paraguay, Peru, South Georgia and the South Sandwich Islands, Suriname, Uruguay, Venezuela.
- **Oceania (31):** American Samoa, Ashmore and Cartier Islands, Australia, Christmas Island, Cocos
  (Keeling) Islands, Cook Islands, Coral Sea Islands, Fiji, French Polynesia, Guam, Indonesia, Kiribati,
  Marshall Islands, Micronesia, Nauru, New Caledonia, New Zealand, Niue, Norfolk Island, Northern Mariana
  Islands, Palau, Papua New Guinea, Pitcairn Islands, Samoa, Solomon Islands, Tokelau, Tonga, Tuvalu, U.S.
  Minor Outlying Islands, Vanuatu, Wallis and Futuna.
- **Antarctica (4):** Antarctica, Bouvet Island, French Southern and Antarctic Lands, Heard and McDonald
  Islands.

## Technical shape

- `atlas-core` gets the continent list and the game rules, without GTK: the questions, the judging of a
  click, the score and the key it is saved under. A question carries its prompt separately from its answer,
  so later modes can show a capital or flag instead of a name.
- `atlas-core`'s hit testing gets a lookup limited to a set of places, which ignores disputes and conflicts.
- The map widget gets a game appearance: a state per place (open, found, outside, wrong, answer) and an
  outline for the hovered place. It still reports clicks without judging them. Recolouring one place must not
  rebuild the map's shapes.
- `atlas-app` gets a game module for the dialog, top bar and end panel. The window only switches between
  exploring and playing.
- The palette's rule that gray means disputed holds while exploring; during a round disputes are hidden.
- Best scores and the last selection are saved with the app's other settings.
- All new text is translatable.

## Testing

- Rules: each click rule, overlapping reach, no repeats, winning, score keys not depending on order.
- Continents: every shipped place has one, no unknown codes, only the 14 above have two.
- Hit testing: reach at different zooms, places outside the selection, disputed and conflict land.
- By hand in the running app: a lost, a won and a quit round, both light and dark style, a narrow window, tiny
  Caribbean islands, and that exploring works as before afterwards.

## Left to the builder

Exact gray and faded shades, wording, animation, and layout in narrow windows.
