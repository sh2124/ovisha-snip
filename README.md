![Ovisha Snip: snip, record and explain anything on your Windows screen](docs/banner.png)

# Ovisha Snip: free snipping tool and screen recorder for Windows

Take screenshots, record your screen, draw on pictures, build step-by-step guides and keep a clipboard history, in one small app for Windows 10 and 11. No account, nothing is uploaded, and it installs in about 8 MB.

## Download

1. Open the [newest release](https://github.com/sh2124/ovisha-snip/releases/latest) and download the file that ends in `setup.exe`.
2. Open it and choose Install. Windows may show a warning because the app is not signed with a paid certificate yet: choose More info, then Run anyway.

After that it updates by itself.

## What it does

### Snip

Press `Alt + Shift + S` and drag. You can also snip a window, the full screen or any shape, copy text out of a picture, or pick a color. Every snip is copied right away.

![Choosing a part of the screen to snip](docs/snip.png)

### Mark up

Add arrows in eight styles, notes, numbers, boxes and highlights, or blur private details. The original picture stays safe, so you can change or remove anything later.

![An arrow, a note and a highlight on a snip](docs/markup.png)

### Record

Press `Alt + Shift + 1` to record an area, one window or the full screen, with or without sound. Save a picture of any moment while you record.

![Recording a part of the screen](docs/record.png)

Trim the video and share it as MP4 or GIF.

![Trimming a recording](docs/video.png)

### Guides

Select your pictures and choose Make guide. Add a few words to each step and export it as PDF, Word, PowerPoint or a web page.

![A guide with two steps](docs/guide.png)

### Clipboard history

Press `Alt + Shift + V` to see what you copied before.

![The clipboard history](docs/clipboard.png)

### Library

All your snips, recordings, texts and guides in one window with tabs.

![The library with two pictures selected](docs/library.png)

## Shortcuts

| Shortcut | Action |
|---|---|
| `Alt + Shift + S` | New snip |
| `Alt + Shift + 1` | Start or stop recording |
| `Alt + Shift + V` | Open the clipboard |

You can change these and add more in Settings. A small floating button does the same with the mouse.

## Run it from the code

Needs Rust (MSVC), Node 20 or newer and the Visual Studio C++ build tools.

    npm install
    npm run app:dev      # run while developing
    npm run app:build    # makes the installer in src-tauri/target/release/bundle/nsis

## Releases and auto update

The app looks for new versions in the releases of this repository, shortly after it starts and then every six hours.

Set up once: in the repository settings, under Secrets and variables, Actions, add the secret `TAURI_SIGNING_PRIVATE_KEY` with the content of `ovisha-snip-update.key`.

For every new version, commit your work and run:

    npm run release 0.4.1

GitHub builds, signs and publishes it.

Never commit `ovisha-snip-update.key`. Installed apps accept only updates signed with it: if it is lost they can no longer update, and anyone who has it could sign an update.

If you make your own version from this code, change `identifier`, `pubkey` and `endpoints` in `src-tauri/tauri.conf.json`.

## Tests

    cd src-tauri
    cargo test -- --test-threads=1

On Windows these also check real screen capture and the real clipboard, so they replace what is on your clipboard.

## Where things are

| File | What it does |
|---|---|
| `src-tauri/src/platform/windows.rs` | Screen capture, window list, clipboard watching, text recognition |
| `src-tauri/src/platform/linux.rs` | Stand-in used only for development on Linux |
| `src-tauri/src/store.rs` | History and settings (SQLite and PNG files) |
| `src-tauri/src/shot.rs` | Cutting the snip out of the frozen screen |
| `src-tauri/src/lib.rs` | Windows, shortcuts, tray and the actions the screens call |
| `src-tauri/src/rec.rs`, `record.rs`, `audio.rs` | Recording: the bar, the timing, the sound |
| `src-tauri/src/platform/windows_video.rs` | Screen frames, and MP4 writing and trimming with Windows Media Foundation |
| `src-tauri/src/platform/linux_video.rs` | Stand-in for development, uses ffmpeg |
| `src-tauri/src/anim.rs` | GIF writing |
| `src-tauri/src/guide.rs` | Guides |
| `src-tauri/src/update.rs` | Auto update |
| `src-tauri/installer/screens.nsh` | The screens of the installer and uninstaller |
| `src/Tabs.tsx` | The main window and its tabs |
| `src/Library.tsx`, `src/Video.tsx`, `src/Guide.tsx` | Library, video and guide tabs |
| `src/export.ts` | Guides as PDF, Word, PowerPoint and web page |
| `src/Rec.tsx` | Recording bar and the line around the area |
| `src/Overlay.tsx` | Capture screen |
| `src/Panel.tsx` | Clipboard |
| `src/Editor.tsx`, `src/draw.ts` | Mark up. `draw.ts` draws both the screen and the finished picture |
| `src/FloatButton.tsx` | Floating button |
| `src/Settings.tsx` | Settings, including the shortcut editor |
| `src/actions.ts` | Actions for shortcuts and the floating button. Keep it the same as `ACTIONS` in `store.rs` |

## Data

Everything stays on the computer, in `%LOCALAPPDATA%\com.ovishatech.snip`. The untouched snip is kept next to the marked-up one, so blurred details are still in the original there until the snip is removed.

## Renaming

Change `productName` and `identifier` in `src-tauri/tauri.conf.json`, then search for `Ovisha Snip`. A new identifier starts with an empty history.

## License

[MIT](LICENSE). The installer script in `src-tauri/installer/installer.nsi` comes from [Tauri](https://github.com/tauri-apps/tauri), which is licensed under MIT or Apache 2.0.
