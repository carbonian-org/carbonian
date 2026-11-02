# Colour filters

A filter changes the colour of everything the screens show, in the compositor: grey, e-ink, sepia,
invert, or one of your own. It works under any palette and any app, and costs no extra pass over the
screen, so it also fits the Pi 2.

## Using it

    carbonian-ctl filter                 which one is on
    carbonian-ctl filter eink            go to it (fades over 0.35 s); the choice is kept
    carbonian-ctl filter next|toggle     the next one in the list; off <-> grayscale
    carbonian-ctl filter off
    carbonian-ctl filter reload          read filters.conf again

The quick settings' Filter tile goes to the next one. The choice is one word in
`~/.config/carbonian/filter`, and is applied at login (not on the login screen). Built in: `off`,
`grayscale` (Rec. 709 luma), `eink` (grey on paper: blacks lifted to a dark grey, whites pulled down to
a warm light grey), `sepia`, `invert`.

## Your own: filters.conf

`/etc/carbonian/filters.conf`, then `~/.config/carbonian/filters.conf` (the last definition of a name
wins), one per line: `filter NAME m11 m12 m13 m21 m22 m23 m31 m32 m33 [s1 s2 s3]`. The colour of each
pixel becomes `rgb' = M * rgb + S * alpha` (premultiplied, 0..1, in the screen's own encoding), the rows
of M being the new red, green and blue. `off` cannot be redefined. The file shows the built-in ones as
commented lines, and an example (`dim`). See docs/configuration.md.

## How it works (three layers)

1. **wlroots, GLES2 renderer** (`packaging/patches/wlroots-0.20/carbonian-color-filter.patch`): every
   fragment shader (rect, rgba, rgbx, external) ends in `rgb' = cfilter * rgb + cshift * alpha`; two uniforms
   set through `wlr_gles2_renderer_set_color_filter(renderer, matrix[9], shift[3])` (row-major, identity
   by default). `wlr_scene_set_direct_scanout(scene, bool)` is the second addition. Stock wlroots can apply an
   output colour transform only in the Vulkan renderer, and the gamma table (night light) is per channel:
   neither does grey.
2. **carbonian-shell** (`filter_*` in carbonian-shell.c): finds both functions with `dlsym`, so it builds
   against, and runs on, a stock wlroots (`carbonian-ctl filter` then answers `unavailable`). It fades the
   matrix between two filters on a timer, damages the whole screen of each output on every step (the scene
   does not know the renderer's state changed), and keeps direct scanout off while a filter is on or fading
   (a scanned-out buffer never goes through the renderer, so a fullscreen app would stay in colour).
3. **Quick settings** (`carbonian-widget quick`: the Filter tile) and `filters.conf`.

Night light (gamma table, KMS) and the filter are independent and stack. Screenshots and recordings
(screencopy) show the filtered picture.

## Building and delivering

The patch applies to Debian's 0.20.2-1 source (`debian/patches`); version `0.20.2-1~carbonian13+3`; build
for carbonian-x86 and carbonian-pi2 (`factory/x86/wlroots-0.20/README.md`; building needs `glslang-tools` and
`hwdata` on amd64). The shell package does not depend on it. Tested on the Dell (x86, GLES2) with a local build
of 0.20.2 plus the patch over the installed library.

## Not done / to check

- **The Pi 2 (VideoCore IV, GLES2, no Vulkan)**: not tried. Check `carbonian-ctl caps` (renderer gles2), that
  `carbonian-ctl filter eink` answers `ok eink`, the picture, and the frame time with
  `touch /tmp/carbonian-debug-frames` (journal `-t carbonian-session`) with and without a filter. One matrix
  multiply per fragment should be small; direct scanout off may cost more for a fullscreen video.
- The login screen has no filter (the greeter does not read `~/.config`); the Vulkan renderer is not
  supported; a fullscreen video has not been looked at; the Dell's HDMI on the NVIDIA has not been tried.
- Ideas: a time of day like the night light (`filter auto eink 22:00 06:00`), a per-screen filter, a
  `contrast`/`brightness` pair as plain numbers instead of a matrix.
