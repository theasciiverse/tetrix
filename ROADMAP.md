# Roadmap

Tetrix is at 0.9.0 (2026-11-28): every mode and feature planned for 1.0 is
built; what is left is playing it on real networks and tuning it. 1.0.0 is
when everything below is in.

## 0.6.0: built

- [x] Title menu; solo play against up to five bots at four strengths
- [x] LAN play for up to six: automatic discovery, a lobby, bots in empty seats
- [x] The full TetriNET special set, classic lines, level averaging
- [x] Win list across rounds
- [x] Juice pass; a layout that scales with the terminal
- [x] Direct join across networks (`tetrix --join <id>`)

## 0.7.0: playing together

- [ ] Play on two physical machines on a real LAN, including a Wi-Fi network
  that blocks broadcast
- [x] Partyline: chat in the lobby, and in the game (`t`)
- [x] Teams: up to four, set in the lobby or from the menu for solo play

## 0.8.0: the end of a round

- [x] Sudden death: after 600 s, a line every 10 s (as jetrix does)
- [x] Spectating for eliminated players, and for joiners arriving mid-round

## 0.9.0: the other two modes

- [x] Bugfix: two-colour capsules against bugs on the same engine; four of a
  colour in a line clear, the first to fix every bug wins, two or more lines
  in a turn send junk halves
- [x] Gloop: blob pairs and chains; four touching pop, chains bury the others
  in gunk, your own chains cancel gunk on its way to you

## 1.0.0

- [ ] Finding games over the internet, not only on the LAN (waits on how
  Asciiverse hosts internet play)
- [ ] Everything above played through and tuned

## After 1.0

- [ ] Mixed mode: each player picks Tetrix, Bugfix or Gloop, and
  attacks cross between them. Needs its own design pass first.
