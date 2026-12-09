# Small screens and display scaling

> **Superseded in part by 0.1.0-beta.2 (`d24853b`).** The window rule below (shrink the window to
> fit, minimum 560×290) was replaced: a screen without room for the designed 1180×790 window now
> opens it maximised, and the minimum is 640×290. The screenshots and the GNOME Wayland judgements
> on this page depended on where the desktop placed a shrunk window and no longer describe the
> application; the layout VMs were re-run on `d24853b`
> ([BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md)).

Verification of the pre-beta polish on candidate `3c067e1`, in disposable desktop VMs with
real compositors. Nothing in it was filled in by hand. Two checks ran on the developer's own
display, with the developer-only capture example and a disposable home (it reads nothing else
and changes nothing): the narrow-width captures of every module (empty, and populated: a service's detail panel,
repositories, a package's details, updates, the process list and tree) and the before/after pixel
comparison on a large window.

## What changed

| Before (ae36fce) | Now |
|---|---|
| Minimum window 960×640 logical pixels; on 1280×800 at 125–150 % or 1366×768 at 125 % larger than the usable screen | Minimum 560×290 |
| Initial size 1180×790, clamped by eframe to the whole monitor (on Wayland with the output's integer scale: a 1536×960 logical screen got a 960×600 window) | Fitted to the monitor once it is known: the default where it fits, otherwise the monitor less 48×160 points; maximised when less than 760×400 points of room remain |
| Pages clipped below 640 px; the sidebar's modules below the fold had no visible scroll bar | Pages lay out down to 540×532 points and scroll below that (a thin scroll bar stays visible); sidebar scroll bar visible |
| Process table: fixed 180/140-point name and status columns | Columns sized from the table's width; the history sparkline is left out below 620 points, so Stop and Force Stop stay inside the window |
| Sidebar always 204 px with names | Icons only below 960 px (names as tooltips and as accessible labels); a top-bar button hides or shows the names |
| Page padding 36×28 | 16 points on a window narrower than 960 or lower than 500 |
| Review dialog body `height − 300`, at least 140 px; at least 400 px wide | Body sized from the measured title and footer; the title, the warnings, the opt-in and Cancel/Authorize stay inside the window; tighter margins below 420 px |
| Processes: totals overlapped the view buttons on a narrow window | Totals move to their own line when they do not fit |

On a large display nothing changes: at 1200×750 logical points the Settings, Smart Clean and
Hosts pages of ae36fce and of the final candidate's code were pixel-identical except the new
top-bar button (the 156×12-point region of the breadcrumb).

## Method

`TUXMAID_VM_MODE=layout scripts/test-vm-desktop.sh <distribution> <session>` boots the golden
desktop image once per physical resolution (QEMU's EDID offers it as the native mode) and runs
`scripts/vm/vm-layout.sh` in the autologged-in session:

1. Every scale from 100 % to 200 % (and any other scale up to 200 % GNOME offers for the mode,
   such as 133 % and 167 %) is set through the desktop's own interface: Mutter's
   `org.gnome.Mutter.DisplayConfig` (with the `scale-monitor-framebuffer` feature on Wayland and
   Ubuntu's `x11-randr-fractional-scaling` on X11, which is how users enable fractional scaling)
   or `kscreen-doctor`. A scale the desktop refuses is recorded as not offered.
2. The installed package starts in Turkish with the light theme and synthetic data in the
   throwaway user's home. `TUXMAID_LOG_GEOMETRY=1` makes it print the size and monitor it got.
3. The host takes full-screen screenshots: Dashboard, Smart Clean (Ctrl+1), and Smart Clean's
   review dialog (Shift+Tab reaches "Review selected", Space opens it, Escape closes it).
4. Where the window manager tells, its view is recorded: KWin's frame geometry and the work area
   it allows (a KWin script); on X11 the application's own window position. GNOME on Wayland
   exposes neither to a client, so there the screenshot is the evidence.

Every run records the build: `BUILD commit=… package=… sha256=…` from `build/packages/BUILD-INFO`
and the installed package file.

## Results

| Desktop | Configurations measured | Not offered by the desktop | Window outside the screen or work area | Review dialog cut off |
|---|---|---|---|---|
| KDE Plasma 6.8.4 Wayland (Arch Linux) | 25 | 0 | 0 | 0 |
| GNOME 46 Wayland (Ubuntu 24.04) | 17 | 8 | 0 | 0 |
| GNOME 46 X11 (Ubuntu 24.04) | 17 | 8 | 0 | 0 |
| GNOME 51.1 Wayland (Fedora 45) | 19 | 13 | 0 | 0 |

"Review dialog cut off" counts screenshots of the open review whose title, Enter warning, Cancel
or Authorize lay outside the window; every review screenshot was looked at. The page's header
action (Smart Clean's "Scan again") was inside the window in every Smart Clean screenshot,
including the narrowest (KDE at 200 % on 1280×720: a maximised 640×314 window).

Per configuration (window sizes in logical points as the application reported them):

### KDE Plasma 6.8.4 Wayland (Arch Linux)

| Screen | Scale | Logical screen | Window (points) | Result |
|---|---|---|---|---|
| 1280x720 | 100 % | 1280x720 | 1180x560 | frame inside the work area |
| 1280x720 | 125 % | 1024x576 | 976x416 | frame inside the work area |
| 1280x720 | 150 % | 853x480 | 853x406 | maximised to the work area |
| 1280x720 | 175 % | 731x411 | 731x337 | maximised to the work area |
| 1280x720 | 200 % | 640x360 | 640x286 | maximised to the work area |
| 1280x800 | 100 % | 1280x800 | 1180x640 | frame inside the work area |
| 1280x800 | 125 % | 1024x640 | 976x480 | frame inside the work area |
| 1280x800 | 150 % | 853x533 | 853x459 | maximised to the work area |
| 1280x800 | 175 % | 731x457 | 731x383 | maximised to the work area |
| 1280x800 | 200 % | 640x400 | 640x326 | maximised to the work area |
| 1366x768 | 100 % | 1366x768 | 1180x608 | frame inside the work area |
| 1366x768 | 125 % | 1093x614 | 1045x454 | frame inside the work area |
| 1366x768 | 150 % | 911x512 | 911x438 | maximised to the work area |
| 1366x768 | 175 % | 781x439 | 781x365 | maximised to the work area |
| 1366x768 | 200 % | 683x384 | 683x310 | maximised to the work area |
| 1920x1080 | 100 % | 1920x1080 | 1180x790 | frame inside the work area |
| 1920x1080 | 125 % | 1536x864 | 1180x704 | frame inside the work area |
| 1920x1080 | 150 % | 1280x720 | 1180x560 | frame inside the work area |
| 1920x1080 | 175 % | 1097x617 | 1049x457 | frame inside the work area |
| 1920x1080 | 200 % | 960x540 | 960x466 | maximised to the work area |
| 2560x1440 | 100 % | 2560x1440 | 1180x790 | frame inside the work area |
| 2560x1440 | 125 % | 2048x1152 | 1180x790 | frame inside the work area |
| 2560x1440 | 150 % | 1707x960 | 1180x790 | frame inside the work area |
| 2560x1440 | 175 % | 1463x823 | 1180x663 | frame inside the work area |
| 2560x1440 | 200 % | 1280x720 | 1180x560 | frame inside the work area |

### GNOME 46 Wayland (Ubuntu 24.04)

| Screen | Scale | Logical screen | Window (points) | Result |
|---|---|---|---|---|
| 1280x720 | 100 % | 1280x720 | 1206x656 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x720 | 125 % | 1024x576 | 976x416 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x720 | 150 % | 848x477 | 774x413 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x720 | 175 % | — | — | not offered (offers 1.00, 1.25, 1.51) |
| 1280x720 | 200 % | — | — | not offered (offers 1.00, 1.25, 1.51) |
| 1280x800 | 100 % | 1280x800 | 1206x736 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x800 | 125 % | 1024x640 | 976x480 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x800 | 150 % | 856x535 | 782x471 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x800 | 175 % | — | — | not offered (offers 1.00, 1.25, 1.50) |
| 1280x800 | 200 % | — | — | not offered (offers 1.00, 1.25, 1.50) |
| 1366x768 | 100 % | 1366x768 | 1292x704 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1366x768 | 125 % | — | — | not offered (offers 1.00) |
| 1366x768 | 150 % | — | — | not offered (offers 1.00) |
| 1366x768 | 175 % | — | — | not offered (offers 1.00) |
| 1366x768 | 200 % | — | — | not offered (offers 1.00) |
| 1920x1080 | 100 % | 1920x1080 | 1180x790 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 125 % | 1536x864 | 1180x704 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 150 % | 1280x720 | 1180x560 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 175 % | 1104x621 | 1030x557 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 200 % | 960x540 | 886x476 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 100 % | 2560x1440 | 1180x790 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 125 % | 2048x1152 | 1180x790 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 150 % | 1712x963 | 1180x790 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 175 % | 1456x819 | 1382x755 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 200 % | 1280x720 | 1206x656 | fits (screenshot; GNOME Wayland reports no geometry) |

### GNOME 46 X11 (Ubuntu 24.04)

| Screen | Scale | Logical screen | Window (points) | Result |
|---|---|---|---|---|
| 1280x720 | 100 % | 1280x720 | 1180x560 | fits (screenshot); window 1180x597+66+32 inside the screen |
| 1280x720 | 125 % | 1024x576 | 958x416 | fits (screenshot); window 958x453+66+32 inside the screen |
| 1280x720 | 150 % | 848x477 | 782x408 | fits (screenshot); window 782x445+66+32 inside the screen |
| 1280x720 | 175 % | — | — | not offered (offers 1.00, 1.25, 1.51) |
| 1280x720 | 200 % | — | — | not offered (offers 1.00, 1.25, 1.51) |
| 1280x800 | 100 % | 1280x800 | 1180x640 | fits (screenshot); window 1180x677+66+32 inside the screen |
| 1280x800 | 125 % | 1024x640 | 958x480 | fits (screenshot); window 958x517+66+32 inside the screen |
| 1280x800 | 150 % | 856x535 | 790x466 | fits (screenshot); window 790x503+66+32 inside the screen |
| 1280x800 | 175 % | — | — | not offered (offers 1.00, 1.25, 1.50) |
| 1280x800 | 200 % | — | — | not offered (offers 1.00, 1.25, 1.50) |
| 1366x768 | 100 % | 1366x768 | 1180x608 | window 1180x645+93+32 inside the screen (QEMU's screenshot of this mode is garbled) |
| 1366x768 | 125 % | — | — | not offered (offers 1.00) |
| 1366x768 | 150 % | — | — | not offered (offers 1.00) |
| 1366x768 | 175 % | — | — | not offered (offers 1.00) |
| 1366x768 | 200 % | — | — | not offered (offers 1.00) |
| 1920x1080 | 100 % | 1920x1080 | 1180x790 | fits (screenshot); window 1180x827+370+145 inside the screen |
| 1920x1080 | 125 % | 1536x864 | 1180x704 | fits (screenshot); window 1180x741+178+37 inside the screen |
| 1920x1080 | 150 % | 1280x720 | 1180x560 | fits (screenshot); window 1180x597+66+32 inside the screen |
| 1920x1080 | 175 % | 1104x621 | 1038x461 | fits (screenshot); window 1038x498+66+32 inside the screen |
| 1920x1080 | 200 % | 960x540 | 894x471 | fits (screenshot); window 894x508+66+32 inside the screen |
| 2560x1440 | 100 % | 2560x1440 | 1180x790 | fits (screenshot); window 1180x827+690+325 inside the screen |
| 2560x1440 | 125 % | 2048x1152 | 1180x790 | fits (screenshot); window 1180x827+434+181 inside the screen |
| 2560x1440 | 150 % | 1712x963 | 1180x790 | fits (screenshot); window 1180x827+266+86 inside the screen |
| 2560x1440 | 175 % | 1456x819 | 1180x659 | fits (screenshots; the serial console cut this result line short) |
| 2560x1440 | 200 % | 1280x720 | 1180x560 | fits (screenshot); window 1180x597+66+32 inside the screen |

### GNOME 51.1 Wayland (Fedora 45)

| Screen | Scale | Logical screen | Window (points) | Result |
|---|---|---|---|---|
| 1280x720 | 100 % | 1280x720 | 1272x656 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x720 | 125 % | 1024x576 | 976x416 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x720 | 133 % | 960x540 | 952x476 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x720 | 150 % | — | — | not offered (offers 1.00, 1.25, 1.33) |
| 1280x720 | 175 % | — | — | not offered (offers 1.00, 1.25, 1.33) |
| 1280x720 | 200 % | — | — | not offered (offers 1.00, 1.25, 1.33) |
| 1280x800 | 100 % | 1280x800 | 1272x736 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x800 | 125 % | 1024x640 | 976x480 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x800 | 133 % | 960x600 | 912x440 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x800 | 150 % | — | — | not offered (offers 1.00, 1.25, 1.33, 1.67) |
| 1280x800 | 167 % | 768x480 | 760x416 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1280x800 | 175 % | — | — | not offered (offers 1.00, 1.25, 1.33, 1.67) |
| 1280x800 | 200 % | — | — | not offered (offers 1.00, 1.25, 1.33, 1.67) |
| 1366x768 | 100 % | 1366x768 | 1358x704 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1366x768 | 125 % | — | — | not offered (offers 1.00) |
| 1366x768 | 150 % | — | — | not offered (offers 1.00) |
| 1366x768 | 175 % | — | — | not offered (offers 1.00) |
| 1366x768 | 200 % | — | — | not offered (offers 1.00) |
| 1920x1080 | 100 % | 1920x1080 | 1180x790 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 125 % | 1536x864 | 1180x704 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 133 % | 1440x810 | 1180x650 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 150 % | 1280x720 | 1180x560 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 167 % | 1152x648 | 1104x488 | fits (screenshot; GNOME Wayland reports no geometry) |
| 1920x1080 | 175 % | — | — | not offered (offers 1.00, 1.25, 1.33, 1.50, 1.67, 2.00) |
| 1920x1080 | 200 % | 960x540 | 952x476 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 100 % | 2560x1440 | 1180x790 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 125 % | 2048x1152 | 1180x790 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 133 % | 1920x1080 | 1180x790 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 150 % | — | — | not offered (offers 1.00, 1.25, 1.33, 1.67, 2.00, 2.50, 2.67) |
| 2560x1440 | 167 % | 1536x864 | 1180x704 | fits (screenshot; GNOME Wayland reports no geometry) |
| 2560x1440 | 175 % | — | — | not offered (offers 1.00, 1.25, 1.33, 1.67, 2.00, 2.50, 2.67) |
| 2560x1440 | 200 % | 1280x720 | 1272x656 | fits (screenshot; GNOME Wayland reports no geometry) |


## Screenshots

A selection is in [screenshots/small-screen](screenshots/small-screen/) (synthetic data in the
VM's throwaway account only). The full set of every run stays in `build/vm/shots/layout-*` on the
machine that ran it.

## Headless regression tests

`cargo test -p tuxmaid-gui`:

- `the_review_dialog_fits_the_minimum_window_in_turkish`, `an_opt_in_review_fits_the_minimum_window_in_turkish`:
  the review's title, opt-in, Enter warning, Cancel and Authorize inside the minimum window; the
  second fails with the previous dialog sizing.
- `page_actions_stay_inside_a_narrow_window`: four pages' header actions inside a 640×314 window;
  fails with the previous page width and padding.
- `layout` unit tests: window fitting, maximising on small screens, the sidebar rule.

## Limits

- winit reports neither the desktop's work area nor, on Wayland, the window's position; the fit
  keeps a margin instead. On an unusual panel layout a free window can still reach under a panel.
- GNOME offers no fractional scale at 1366×768 (Mutter needs whole logical pixels), and on Fedora
  no 150 % or 175 % at 1280×720 and 1280×800; those combinations are recorded as not offered.
- QEMU's screenshot of the 1366×768 mode under GNOME X11 is garbled (a line-stride mismatch); for
  that configuration the window's own X11 geometry is the evidence.
- A person resizing the window interactively is checklist step D1, not automated.
- KDE Plasma on X11 was not run.
