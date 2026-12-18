# Minesweeper (Rust + SDL2)

Port des Java-Swing-Minesweepers nach Rust + SDL2.

## Features
- 4 Schwierigkeiten (Anfaenger 9x9/10, Fortgeschritten 16x16/40, Experte 30x16/99, Wahnsinn 16x30/120)
- Erstes Klick setzt Minen (3x3-frei), Flood-Fill, Chord (Mittelklick)
- Dark-/Light-Theme mit weicher Ueberblendung, HUD (Minen, Zeit, Bestzeit)
- Reveal-Wellen-Animation, Flaggen-Popper, Explosion mit Radial-Gradient + Screenshake
- Mausrad-Zoom (1x-4x), Flags-Modus (F), Stumm (M), Menu (Q), neue Runde (N)
- Bestzeiten in `%USERPROFILE%\.minesweeper-best.properties` (geteilt mit Java-Version)

## Build
```powershell
cargo build --release
```

## Aufruf
```
minesweeper_rs.exe [Anfaenger|Fortgeschritten|Experte|Wahnsinn] [--selftest] [--shot=<pfad>] [--cell=WxH]
```
- `--selftest`: 4 interne Tests, Exit 0/1
- `--shot=<pfad>`: Framebuffer-Readback als PNG (960x740)
- `--cell=WxH`: Klickpixel für `--shot` (Zelle unter (W,H) revealen)

## Steuerung
| Taste | Aktion |
|-------|--------|
| Linksklick | Reveal |
| Rechtsklick | Flagge |
| Mittelklick | Chord |
| N | neues Spiel |
| F | Flags-Modus |
| T | Theme (Dark/Light) |
| M | Ton an/aus |
| Q / Esc | Menue |
| 1-4 | Schwierigkeit |
| Mausrad | Zoom |
