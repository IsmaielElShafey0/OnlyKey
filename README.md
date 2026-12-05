# OnlyKey

Use your Windows PC without a mouse. Tap the Windows key, then type where you want to click.

![The grid over a screen, one cell per key](docs/grid-open.png)

The pictures on this page are sample frames from `--preview`, drawn over a test pattern of buttons.

## How it works

Tap **Win** (press and release it on its own). A grid appears over the screen the mouse
pointer is on. The grid is your keyboard laid over the screen:

```
1 2 3 4 5 6 7 8 9 0    top of the screen
Q W E R T Y U I O P
A S D F G H J K L ;
Z X C V B N M , . /    bottom of the screen
```

Each key moves the pointer to its cell and zooms the grid into that spot, so the next key
picks a spot inside it. **The 3rd key clicks.** Every level looks the same, so you always
think "where is my target on the keyboard?".

How fine each key gets on a 1920 x 1080 screen:

| Keys typed | Cell size      |
| ---------- | -------------- |
| 1          | 192 x 270 px   |
| 2          | 48 x 68 px     |
| 3          | 12 x 17 px     |

Example: `F U F` picks the F area of the screen, then the U spot inside it, then the F
spot inside that, and clicks there.

When the cells get too small for labels (the 3rd grid on most screens), a magnifier shows
that spot 4x larger, with the grid and labels on it, joined to the real spot by two lines.
Each label sits exactly where its key clicks. The magnifier shows the screen as it was when
you tapped Win.

![After F then U, the magnifier shows the last grid four times larger](docs/grid-magnifier.png)

The keys are matched by position, not by letter, so the grid works the same on AZERTY,
QWERTZ or any other layout; labels show the letters printed on your keys.

## Keys while the grid is open

| Key                         | Does                                                      |
| --------------------------- | --------------------------------------------------------- |
| Grid keys                   | Aim (the 3rd one clicks)                                  |
| Shift / Ctrl + 3rd key      | Right-click / double-click instead                        |
| Alt + 3rd key               | Aim only, no click                                        |
| Space                       | Click now (Shift: right, Ctrl: double, Alt: middle)       |
| Enter                       | Drag: grabs here; aim at the drop point, the 3rd key, Space or Enter drops |
| `[` `]`                     | Scroll up / down (Shift: left / right)                    |
| Backspace                   | Undo the last key                                         |
| Tab                         | Next screen (Shift+Tab: previous)                         |
| Esc or Win                  | Close, leaving the pointer where you aimed                |

## Keyboard size

The grid is the same on every keyboard, so your codes never change when you switch
keyboards. The setting picks the extra keys OnlyKey uses (and lists in its help bar):

| Keyboard          | Extra keys                                                              |
| ----------------- | ----------------------------------------------------------------------- |
| 60%               | None: everything above stays on the main block                          |
| TKL / 75% / laptop| Arrows nudge the pointer (Shift: 1 px), PgUp/PgDn scroll, F1-F4 pick a screen |
| Full-size         | All of TKL, plus the numpad: 8 4 6 2 nudge, 5 click, 0 drag, 9 / 3 scroll |

## The Windows key

Only a lone tap is taken. Shortcuts such as Win+E, Win+D or Win+Shift+S work as before.
Ctrl+Esc still opens Start.

## Settings

Right-click the **K** tray icon (from the keyboard: Win+B, arrow to it, Enter):

- **Keyboard**: 60%, TKL or full-size
- **Click on the 3rd key**: turn off to click only with Space
- **Start with Windows**
- **How to use**, **Exit**

Settings live in `%APPDATA%\OnlyKey\settings.ini` (`click_after = 2` makes the 2nd key
click). Restart OnlyKey after editing it by hand.

## Build

Needs Rust and the MSVC build tools.

```
cargo build --release
```

The app is `target\release\onlykey.exe` (about 200 KB, no other files needed).

Development:

```
cargo test
cargo run -- --preview <folder>
```

`--preview` (debug builds) draws sample overlay frames to BMP files without touching the
desktop.

## Limits

- Windows doesn't let a normal app see keys or click in apps running as administrator
  (Task Manager, installers). Run OnlyKey as administrator to use it there.

## Code map

| File              | What                                                         |
| ----------------- | ------------------------------------------------------------ |
| `src/main.rs`     | Startup and message loop                                     |
| `src/app.rs`      | Keyboard hook; connects keys, session, pointer and overlay   |
| `src/keys.rs`     | Which key events to take; which command each key means       |
| `src/session.rs`  | One aiming session, from the tap to the click                |
| `src/grid.rs`     | Grid geometry and zooming                                    |
| `src/layout.rs`   | Grid keys by scan code, labels, keyboard sizes               |
| `src/overlay.rs`  | The click-through window that draws the grid                 |
| `src/input.rs`    | Pointer moves, clicks, drags, scrolling                      |
| `src/tray.rs`     | Tray icon and menu                                           |
| `src/settings.rs` | Settings file and Start with Windows                         |

## License

Free for personal and other non-commercial use under the [PolyForm Noncommercial License 1.0.0](LICENSE.md). You may not sell it or use it for any commercial purpose.
