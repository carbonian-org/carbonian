// fbrec: record /dev/fb0 to a file for making a video of the console (boot, login, shell).
// Usage: fbrec OUT SECONDS [FPS] [THREADS]      (defaults: 30 fps, 2 threads)
//
// Each frame: half resolution RGB24, run-length encoded (count, r, g, b), stored as
//   u32 ms-since-start, u32 width, u32 height, u32 encoded length, data
// Identical consecutive frames are skipped (the timestamp keeps playback real-time).
// Stops after SECONDS or when /run/fbrec.stop exists.
//
// Speed: the framebuffer is slow to read with scattered 32-bit loads (~62 ms for every other
// pixel of a 1080p screen on a Pi 2). Copying whole rows with memcpy and splitting the rows
// between threads brings that to ~8 ms; downsampling and RLE then run on cached memory.
// Two threads leave two cores for whatever is being recorded.
#include <fcntl.h>
#include <linux/fb.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define MAXT 4

static struct fb_var_screeninfo v;
static struct fb_fix_screeninfo x;
static uint8_t *fb;
static uint32_t w, h;            // output size (half of the screen)

struct part {
  pthread_t th;
  uint32_t y0, y1;               // output rows [y0, y1)
  uint8_t *row;                  // cached copy of one screen row
  uint8_t *cur, *prev;           // this part's RGB pixels, current and previous frame
  uint8_t *rle;                  // encoded output
  size_t rle_len;
  int changed;
};

static long now_ms(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1000L + t.tv_nsec / 1000000L;
}

// runs of up to 255 identical pixels as 4 bytes (count, r, g, b)
static size_t rle(const uint8_t *in, size_t npix, uint8_t *out) {
  size_t o = 0;
  for (size_t i = 0; i < npix;) {
    size_t j = i + 1;
    while (j < npix && j - i < 255 && !memcmp(in + j * 3, in + i * 3, 3)) j++;
    out[o++] = (uint8_t)(j - i);
    memcpy(out + o, in + i * 3, 3);
    o += 3;
    i = j;
  }
  return o;
}

static void *grab(void *arg) {
  struct part *p = arg;
  uint8_t *d = p->cur;
  for (uint32_t y = p->y0; y < p->y1; y++) {
    memcpy(p->row, fb + (size_t)y * 2 * x.line_length, v.xres * 4);  // burst read, one row
    const uint32_t *s = (const uint32_t *)p->row;
    for (uint32_t i = 0; i < w; i++) {
      uint32_t px = s[i * 2];
      *d++ = px >> v.red.offset;
      *d++ = px >> v.green.offset;
      *d++ = px >> v.blue.offset;
    }
  }
  size_t n = (size_t)(p->y1 - p->y0) * w * 3;
  p->changed = memcmp(p->cur, p->prev, n) != 0;
  p->rle_len = rle(p->cur, (size_t)(p->y1 - p->y0) * w, p->rle);
  return NULL;
}

int main(int argc, char **argv) {
  if (argc < 3) { fprintf(stderr, "usage: fbrec OUT SECONDS [FPS] [THREADS]\n"); return 2; }
  int fps = argc > 3 ? atoi(argv[3]) : 30, nt = argc > 4 ? atoi(argv[4]) : 2;
  if (fps < 1) fps = 30;
  if (nt < 1 || nt > MAXT) nt = 2;
  int fd = open("/dev/fb0", O_RDONLY);
  if (fd < 0 || ioctl(fd, FBIOGET_VSCREENINFO, &v) || ioctl(fd, FBIOGET_FSCREENINFO, &x) ||
      v.bits_per_pixel != 32) { perror("fb0"); return 1; }
  fb = mmap(NULL, x.smem_len, PROT_READ, MAP_SHARED, fd, 0);
  if (fb == MAP_FAILED) { perror("mmap"); return 1; }
  FILE *o = fopen(argv[1], "wb");
  if (!o) { perror(argv[1]); return 1; }
  w = v.xres / 2; h = v.yres / 2;

  struct part parts[MAXT];
  for (int i = 0; i < nt; i++) {
    struct part *p = &parts[i];
    p->y0 = h * i / nt; p->y1 = h * (i + 1) / nt;
    size_t n = (size_t)(p->y1 - p->y0) * w * 3;
    p->row = malloc(v.xres * 4);
    p->cur = malloc(n); p->prev = calloc(1, n);
    p->rle = malloc((size_t)(p->y1 - p->y0) * w * 4);
  }

  long t0 = now_ms(), limit = atol(argv[2]) * 1000L, period = 1000 / fps, next = 0, busy = 0;
  int frames = 0, kept = 0;
  while (now_ms() - t0 < limit && access("/run/fbrec.stop", F_OK) != 0) {
    long t = now_ms() - t0;
    for (int i = 0; i < nt; i++) pthread_create(&parts[i].th, NULL, grab, &parts[i]);
    int changed = 0;
    size_t total = 0;
    for (int i = 0; i < nt; i++) {
      pthread_join(parts[i].th, NULL);
      changed |= parts[i].changed;
      total += parts[i].rle_len;
    }
    frames++;
    if (frames == 1 || changed) {
      uint32_t hdr[4] = {(uint32_t)t, w, h, (uint32_t)total};
      fwrite(hdr, sizeof hdr, 1, o);
      for (int i = 0; i < nt; i++) fwrite(parts[i].rle, 1, parts[i].rle_len, o);
      fflush(o);
      kept++;
    }
    for (int i = 0; i < nt; i++) { uint8_t *s = parts[i].prev; parts[i].prev = parts[i].cur; parts[i].cur = s; }
    long done = now_ms() - t0;
    busy += done - t;
    next += period;
    if (next < done) next = done;                // fell behind: no catch-up burst
    if (next > done) usleep((next - done) * 1000);
  }
  uint32_t end[4] = {(uint32_t)(now_ms() - t0), 0, 0, 0};
  fwrite(end, sizeof end, 1, o);
  fclose(o);
  long el = now_ms() - t0;
  fprintf(stderr, "fbrec: %d frames in %.1f s (%.1f fps), %d stored, %.1f ms of work per frame\n",
          frames, el / 1000.0, frames * 1000.0 / (el ? el : 1), kept, frames ? (double)busy / frames : 0);
  return 0;
}
