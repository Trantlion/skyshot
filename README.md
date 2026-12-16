<p align="center">
  <img src="data/icons/io.github.trantlion.Skyshot.svg" width="112" alt="Skyshot icon">
</p>

<h1 align="center">Skyshot</h1>

<p align="center">
  Screenshots and screen recordings for SteamOS Desktop Mode, with the shortcuts you know from a Mac.<br>
  Press a shortcut – the file is on your Desktop. That’s it.
</p>

<p align="center">
  <a href="https://github.com/Trantlion/skyshot/releases/latest/download/Install-Skyshot.desktop"><b>⬇ Download “Install Skyshot”</b></a>
  &nbsp;·&nbsp; version 1.0.0 &nbsp;·&nbsp; free and open source (GPL-3.0)
</p>

---

## What Skyshot does

Skyshot waits quietly in the background of Desktop Mode. When you press one of its shortcuts, it takes
a picture or a video of your screen and saves it straight to your Desktop. No windows to click
through, no pop-ups, no “saved” messages – just a soft shutter sound and the file.

- **Everything at once** – one picture of all your screens together.
- **An area or a window** – drag a rectangle, or press Space and click a window. Windows keep their
  rounded corners and shadow.
- **Videos** – record a whole screen, an area or a single window. A small control at the top of the
  screen shows the time and a Stop button; it never appears in the video. A faint line shows what is
  being recorded.
- **Sound, never the microphone** – videos record what you hear (games, videos, music). Skyshot
  never records your microphone.
- **Light on your system** – videos are made by the graphics chip, so games keep running smoothly.
- **Settings when you want them** – where files go, how they’re named, picture and video formats,
  your own shortcuts. Everything works without ever opening them.

## The shortcuts

| Press                 | What happens                                                        |
|-----------------------|---------------------------------------------------------------------|
| **Super + Shift + 3** | A picture of everything on your screens                             |
| **Super + Shift + 4** | Drag an area for a picture – or press **Space** and click a window  |
| **Super + Shift + 5** | Start recording the whole screen (press again to stop and save)     |
| **Super + Shift + 6** | Record an area or a window (press again to stop and save)           |
| **Super + Shift + 1** | Open Skyshot Settings                                               |

**Super** is the key with the Windows logo (on some keyboards the Steam logo), usually between Ctrl
and Alt.

While choosing an area: **Shift** keeps the width or height, **Alt** grows the area from its centre,
holding **Space** while dragging moves it, **Esc** cancels.

With several screens, Super + Shift + 5 asks you to click the screen you want to record.

## Install

You need SteamOS 3.5 or newer, **Desktop Mode**, an internet connection and about **2 GB of free
space** while installing. Afterwards Skyshot takes about **1.3 GB** –
[why that much?](#how-much-space-does-skyshot-take)

1. **Switch to Desktop Mode.** Press the Steam button, choose *Power*, then *Switch to Desktop*.
2. **Download the installer.** Click
   [**Install Skyshot**](https://github.com/Trantlion/skyshot/releases/latest/download/Install-Skyshot.desktop).
   It lands in your *Downloads* folder. If your browser asks whether to keep the file, choose
   **Keep** (it’s a small starter file, not a program on its own).
3. **Start it.** Open the *Downloads* folder (in the file manager, Dolphin) and **double-click
   “Install-Skyshot”**. Because the file comes from the internet, Dolphin asks twice:
   - *What do you wish to do with this file?* – click **Launch**.
   - *This will start the program: Install Skyshot* – click **Continue**.
4. **Wait for “Done”.** A window shows four steps. The first time, the first step takes a few
   minutes. Keep the window open until it says **Done. Skyshot is ready.**
5. **Try it:** press **Super + Shift + 3**. You’ll hear a soft shutter, and the picture is on your
   Desktop.

From now on Skyshot starts by itself every time you switch to Desktop Mode. In Game Mode it isn’t
running and uses nothing.

## How much space does Skyshot take?

About **1.3 GB**. Skyshot itself is tiny (about 10 MB). The rest is what it needs to run on SteamOS
without changing SteamOS itself: Skyshot lives in its own small, separate space with its own copy of
a minimal Linux (about 0.4 GB), the parts that draw its windows and make videos, and the graphics
drivers that let your graphics chip make the videos (the biggest part, so games stay smooth while
you record). Everything Skyshot doesn’t use – manuals, translations, tools for programmers – is
left out.

While installing it briefly needs a bit more (about 2 GB free), because the parts are downloaded
first and then unpacked – the downloads are deleted again right away. Uninstalling frees all of it.

## Update

Do the same as for installing: download **Install Skyshot** again and double-click it. The window
says which version you have and which one you get. Your settings and shortcuts stay as they are.

## Uninstall

1. Download
   [**Uninstall Skyshot**](https://github.com/Trantlion/skyshot/releases/latest/download/Uninstall-Skyshot.desktop)
   and double-click it in your *Downloads* folder. Dolphin asks twice: click **Launch**, then
   **Continue**.
2. The window asks if you’re sure. Type **y** and press **Enter**.
   (Pressing Enter alone keeps Skyshot.)

Skyshot, its settings and its shortcuts are removed. **Your pictures and videos stay where they are.**

## Settings

Press **Super + Shift + 1**, or open **Skyshot Settings** from the app launcher.

- **General** – where pictures and videos go, how files are named (*Like macOS*,
  *Date and time* or *Numbered*), the shutter sound, starting with Desktop Mode.
- **Screenshots** – PNG, JPG or WebP, the quality, whether the mouse pointer is in the picture, the
  window shadow.
- **Recording** – MP4, MKV or WebM, the video format your graphics chip supports, 30 or 60 frames a
  second, quality (*Standard*, *High* or *Best*, each explained, with an estimate of the file size),
  sound on or off, the pointer.
- **Keyboard shortcuts** – click a shortcut and press the keys you want. If they’re already used by
  another app, Skyshot tells you which one.
- **About** – the version, and whether your shortcuts work right now (with a button to start Skyshot
  if they don’t).

## If something doesn’t work

- **Nothing happens when I press a shortcut.** Open Skyshot Settings → *About*. If it says
  *Not working right now*, click **Start Skyshot**. Also make sure you’re in Desktop Mode.
- **The shortcut does something else.** Another app may use the same keys. Choose different ones in
  Skyshot Settings → *Keyboard shortcuts*.
- **My saved folder is gone** (for example on a memory card that isn’t inserted). Skyshot saves to
  the Desktop instead, and Settings tells you so. Nothing is lost.
- **The installer stopped with a red line.** It says what went wrong and what to do – usually
  checking the internet connection and double-clicking *Install Skyshot* again. Nothing
  half-installed is left behind.

Still stuck? [Open an issue](https://github.com/Trantlion/skyshot/issues) and describe what you did
and what you saw.

## Privacy

Skyshot works only on your computer. It never sends anything anywhere, never records the microphone,
and shows nothing on screen after a capture except the file on your Desktop.

---

## Building from source

Skyshot is written in Rust with GTK 4 and GStreamer and talks directly to KDE’s window manager
(KWin) for silent screenshots and recordings. On SteamOS it runs inside a small Arch Linux
container (distrobox), so it doesn’t touch SteamOS’s read-only system. `cargo build --release`
builds it; the packages it needs at runtime are listed in `packaging/install-skyshot.sh`.

## Licence and credits

Skyshot is free software under the [GNU General Public License v3.0](LICENSE): free to use, share
and change; changed versions stay open source too.

The Sintony font is under the SIL Open Font License.

Copyright 2026 Trantlion.
