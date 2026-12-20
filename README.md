<p align="center"><a href="https://asciiverse.sh"><img src="https://asciiverse.sh/img/logo.png" alt="Asciiverse: where text comes alive" width="396"></a></p>

> Part of [Asciiverse](https://asciiverse.sh), a free collection of over 400 terminal games and programs, old and new, installed and launched by one small client, [av](https://asciiverse.sh/get-av.html).

# Tetrix

**SIX FIELDS. NINE DIRTY TRICKS. ONE SURVIVOR.**

The late-90s LAN-party block buster legend TetriNET, reborn in your terminal! Up to six
players drop blocks side by side, clear lines to collect specials, and fire
them at each other: junk lines, Blockquakes, Block Bombs and the infamous
Switch Fields. Host on your network and the game simply appears on everyone's
menu, no setup at all. Or take on the bots, if you dare face Dvorak on brutal.

## Play

With [av](https://asciiverse.sh), the Asciiverse client:

```
av install tetrix
av play tetrix
```

To build it yourself: `cargo run --release`.

Two ways to play, from the menu:

- **Play solo** against up to five bots (four skill levels).
- **Host a game.** Anyone on the same network picks **Join a game** and sees it listed.
  No addresses to type, and no internet needed. Bots can fill empty seats.

Play in **teams** too: in the lobby the host picks a player with the arrow keys and moves
them with Tab, or `a` sorts everyone into pairs or two sides; joiners press Tab to pick
their own team. A team wins when nobody else is standing, and your classic lines and
attacks only go to the other side. Solo, the menu's Teams setting pairs you with the bots.

Knocked out? You keep watching: the big board follows a teammate or whoever is doing
best, and Left / Right switch to anyone still standing. Join a game in the middle of a
round and you watch it too, then play the next one.

Needs a terminal of at least 92x28; bigger terminals get bigger boards.

## Three games in one

Pick the mode on the menu (or `--mode`); the host picks it in the lobby with `m`.
Everything else comes along: network play, teams, sudden death, bots, watching.

- **Tetrix**: the TetriNET brawl above, specials and all.
- **Bugfix**: your board is crawling with bugs (`}{`). Drop two-colour capsules and
  line up four of a colour, bugs included, to squash them. Halves left hanging fall
  and can clear again. Fix every bug to clear the stage; against others, the first
  to a clean board wins, and clearing two or more lines in one go drops junk halves
  on everyone else.
- **Gloop**: blob pairs in four colours. Four touching pop, the blobs above fall, and
  if they pop too that's a chain. Chains bury the others in grey gunk, which only
  goes when blobs pop right next to it; your own chains cancel gunk headed your way.
  Fill the third column to the top and you're done.

## Keys

| Key | |
|---|---|
| Left / Right | move |
| Up, x / z | rotate clockwise / counter-clockwise |
| Down / Space | soft drop / hard drop |
| 1-6 | Tetrix: fire your front special at player N (your own number for defensive ones) |
| d | Tetrix: discard the front special |
| s | toggle the landing shadow |
| t | talk to the others (network games; also in the lobby) |
| Left / Right | once you're out: who to watch |
| ? | keys and what every special does |

## Specials

| | | |
|---|---|---|
| A | Add Line | junk line pushed up from the bottom |
| C | Clear Line | removes your bottom row (use on yourself) |
| N | Nuke Field | empties your field (use on yourself) |
| R | Random Clear | knocks out ten random cells |
| S | Switch Fields | swap fields with the target |
| B | Clear Specials | the target's specials turn into plain blocks |
| G | Gravity | every column collapses, filling holes (use on yourself) |
| Q | Blockquake | every row shifts sideways |
| O | Block Bomb | every O block in the target's field explodes |

Classic rules are on: clearing 2, 3 or 4 lines at once adds 1, 2 or 4 junk lines to everyone else.

**Sudden death:** a round still going after ten minutes turns nasty. A junk line rises in
every field every ten seconds until someone cracks. The HUD counts down the last two
minutes; `--sudden-death S` changes the wait (0 turns it off).

## Options

`tetrix --help` lists them: `--solo`, `--host`, `--join [id]`, `--mode M`, `--bots N`, `--skill N`, `--teams T`,
`--name`, `--level N`, `--classic-delay`, `--slide`, `--no-classic`, `--sudden-death S`,
`--noshadow`, `--seed N`.

Session log for bug reports: `RUST_LOG=debug tetrix 2>tetrix.log`

## Credits

Rules follow St0rmCat's TetriNET 1.13. The piece rotation table and core rules are ported
from Andrew Church's public-domain tetrinet 0.11. Networking uses [iroh](https://iroh.computer).

## Licence

GNU General Public License, version 2 or (at your option) any later
version; see [LICENSE](LICENSE).
