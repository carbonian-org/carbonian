// carbonian-splash: animate the kernel boot logo (one obsidian shard per CPU) with boot progress.
//
//   carbonian-splash run      daemon, started first thing by systemd: dims the shards the
//                          kernel drew, then lights them one by one with a short fade.
//   carbonian-splash finish   called just before the login prompt: lights the rest,
//                          waits for the daemon to exit.
//   carbonian-splash logout   the reverse, on a cleared screen: the shards appear lit and go
//                          out one by one (carbonian-greet runs it after a session ends).
//   carbonian-splash dissolve fade whatever is on screen (the shell a user just left) into the
//                          console background; carbonian-greet runs it after a logout.
//   carbonian-splash shutdown the same, slower, at halt/poweroff/reboot; tty1 goes to
//                          KD_GRAPHICS and the screen is left dark.
//   carbonian-splash text     put tty1 back in text mode (after a handoff that did not happen).
//
// With the compositor login screen installed (carbonian-greeter, KMS), "finish" does not fade
// the shards: the background rises behind them, the screen stays in graphics mode and
// /run/carbonian-splash.handoff tells carbonian-shell -g to start from that very picture.
//
// Progress is time based, calibrated by the previous boot (the time from daemon start
// to "finish" is saved in /var/lib/carbonian/splash-ms); the last shard only lights on finish.
// While it runs, tty1 is put in KD_GRAPHICS so fbcon does not repaint over the shards when
// the console font or palette changes; "finish" fades them out and hands the console back.
// The shards are drawn where fbcon centres the logo: dx = (xres - (n*(w+8) - 8)) / 2,
// dy = (yres - h) / 2 (drivers/video/fbdev/core/fb_logo.c).
#include <fcntl.h>
#include <linux/fb.h>
#include <linux/kd.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <linux/tiocl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define LOGO "/usr/share/carbonian/boot-logo.ppm"
#define CALIB "/var/lib/carbonian/splash-ms"
#define PIDF "/run/carbonian-splash.pid"
#define FINF "/run/carbonian-splash.finish"
#define HANDOFF "/run/carbonian-splash.handoff"   // the login screen takes the shards over
#define GREETER "/usr/bin/carbonian-greeter"
#define GREETER_SEEN "/run/carbonian-greet/seen"   // the login screen has the display
#define GUARD_MS 15000
#define FRAME_MS 33
#define FADE_MS 350
#define HOLD_MS 250
#define OUT_MS 450
#define DIM 0.28
#define RISE_MS 450   // after the shards: black rises to the Carbonian background

static int lw, lh;
static uint8_t *logo; // lw*lh*3

static long now_ms(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1000L + t.tv_nsec / 1000000L;
}

static void sleep_ms(long ms) {
  struct timespec t = {ms / 1000, (ms % 1000) * 1000000L};
  nanosleep(&t, NULL);
}


// The shard is drawn in Carbonian's lilac (hue 266, saturation 0.51); in another palette it takes
// the accent's hue, its saturation scaled by the accent's, its brightness kept: the same crystal,
// lit in the palette's colour.
static void hsv_of(float r, float g, float b, float *h, float *s, float *v) {
  float mx = r > g ? (r > b ? r : b) : (g > b ? g : b), mn = r < g ? (r < b ? r : b) : (g < b ? g : b);
  float d = mx - mn;
  *v = mx;
  *s = mx > 0 ? d / mx : 0;
  if (d <= 0) { *h = 0; return; }
  if (mx == r) *h = (g - b) / d / 6;
  else if (mx == g) *h = ((b - r) / d + 2) / 6;
  else *h = ((r - g) / d + 4) / 6;
  if (*h < 0) *h += 1;
}

static void rgb_of(float h, float s, float v, float *r, float *g, float *b) {
  float i = (float)(int)(h * 6), f = h * 6 - i, p = v * (1 - s), q = v * (1 - f * s), t = v * (1 - (1 - f) * s);
  switch ((int)i % 6) {
  case 0: *r = v; *g = t; *b = p; break;
  case 1: *r = q; *g = v; *b = p; break;
  case 2: *r = p; *g = v; *b = t; break;
  case 3: *r = p; *g = q; *b = v; break;
  case 4: *r = t; *g = p; *b = v; break;
  default: *r = v; *g = p; *b = q; break;
  }
}

static void recolor_shard(uint8_t *px, int n, unsigned accent) {
  float ah, as, av;
  hsv_of(((accent >> 16) & 0xff) / 255.0f, ((accent >> 8) & 0xff) / 255.0f, (accent & 0xff) / 255.0f, &ah, &as, &av);
  const float lilac_h = 266.0f / 360, lilac_s = 0.514f;
  if ((ah - lilac_h) * (ah - lilac_h) < 0.0001f && (as - lilac_s) * (as - lilac_s) < 0.0004f) return;   // Carbonian's own
  for (int i = 0; i < n; i++) {
    uint8_t *p = px + i * 3;
    float h, s, v, R, G, B;
    hsv_of(p[0] / 255.0f, p[1] / 255.0f, p[2] / 255.0f, &h, &s, &v);
    if (v <= 0) continue;
    s = s * as / lilac_s;
    if (s > 1) s = 1;
    rgb_of(ah, s, v, &R, &G, &B);
    p[0] = (uint8_t)(R * 255 + 0.5f);
    p[1] = (uint8_t)(G * 255 + 0.5f);
    p[2] = (uint8_t)(B * 255 + 0.5f);
  }
}

// the chosen palette's accent (carbonian-palette), or none: the shard as drawn
static unsigned palette_accent(void) {
  FILE *f = fopen("/var/lib/carbonian/palette/palette", "r");
  unsigned v = 0x9cc48a;
  if (f) {
    char line[128];
    unsigned c;
    while (fgets(line, sizeof line, f)) {
      if (sscanf(line, "color5=#%x", &c) == 1) v = c;
    }
    fclose(f);
  }
  return v;
}

static int load_logo(void) {
  FILE *f = fopen(LOGO, "r");
  if (!f) return -1;
  char m[3] = {0};
  int max;
  if (fscanf(f, "%2s %d %d %d", m, &lw, &lh, &max) != 4 || strcmp(m, "P3")) { fclose(f); return -1; }
  logo = malloc((size_t)lw * lh * 3);
  for (int i = 0; i < lw * lh * 3; i++) {
    int v;
    if (fscanf(f, "%d", &v) != 1) { fclose(f); return -1; }
    logo[i] = (uint8_t)v;
  }
  fclose(f);
  recolor_shard(logo, lw * lh, palette_accent());
  return 0;
}

struct fb {
  uint8_t *mem;
  struct fb_var_screeninfo v;
  struct fb_fix_screeninfo x;
  int dx, dy, n;
};

static int fb_open(struct fb *fb) {
  int fd = open("/dev/fb0", O_RDWR);
  if (fd < 0) return -1;
  if (ioctl(fd, FBIOGET_VSCREENINFO, &fb->v) || ioctl(fd, FBIOGET_FSCREENINFO, &fb->x) ||
      fb->v.bits_per_pixel != 32) { close(fd); return -1; }
  fb->mem = mmap(NULL, fb->x.smem_len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
  close(fd);
  if (fb->mem == MAP_FAILED) return -1;
  fb->n = (int)sysconf(_SC_NPROCESSORS_CONF);
  if (fb->n < 1) fb->n = 1;
  fb->dx = ((int)fb->v.xres - (fb->n * (lw + 8) - 8)) / 2;
  fb->dy = ((int)fb->v.yres - lh) / 2;
  return fb->dx >= 0 && fb->dy >= 0 ? 0 : -1;
}

// Other screens: a laptop's HDMI on its second GPU has a framebuffer of its own (/dev/fb1,
// nouveau's) that no console draws on: it shows whatever was in its memory (coloured noise)
// whenever no compositor drives that screen, at boot, between the login screen and the session,
// at shutdown. Every frame drawn on the console's framebuffer is mirrored there: the background
// colour, and the shards' row in the middle.
#define EXTRA_FBS 3
static struct fb extras[EXTRA_FBS];
static bool extra_open[EXTRA_FBS];
static uint32_t extra_bg[EXTRA_FBS];
static long extra_scanned;

static int fb_open_path(struct fb *fb, const char *path) {
  int fd = open(path, O_RDWR);
  if (fd < 0) return -1;
  if (ioctl(fd, FBIOGET_VSCREENINFO, &fb->v) || ioctl(fd, FBIOGET_FSCREENINFO, &fb->x) ||
      fb->v.bits_per_pixel != 32) { close(fd); return -1; }
  fb->mem = mmap(NULL, fb->x.smem_len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
  close(fd);
  return fb->mem == MAP_FAILED ? -1 : 0;
}

static void extra_fill(struct fb *e, uint32_t px) {
  for (uint32_t y = 0; y < e->v.yres; y++) {
    uint32_t *row = (uint32_t *)(e->mem + (size_t)y * e->x.line_length);
    for (uint32_t x = 0; x < e->v.xres; x++) row[x] = px;
  }
}

// shards: false leaves only the background (the login screen has the main screen)
static void mirror_to(struct fb *fb, bool shards) {
  long now = now_ms();
  if (now - extra_scanned > 250) {   // a GPU driver loads later in the boot: look again now and then
    extra_scanned = now;
    for (int i = 0; i < EXTRA_FBS; i++) {
      if (extra_open[i]) continue;
      char path[16];
      snprintf(path, sizeof path, "/dev/fb%d", i + 1);
      if (access(path, F_OK) == 0 && fb_open_path(&extras[i], path) == 0) {
        extra_open[i] = true;
        extra_bg[i] = 0xdeadbeef;   // filled below
      }
    }
  }
  uint32_t bg = ((uint32_t *)(fb->mem + (size_t)(fb->v.yres - 1) * fb->x.line_length))[0];
  int x1 = fb->dx + fb->n * (lw + 8) - 8, w = x1 - fb->dx;
  for (int i = 0; i < EXTRA_FBS; i++) {
    if (!extra_open[i]) continue;
    struct fb *e = &extras[i];
    if (extra_bg[i] != bg) {
      extra_fill(e, bg);
      extra_bg[i] = bg;
    }
    int ex = ((int)e->v.xres - w) / 2, ey = ((int)e->v.yres - lh) / 2;
    if (ex < 0 || ey < 0) continue;
    for (int y = 0; y < lh; y++) {
      uint32_t *dst = (uint32_t *)(e->mem + (size_t)(ey + y) * e->x.line_length) + ex;
      if (shards) {
        const uint32_t *src = (const uint32_t *)(fb->mem + (size_t)(fb->dy + y) * fb->x.line_length) + fb->dx;
        memcpy(dst, src, (size_t)w * 4);
      } else {
        for (int x = 0; x < w; x++) dst[x] = bg;
      }
    }
  }
}

static void mirror(struct fb *fb) { mirror_to(fb, true); }

// level: 0 = dim, 1 = fully lit
// The logo sits on black; composite it over the current console background (the Carbonian
// palette turns it dark purple mid-boot) with a per-channel max, so no black boxes.
static void draw(struct fb *fb, int shard, double level, double out) {
  double k = (DIM + (1.0 - DIM) * level) * (1.0 - out);
  int x0 = fb->dx + shard * (lw + 8);
  uint32_t bgp = ((uint32_t *)(fb->mem + (size_t)(fb->dy + lh / 2) * fb->x.line_length))[fb->dx > 4 ? fb->dx - 4 : 0];
  uint32_t br = (bgp >> fb->v.red.offset) & 0xff, bg_ = (bgp >> fb->v.green.offset) & 0xff,
           bb = (bgp >> fb->v.blue.offset) & 0xff;
  for (int y = 0; y < lh; y++) {
    uint32_t *row = (uint32_t *)(fb->mem + (size_t)(fb->dy + y) * fb->x.line_length) + x0;
    for (int x = 0; x < lw; x++) {
      const uint8_t *p = logo + (y * lw + x) * 3;
      uint32_t r = (uint32_t)(p[0] * k), g = (uint32_t)(p[1] * k), b = (uint32_t)(p[2] * k);
      if (r < br) r = br;
      if (g < bg_) g = bg_;
      if (b < bb) b = bb;
      row[x] = (r << fb->v.red.offset) | (g << fb->v.green.offset) | (b << fb->v.blue.offset);
    }
  }
}

// paint the whole screen with the console background, taken from the bottom-left pixel
// (the console was just cleared, or is a login screen: that corner is always background)
static void fill_bg(struct fb *fb) {
  uint32_t px = ((uint32_t *)(fb->mem + (size_t)(fb->v.yres - 1) * fb->x.line_length))[0];
  for (uint32_t y = 0; y < fb->v.yres; y++) {
    uint32_t *row = (uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
    for (uint32_t x = 0; x < fb->v.xres; x++) row[x] = px;
  }
}

static void console_mode(int mode);

// lights out: fade the shards in lit, put them out last to first, fade to the background
static int outro(long stagger, int graphics) {
  struct fb fb;
  if (load_logo() || fb_open(&fb)) return 0;
  // the console's text goes first: tty1 still holds the boot's messages, and anything that
  // repaints the console after the shards (the kernel on its way to reboot) showed them again
  int tty = open("/dev/tty1", O_WRONLY | O_NOCTTY);
  if (tty >= 0) {
    static const char cls[] = "\033[H\033[2J\033[3J\033[?25l";
    if (write(tty, cls, sizeof cls - 1) < 0) { /* nothing to undo */ }
    if (graphics) {   // the shutdown: what the kernel still says goes to tty12, out of sight
      char redirect[2] = {TIOCL_SETKMSGREDIRECT, 12};
      if (ioctl(tty, TIOCLINUX, redirect) < 0) { /* an old kernel: the lines may show */ }
    }
    close(tty);
  }
  if (graphics) console_mode(KD_GRAPHICS);
  fill_bg(&fb);
  const long in = 250, hold = 200, off = 300, gap = 150, fadeout = 400;
  long t0 = now_ms(), last_off = in + hold + (fb.n - 1) * stagger + off;
  for (;;) {
    long t = now_ms() - t0;
    double out = t < in ? 1.0 - (double)t / in : 0;
    if (t > last_off + gap) out = (double)(t - last_off - gap) / fadeout;
    if (out > 1) out = 1;
    for (int i = 0; i < fb.n; i++) {
      long start = in + hold + (fb.n - 1 - i) * stagger;  // the last shard goes out first
      double lv = t < start ? 1 : 1 - (double)(t - start) / off;
      if (lv < 0) lv = 0;
      draw(&fb, i, lv, out);
    }
    mirror(&fb);
    if (t > last_off + gap + fadeout) break;
    sleep_ms(FRAME_MS);
  }
  return 0;
}

// console background: palette entry 0 of the chosen palette (carbonian-palette), else Carbonian's,
// else black
static uint32_t bg_pixel(struct fb *fb) {
  unsigned r = 0, g = 0, b = 0;
  FILE *f = fopen("/var/lib/carbonian/palette/vtrgb", "r");
  if (f == NULL) f = fopen("/usr/share/carbonian/theme/vtrgb", "r");
  if (f) {  // three lines (red, green, blue) of 16 comma-separated values: take the first of each
    char line[256];
    unsigned *c[3] = {&r, &g, &b};
    for (int i = 0; i < 3 && fgets(line, sizeof line, f); i++) sscanf(line, "%u", c[i]);
    fclose(f);
  }
  return (r << fb->v.red.offset) | (g << fb->v.green.offset) | (b << fb->v.blue.offset);
}

// blend every non-background pixel towards the background over DISSOLVE_MS
#define DISSOLVE_MS 380
static int dissolve(void) {
  struct fb fb;
  if (load_logo() || fb_open(&fb)) return 0;
  uint32_t bg = bg_pixel(&fb);
  size_t w = fb.v.xres, h = fb.v.yres, cap = 1 << 16, n = 0;
  uint32_t *idx = malloc(cap * sizeof *idx), *orig = malloc(cap * sizeof *orig);
  for (size_t y = 0; y < h; y++) {
    uint32_t *row = (uint32_t *)(fb.mem + y * fb.x.line_length);
    for (size_t x = 0; x < w; x++) {
      if ((row[x] & 0xffffff) == (bg & 0xffffff)) continue;
      if (n == cap) {
        cap *= 2;
        idx = realloc(idx, cap * sizeof *idx);
        orig = realloc(orig, cap * sizeof *orig);
      }
      idx[n] = (uint32_t)(y * (fb.x.line_length / 4) + x);
      orig[n++] = row[x];
    }
  }
  uint32_t *px = (uint32_t *)fb.mem;
  int ro = fb.v.red.offset, go = fb.v.green.offset, bo = fb.v.blue.offset;
  int br = (bg >> ro) & 0xff, bgg = (bg >> go) & 0xff, bb = (bg >> bo) & 0xff;
  long t0 = now_ms();
  for (;;) {
    double k = 1.0 - (double)(now_ms() - t0) / DISSOLVE_MS;  // 1 -> 0
    if (k < 0) k = 0;
    k = k * k;                                              // ease out
    for (size_t i = 0; i < n; i++) {
      uint32_t o = orig[i];
      int r = br + (int)((((int)(o >> ro) & 0xff) - br) * k);
      int g = bgg + (int)((((int)(o >> go) & 0xff) - bgg) * k);
      int b = bb + (int)((((int)(o >> bo) & 0xff) - bb) * k);
      px[idx[i]] = ((uint32_t)r << ro) | ((uint32_t)g << go) | ((uint32_t)b << bo);
    }
    if (k <= 0) break;
    mirror(&fb);
    sleep_ms(FRAME_MS);
  }
  free(idx);
  free(orig);
  return 0;
}

static long read_calib(void) {
  FILE *f = fopen(CALIB, "r");
  long ms = 0;
  if (f) { if (fscanf(f, "%ld", &ms) != 1) ms = 0; fclose(f); }
  return ms >= 1000 && ms <= 120000 ? ms : 7000;
}

static void console_mode(int mode) {
  int fd = open("/dev/tty1", O_RDWR | O_NOCTTY);
  if (fd < 0) return;
  ioctl(fd, KDSETMODE, mode);
  close(fd);
}

static void save_calib(long ms) {
  FILE *f = fopen(CALIB ".tmp", "w");
  if (!f) return;
  fprintf(f, "%ld\n", ms);
  fclose(f);
  rename(CALIB ".tmp", CALIB);
}

static uint32_t bg_pixel(struct fb *fb);

// The boot runs on black (the Carbonian palette is not set yet); the console and the login
// screen after it are on the Carbonian background. Fade the whole screen from one to the other,
// so handing the console back is not a cut.
static void rise(struct fb *fb) {
  uint32_t from = ((uint32_t *)(fb->mem + (size_t)(fb->v.yres - 1) * fb->x.line_length))[0];
  uint32_t to = bg_pixel(fb);
  if ((from & 0xffffff) == (to & 0xffffff)) return;
  int ro = fb->v.red.offset, go = fb->v.green.offset, bo = fb->v.blue.offset;
  long t0 = now_ms();
  for (;;) {
    double k = (double)(now_ms() - t0) / RISE_MS;
    if (k > 1) k = 1;
    k = k * k * (3 - 2 * k);
    uint32_t c = 0;
    for (int i = 0; i < 3; i++) {
      int o = i == 0 ? ro : i == 1 ? go : bo;
      int a = (from >> o) & 0xff, b = (to >> o) & 0xff;
      c |= (uint32_t)(a + (b - a) * k) << o;
    }
    for (uint32_t y = 0; y < fb->v.yres; y++) {
      uint32_t *row = (uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
      for (uint32_t x = 0; x < fb->v.xres; x++) row[x] = c;
    }
    if (k >= 1) break;
    mirror(fb);
    sleep_ms(FRAME_MS);
  }
}

// The handoff: the background rises from black to the Carbonian colour behind the lit shards,
// and the screen is left like that, in graphics mode, for the login screen (carbonian-shell -g)
// to take over with the very same picture and dissolve the shards into its banner.
static void rise_behind(struct fb *fb) {
  uint32_t from = ((uint32_t *)(fb->mem + (size_t)(fb->v.yres - 1) * fb->x.line_length))[0];
  uint32_t to = bg_pixel(fb);
  int ro = fb->v.red.offset, go = fb->v.green.offset, bo = fb->v.blue.offset;
  long t0 = now_ms();
  for (;;) {
    double k = (double)(now_ms() - t0) / RISE_MS;
    if (k > 1) k = 1;
    k = k * k * (3 - 2 * k);
    uint32_t c = 0;
    for (int i = 0; i < 3; i++) {
      int o = i == 0 ? ro : i == 1 ? go : bo;
      int a = (from >> o) & 0xff, b = (to >> o) & 0xff;
      c |= (uint32_t)(a + (b - a) * k) << o;
    }
    for (uint32_t y = 0; y < fb->v.yres; y++) {
      uint32_t *row = (uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
      for (uint32_t x = 0; x < fb->v.xres; x++) row[x] = c;
    }
    for (int i = 0; i < fb->n && i < 64; i++) draw(fb, i, 1, 0);   // lit, over the new colour
    if (k >= 1) break;
    mirror(fb);
    sleep_ms(FRAME_MS);
  }
}

static int console_get_mode(void) {
  int fd = open("/dev/tty1", O_RDONLY | O_NOCTTY), mode = KD_TEXT;
  if (fd < 0) return -1;
  if (ioctl(fd, KDGETMODE, &mode)) mode = -1;
  close(fd);
  return mode;
}

// Hold the handoff picture until the login screen has the display: greetd puts tty1 back in
// text mode while it prepares the terminal (fbcon then repaints an empty console), so put it
// back in graphics mode and repaint the shards at once, as often as needed.
static void guard(struct fb *fb) {
  long until = now_ms() + GUARD_MS;
  while (now_ms() < until && access(GREETER_SEEN, F_OK) != 0) {
    if (console_get_mode() == KD_TEXT) {
      long seen_at = now_ms();
      // fbcon has just repainted the empty console in the background colour (palette entry
      // 0): only the shards need drawing again, a small area, and at once; then graphics mode
      // to keep them (that ioctl is the slow part: ~50 ms on a Pi 2)
      for (int i = 0; i < fb->n && i < 64; i++) draw(fb, i, 1, 0);
      long drawn = now_ms() - seen_at;
      console_mode(KD_GRAPHICS);
      // fbcon's repaint can land after that first drawing (it runs while the mode changes):
      // once in graphics mode nothing paints over us, so the background and the shards again
      uint32_t c = bg_pixel(fb);
      for (uint32_t y = 0; y < fb->v.yres; y++) {
        uint32_t *row = (uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
        for (uint32_t x = 0; x < fb->v.xres; x++) row[x] = c;
      }
      for (int i = 0; i < fb->n && i < 64; i++) draw(fb, i, 1, 0);
      fprintf(stderr, "carbonian-splash: tty1 back in text mode; shards back in %ld ms, graphics mode in %ld ms\n",
              drawn, now_ms() - seen_at);
    }
    mirror(fb);   // the other screens: the boot's last picture until the login screen has the display
    sleep_ms(10);
  }
  mirror_to(fb, false);   // the login screen is on the main screen: the others its background
  // the shards leave the console's framebuffer too: the login screen has the display now, and
  // whenever the console shows again (between the login screen and the session, at a logout)
  // it showed this picture, the boot's gems after the login. The background only.
  uint32_t c = bg_pixel(fb);
  for (uint32_t y = 0; y < fb->v.yres; y++) {
    uint32_t *row = (uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
    for (uint32_t x = 0; x < fb->v.xres; x++) row[x] = c;
  }
}

// a login screen that can take the shards over: carbonian-greeter and a KMS display
static int can_handoff(void) {
  return access(GREETER, X_OK) == 0 && access("/dev/dri/card0", F_OK) == 0;
}

// Clear the screen around the shards' row: a warm reboot can leave the previous boot's last
// screen in video memory (a VM always does), and the kernel may have printed over the firmware
// console before we started (a BIOS's machine-check reports, for one: they pass loglevel=3).
// Black everywhere but the shards' row, where the kernel may have drawn its logo already, so
// nothing there blinks. The console's text goes too, or fbcon would paint it back the next time
// tty1 is in text mode (greetd does that before the login screen has the display).
static void clear_around(struct fb *fb) {
  int fd = open("/dev/tty1", O_WRONLY | O_NOCTTY);
  if (fd >= 0) {
    static const char cls[] = "\033[H\033[2J\033[3J";
    if (write(fd, cls, sizeof cls - 1) < 0) { /* nothing to undo */ }
    close(fd);
  }
  int x1 = fb->dx + fb->n * (lw + 8) - 8;
  for (uint32_t y = 0; y < fb->v.yres; y++) {
    uint32_t *row = (uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
    int band = (int)y >= fb->dy && (int)y < fb->dy + lh;
    for (uint32_t x = 0; x < fb->v.xres; x++)
      if (!band || (int)x < fb->dx || (int)x >= x1) row[x] = 0;
  }
}

static uint32_t bg_pixel(struct fb *fb);

// the screen in one colour; the background on its way from black (the kernel's) to the
// palette's, a = 0..1
#define BG_FADE_MS 300
static void fill_color(struct fb *fb, uint32_t c) {
  for (uint32_t y = 0; y < fb->v.yres; y++) {
    uint32_t *row = (uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
    for (uint32_t x = 0; x < fb->v.xres; x++) row[x] = c;
  }
}
static uint32_t bg_from_black(struct fb *fb, uint32_t bg, double a) {
  if (a > 1) a = 1;
  uint32_t r = (uint32_t)(((bg >> fb->v.red.offset) & 0xff) * a), g = (uint32_t)(((bg >> fb->v.green.offset) & 0xff) * a),
           b = (uint32_t)(((bg >> fb->v.blue.offset) & 0xff) * a);
  return (r << fb->v.red.offset) | (g << fb->v.green.offset) | (b << fb->v.blue.offset);
}

// the picture the firmware left on the screen, if any (not all black): a copy, to fade from
static uint32_t *inherited_picture(struct fb *fb) {
  size_t n = (size_t)fb->v.xres * fb->v.yres;
  uint32_t *copy = malloc(n * 4);
  if (copy == NULL) return NULL;
  size_t lit = 0;
  for (uint32_t y = 0; y < fb->v.yres; y++) {
    const uint32_t *row = (const uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
    for (uint32_t x = 0; x < fb->v.xres; x++) {
      uint32_t c = row[x];
      copy[(size_t)y * fb->v.xres + x] = c;
      if ((c & 0xffffff) != 0) lit++;
    }
  }
  if (lit < n / 1000) {   // black (a stray pixel or two is not a picture)
    free(copy);
    return NULL;
  }
  return copy;
}

// the inherited picture towards the background, a = 0..1, the whole screen
static void fade_picture(struct fb *fb, const uint32_t *from, uint32_t bg, double a) {
  if (a > 1) a = 1;
  unsigned ro = fb->v.red.offset, go = fb->v.green.offset, bo = fb->v.blue.offset;
  int k = (int)(a * 256);
  int br = (bg >> ro) & 0xff, bgr = (bg >> go) & 0xff, bb = (bg >> bo) & 0xff;
  for (uint32_t y = 0; y < fb->v.yres; y++) {
    uint32_t *row = (uint32_t *)(fb->mem + (size_t)y * fb->x.line_length);
    const uint32_t *src = from + (size_t)y * fb->v.xres;
    for (uint32_t x = 0; x < fb->v.xres; x++) {
      uint32_t c = src[x];
      int r = (c >> ro) & 0xff, g = (c >> go) & 0xff, b = (c >> bo) & 0xff;
      r += ((br - r) * k) >> 8; g += ((bgr - g) * k) >> 8; b += ((bb - b) * k) >> 8;
      row[x] = ((uint32_t)r << ro) | ((uint32_t)g << go) | ((uint32_t)b << bo);
    }
  }
}

#define INHERIT_FADE_MS 900

static int run(void) {
  struct fb fb;
  if (load_logo() || fb_open(&fb)) return 0; // no framebuffer or logo: nothing to animate
  FILE *pf = fopen(PIDF, "w");
  if (pf) { fprintf(pf, "%d\n", getpid()); fclose(pf); }
  unlink(FINF);
  console_mode(KD_GRAPHICS);
  uint32_t *inherited = inherited_picture(&fb);   // the vendor's logo, kept by the kernel
  if (inherited == NULL) clear_around(&fb);        // else: no clearing, no text to tty1
  uint32_t bg_target = bg_pixel(&fb);
  int bg_done = 0;

  long t0 = now_ms(), expect = read_calib();
  long lit_at[64];
  for (int i = 0; i < fb.n && i < 64; i++) lit_at[i] = -1;
  long finish_at = -1;

  for (;;) {
    long t = now_ms(), el = t - t0;
    if (finish_at < 0 && access(FINF, F_OK) == 0) finish_at = t;
    int want = finish_at >= 0 ? fb.n : (int)(el * fb.n / expect);
    if (finish_at < 0 && want > fb.n - 1) want = fb.n - 1; // the last one waits for "finish"
    for (int i = 0; i < want && i < 64; i++)
      if (lit_at[i] < 0) lit_at[i] = t;

    // after finish: fade in the rest, hold, then fade everything out to the background (or,
    // with a login screen to hand over to, keep them lit: see rise_behind)
    int handoff = finish_at >= 0 && can_handoff();
    double out = 0;
    if (finish_at >= 0 && t - finish_at > FADE_MS + HOLD_MS) {
      if (handoff) break;
      out = (double)(t - finish_at - FADE_MS - HOLD_MS) / OUT_MS;
    }
    if (out > 1) out = 1;
    // the background: from the kernel's black to the palette's, under the shards (they are drawn
    // over it just below). The console repaints in that colour later: then nothing changes.
    if (!bg_done && inherited != NULL) {   // the firmware's picture into the background
      double a = (double)(t - t0) / INHERIT_FADE_MS;
      fade_picture(&fb, inherited, bg_target, a);
      if (a >= 1) {
        bg_done = 1;
        free(inherited);
        inherited = NULL;
      }
    } else if (!bg_done) {
      double a = (double)(t - t0) / BG_FADE_MS;
      fill_color(&fb, bg_from_black(&fb, bg_target, a));
      bg_done = a >= 1;
    }
    // over the vendor's logo the shards wait: they light on the background, once the logo has
    // mostly faded (their row crosses the logo's middle)
    int over_logo = inherited != NULL && (t - t0) < INHERIT_FADE_MS * 6 / 10;
    for (int i = 0; i < fb.n && i < 64 && !over_logo; i++) {
      double lv = lit_at[i] < 0 ? 0 : (double)(t - lit_at[i]) / FADE_MS;
      if (lv > 1) lv = 1;
      draw(&fb, i, lv, out);
    }
    if (out >= 1) break;
    mirror(&fb);
    sleep_ms(FRAME_MS);
  }
  if (can_handoff()) {
    rise_behind(&fb);
    FILE *h = fopen(HANDOFF, "w");   // the login screen draws the same picture and goes on
    if (h) fclose(h);
    save_calib(finish_at - t0);
    unlink(FINF);
    unlink(PIDF);                    // "finish" returns now; we stay on guard
    guard(&fb);
    return 0;
  }
  rise(&fb);
  console_mode(KD_TEXT);
  save_calib(finish_at - t0);
  unlink(FINF);
  unlink(PIDF);
  return 0;
}

static int finish(void) {
  if (access(PIDF, F_OK)) return 0;
  FILE *f = fopen(FINF, "w");
  if (f) fclose(f);
  for (int i = 0; i < 100 && access(PIDF, F_OK) == 0; i++) sleep_ms(20); // at most 2 s
  console_mode(KD_TEXT); // never leave the login console in graphics mode
  return 0;
}

int main(int argc, char **argv) {
  if (argc == 2 && !strcmp(argv[1], "run")) return run();
  if (argc == 2 && !strcmp(argv[1], "finish")) return finish();
  if (argc == 2 && !strcmp(argv[1], "logout")) return outro(160, 0);
  if (argc == 2 && !strcmp(argv[1], "dissolve")) return dissolve();
  if (argc == 2 && !strcmp(argv[1], "shutdown")) return outro(320, 1);
  if (argc == 2 && !strcmp(argv[1], "text")) { console_mode(KD_TEXT); return 0; }
  fprintf(stderr, "usage: carbonian-splash run|finish|logout|dissolve|shutdown|text\n");
  return 2;
}
