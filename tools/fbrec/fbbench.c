// fbbench: how fast can we read /dev/fb0 on this Pi? (uncached framebuffer memory)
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

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec + t.tv_nsec / 1e9;
}

static uint8_t *fb, *buf;
static struct fb_var_screeninfo v;
static struct fb_fix_screeninfo x;

struct job { int y0, y1, step; };
static void *copy_rows(void *a) {
  struct job *j = a;
  for (int y = j->y0; y < j->y1; y += j->step)
    memcpy(buf + (size_t)y * x.line_length, fb + (size_t)y * x.line_length, x.line_length);
  return NULL;
}

static double run(int threads, int step, int reps) {
  double t0 = now();
  for (int r = 0; r < reps; r++) {
    pthread_t th[8];
    struct job j[8];
    int rows = v.yres / threads;
    for (int i = 0; i < threads; i++) {
      j[i] = (struct job){i * rows - (i * rows) % step, (i + 1) * rows, step};
      pthread_create(&th[i], NULL, copy_rows, &j[i]);
    }
    for (int i = 0; i < threads; i++) pthread_join(th[i], NULL);
  }
  return (now() - t0) / reps * 1000;
}

int main(void) {
  int fd = open("/dev/fb0", O_RDONLY);
  ioctl(fd, FBIOGET_VSCREENINFO, &v);
  ioctl(fd, FBIOGET_FSCREENINFO, &x);
  fb = mmap(NULL, x.smem_len, PROT_READ, MAP_SHARED, fd, 0);
  buf = malloc(x.smem_len);
  // the current fbrec loop: every other pixel of every other row, 32-bit loads
  double t0 = now();
  volatile uint32_t sink = 0;
  for (int r = 0; r < 5; r++)
    for (unsigned y = 0; y < v.yres; y += 2) {
      const uint32_t *row = (const uint32_t *)(fb + (size_t)y * x.line_length);
      for (unsigned i = 0; i < v.xres; i += 2) sink += row[i];
    }
  printf("strided 32-bit loads, half res: %.1f ms/frame\n", (now() - t0) / 5 * 1000);
  printf("memcpy full rows, all rows,   1 thread : %.1f ms\n", run(1, 1, 5));
  printf("memcpy full rows, every 2nd,  1 thread : %.1f ms\n", run(1, 2, 5));
  printf("memcpy full rows, every 2nd,  4 threads: %.1f ms\n", run(4, 2, 5));
  printf("memcpy full rows, every 4th,  4 threads: %.1f ms\n", run(4, 4, 5));
  // cached-side work: downsample + RLE estimate from the copied buffer
  t0 = now();
  for (int r = 0; r < 5; r++)
    for (unsigned y = 0; y < v.yres; y += 2) {
      const uint32_t *row = (const uint32_t *)(buf + (size_t)y * x.line_length);
      for (unsigned i = 0; i < v.xres; i += 2) sink += row[i];
    }
  printf("downsample from cached copy: %.1f ms\n", (now() - t0) / 5 * 1000);
  return 0;
}
