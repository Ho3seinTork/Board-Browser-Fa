# Logo and icon

| File | Used for |
| --- | --- |
| `app.ico` | The exe's icon (Explorer, taskbar, Alt+Tab). Built into the exe by `build.rs`. |
| `logo.png` | The full-size logo (1024×1024, transparent corners). |
| `logo.svg` | A vector version of the logo, for documents and the web. |
| `app-res.o` | The icon compiled for GNU builds made without `windres`. |
| `../../ui/icon.png` | The small logo in the toolbar, the start page and the window title bar (128×128). |

## Replacing the icon

1. Make a square PNG of your logo, at least 256×256, with a transparent background.
2. Turn it into `app.ico` with the sizes 16, 24, 32, 48, 64, 128 and 256, for example with
   ImageMagick: `magick logo.png -define icon:auto-resize=256,128,64,48,32,24,16 app.ico`,
   or any online PNG-to-ICO converter.
3. Replace `assets/logo/app.ico` (keep the name) and, for the toolbar, `ui/icon.png` (a 128×128 PNG).
4. Run `build.bat`. The MSVC toolchain embeds the new icon by itself.
   With the GNU toolchain, the icon is embedded when `windres` is on PATH (it comes with MSYS2/MinGW);
   otherwise the old prebuilt `app-res.o` is used, so rebuild it once with
   `windres -J res -O coff -i target\release\build\board-browser-*\out\app.res -o assets\logo\app-res.o`
   or simply build once with the MSVC toolchain.

Windows caches icons: if Explorer still shows the old one, rename the exe or sign out and in again.
