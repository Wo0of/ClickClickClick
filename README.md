# ClickClickClick

A tiny Tauri auto-clicker. Hold the left mouse button (optionally with a hotkey
combo) and it starts injecting clicks at your chosen CPS after a delay (or not, 
0ms).

![ClickClickClick screenshot](src/assets/screenshot.png)

## Structure

Two halves that talk over Tauri's bridge:

- `src/` — the frontend (UI): `index.html`, `main.js`, `styles.css`. Plain web tech.
- `src-tauri/` — the backend (Rust): the mouse hook, click injection, hotkey
  parsing, and the worker loop. `src-tauri/src/lib.rs` holds the logic;
  `src-tauri/src/main.rs` is the tiny binary entry that calls it.

The frontend calls the backend with `invoke("start", ...)` / `invoke("stop")`.

## Notes

Needs admin privilege in order to work for games like HSR or CS2.

## Build & run

```powershell
npm install          # frontend deps
npm run tauri dev    # run in dev
npm run tauri build  # release build
```