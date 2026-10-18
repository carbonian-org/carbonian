// carbonian-cast: stream the screen to a PC for live viewing and recording (Carbonian dev tool).
//
//   carbonian-cast [-s auto|fb|wl] [-f fps] [-p port] [-b buffer] [-o file] [-t seconds] [-1]
//
// Sources: fb = /dev/fb0 (Linux console, boot animations), wl = the compositor through
// wlr-screencopy (an carbonian-shell session), auto = fb, switching to the compositor of the
// active session while one runs (root: it looks for /run/user/*/wayland-0) and back.
// Frames are taken at half resolution and cut into tiles; only tiles that changed since the
// last frame are sent, run-length encoded.
//   -p port    listen for one viewer at a time (cast-view on the PC)
//   -b file    also keep everything in this file from the start (e.g. /run, from early boot):
//              a viewer that connects first receives the buffer, then the live stream; so a
//              recording can start before the network is up. The buffer lives in RAM, so it
//              is bounded: at most BUF_MAX bytes, and it is dropped once a viewer has it (the
//              PC keeps the history; later viewers start from the current screen)
//   -o file    write the stream to a file only
//
// Keyboard: a viewer may send key events back, 4 bytes each: 'K' | u16 evdev code | u8 value
// (1 press, 0 release). They are played through a uinput keyboard ("carbonian-cast keyboard"),
// so the Pi sees a real keyboard: console, login, carbonian-shell, VT switching. No
// authentication: anyone who can reach the port can type. A dev tool; keep it off otherwise.
//
// Stream: "OBCAST1\n", then per frame:
//   u32 'OBFR' | u32 t_ms | u16 width | u16 height | u16 ntiles | u32 reserved
//   ntiles x ( u16 x | u16 y | u16 w | u16 h | u32 len | len bytes of RLE (count,r,g,b) )
// A viewer that connects gets a full frame first. All little endian.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <getopt.h>
#include <linux/fb.h>
#include <linux/uinput.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>
#include "wlr-screencopy-unstable-v1-client-protocol.h"

#define TILE_W 64
#define TILE_H 32
#define BUF_MAX (32L << 20)   // boot buffer cap

static uint32_t W, H;                // output frame size (half of the screen)
static uint8_t *cur, *prev;          // RGB24 frames
static volatile sig_atomic_t stop;

static long now_ms(void) {
	struct timespec t;
	clock_gettime(CLOCK_MONOTONIC, &t);
	return t.tv_sec * 1000L + t.tv_nsec / 1000000L;
}

// ---- framebuffer source ----

static struct { uint8_t *mem; struct fb_var_screeninfo v; struct fb_fix_screeninfo x; uint8_t *row; } fb;

static int fb_open(void) {
	int fd = open("/dev/fb0", O_RDONLY);
	if (fd < 0 || ioctl(fd, FBIOGET_VSCREENINFO, &fb.v) || ioctl(fd, FBIOGET_FSCREENINFO, &fb.x) ||
	    fb.v.bits_per_pixel != 32) { perror("fb0 (32 bpp)"); return -1; }
	fb.mem = mmap(NULL, fb.x.smem_len, PROT_READ, MAP_SHARED, fd, 0);
	close(fd);
	if (fb.mem == MAP_FAILED) return -1;
	fb.row = malloc(fb.v.xres * 4);
	W = fb.v.xres / 2; H = fb.v.yres / 2;
	return 0;
}

static void fb_grab(void) {
	uint8_t *d = cur;
	for (uint32_t y = 0; y < H; y++) {
		memcpy(fb.row, fb.mem + (size_t)y * 2 * fb.x.line_length, fb.v.xres * 4);  // burst read
		const uint32_t *s = (const uint32_t *)fb.row;
		for (uint32_t i = 0; i < W; i++) {
			uint32_t p = s[i * 2];
			*d++ = p >> fb.v.red.offset; *d++ = p >> fb.v.green.offset; *d++ = p >> fb.v.blue.offset;
		}
	}
}

// ---- Wayland source (wlr-screencopy) ----

static struct {
	struct wl_display *display;
	struct wl_shm *shm;
	struct wl_output *output;
	struct zwlr_screencopy_manager_v1 *manager;
	struct wl_buffer *buffer;
	uint8_t *data;
	uint32_t width, height, stride, format;
	bool done, failed;
} wl;

static void reg_global(void *data, struct wl_registry *r, uint32_t name, const char *iface, uint32_t ver) {
	if (!strcmp(iface, wl_shm_interface.name))
		wl.shm = wl_registry_bind(r, name, &wl_shm_interface, 1);
	else if (!strcmp(iface, wl_output_interface.name) && wl.output == NULL)
		wl.output = wl_registry_bind(r, name, &wl_output_interface, 1);
	else if (!strcmp(iface, zwlr_screencopy_manager_v1_interface.name))
		wl.manager = wl_registry_bind(r, name, &zwlr_screencopy_manager_v1_interface, 1);
}
static void reg_remove(void *data, struct wl_registry *r, uint32_t name) {}
static const struct wl_registry_listener reg_listener = {reg_global, reg_remove};

static void fr_buffer(void *data, struct zwlr_screencopy_frame_v1 *f, uint32_t format,
		uint32_t width, uint32_t height, uint32_t stride) {
	if (wl.buffer == NULL) {  // first frame: make the shared buffer once
		size_t size = (size_t)stride * height;
		int fd = memfd_create("carbonian-cast", MFD_CLOEXEC);
		if (fd < 0 || ftruncate(fd, size) < 0) { wl.failed = true; return; }
		wl.data = mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
		struct wl_shm_pool *pool = wl_shm_create_pool(wl.shm, fd, size);
		wl.buffer = wl_shm_pool_create_buffer(pool, 0, width, height, stride, format);
		wl_shm_pool_destroy(pool);
		close(fd);
		wl.width = width; wl.height = height; wl.stride = stride; wl.format = format;
	}
	zwlr_screencopy_frame_v1_copy(f, wl.buffer);
}
static void fr_flags(void *data, struct zwlr_screencopy_frame_v1 *f, uint32_t flags) {}
static void fr_ready(void *data, struct zwlr_screencopy_frame_v1 *f, uint32_t hi, uint32_t lo, uint32_t ns) {
	wl.done = true;
}
static void fr_failed(void *data, struct zwlr_screencopy_frame_v1 *f) { wl.failed = true; }
static const struct zwlr_screencopy_frame_v1_listener fr_listener = {
	.buffer = fr_buffer, .flags = fr_flags, .ready = fr_ready, .failed = fr_failed,
};

static void wl_close(void) {
	if (wl.display) wl_display_disconnect(wl.display);
	if (wl.data) munmap(wl.data, (size_t)wl.stride * wl.height);
	memset(&wl, 0, sizeof wl);
}

static int wl_open(const char *socket) {  // NULL: WAYLAND_DISPLAY
	wl.display = wl_display_connect(socket);
	if (wl.display == NULL) return -1;
	struct wl_registry *reg = wl_display_get_registry(wl.display);
	wl_registry_add_listener(reg, &reg_listener, NULL);
	wl_display_roundtrip(wl.display);
	if (!wl.shm || !wl.output || !wl.manager) {
		fprintf(stderr, "carbonian-cast: compositor lacks wl_shm, wl_output or wlr-screencopy\n");
		wl_close();
		return -1;
	}
	return 0;
}

// the compositor of the active session on seat0 (the login screen's too: its user is a
// system one), else of any logged-in user (auto mode, running as root)
static int wl_find(void) {
	char path[64], line[128];
	FILE *seat = fopen("/run/systemd/seats/seat0", "r");
	int active = -1;
	while (seat && fgets(line, sizeof line, seat))
		if (sscanf(line, "ACTIVE_UID=%d", &active) == 1) break;
	if (seat) fclose(seat);
	if (active >= 0) {
		snprintf(path, sizeof path, "/run/user/%d/wayland-0", active);
		if (access(path, F_OK) == 0 && wl_open(path) == 0) return 0;
	}
	for (int uid = 1000; uid < 1100; uid++) {
		snprintf(path, sizeof path, "/run/user/%d/wayland-0", uid);
		if (access(path, F_OK) == 0 && wl_open(path) == 0) return 0;
	}
	return -1;
}

static int wl_grab(void) {
	wl.done = wl.failed = false;
	struct zwlr_screencopy_frame_v1 *f = zwlr_screencopy_manager_v1_capture_output(wl.manager, 0, wl.output);
	zwlr_screencopy_frame_v1_add_listener(f, &fr_listener, NULL);
	while (!wl.done && !wl.failed)
		if (wl_display_dispatch(wl.display) < 0) { wl.failed = true; break; }
	zwlr_screencopy_frame_v1_destroy(f);
	if (wl.failed) return -1;
	if (W == 0) { W = wl.width / 2; H = wl.height / 2; return 1; }  // sizes known only now
	// XRGB8888 / ARGB8888 little endian: B, G, R, X in memory (pixman); XBGR8888 / ABGR8888:
	// R, G, B, X (the GLES2 renderer). Nearest-neighbour to W x H.
	bool bgr = wl.format == WL_SHM_FORMAT_XBGR8888 || wl.format == WL_SHM_FORMAT_ABGR8888;
	int r = bgr ? 0 : 2, b = bgr ? 2 : 0;
	uint8_t *d = cur;
	for (uint32_t y = 0; y < H; y++) {
		const uint8_t *row = wl.data + (size_t)(y * wl.height / H) * wl.stride;
		for (uint32_t i = 0; i < W; i++) {
			const uint8_t *s = row + (size_t)(i * wl.width / W) * 4;
			*d++ = s[r]; *d++ = s[1]; *d++ = s[b];
		}
	}
	return 0;
}

// ---- encoding ----

static size_t rle(const uint8_t *frame, uint32_t x0, uint32_t y0, uint32_t w, uint32_t h, uint8_t *out) {
	size_t o = 0;
	for (uint32_t y = y0; y < y0 + h; y++) {
		const uint8_t *p = frame + ((size_t)y * W + x0) * 3;
		for (uint32_t i = 0; i < w;) {
			uint32_t j = i + 1;
			while (j < w && j - i < 255 && !memcmp(p + j * 3, p + i * 3, 3)) j++;
			out[o++] = (uint8_t)(j - i);
			memcpy(out + o, p + i * 3, 3);
			o += 3;
			i = j;
		}
	}
	return o;
}

static bool tile_changed(uint32_t x0, uint32_t y0, uint32_t w, uint32_t h) {
	for (uint32_t y = y0; y < y0 + h; y++) {
		size_t off = ((size_t)y * W + x0) * 3;
		if (memcmp(cur + off, prev + off, w * 3)) return true;
	}
	return false;
}

static uint8_t *pkt;   // one frame, worst case
static size_t pkt_cap;

// Encode the frame; full = every tile (a new viewer). Returns the packet length, 0 if nothing changed.
static size_t encode(uint32_t t, bool full) {
	size_t o = 18;
	uint16_t n = 0;
	for (uint32_t y = 0; y < H; y += TILE_H)
		for (uint32_t x = 0; x < W; x += TILE_W) {
			uint32_t w = W - x < TILE_W ? W - x : TILE_W, h = H - y < TILE_H ? H - y : TILE_H;
			if (!full && !tile_changed(x, y, w, h)) continue;
			uint16_t th[4] = {x, y, w, h};
			memcpy(pkt + o, th, 8);
			uint32_t len = rle(cur, x, y, w, h, pkt + o + 12);
			memcpy(pkt + o + 8, &len, 4);
			o += 12 + len;
			n++;
		}
	if (n == 0) return 0;
	uint32_t magic = 0x5246424f;  // "OBFR"
	uint16_t dims[3] = {W, H, n};
	memcpy(pkt, &magic, 4); memcpy(pkt + 4, &t, 4); memcpy(pkt + 8, dims, 6);
	memset(pkt + 14, 0, 4);  // reserved
	return o;
}

static int write_all(int fd, const void *p, size_t n) {
	const uint8_t *c = p;
	while (n) {
		ssize_t w = write(fd, c, n);
		if (w <= 0) { if (w < 0 && errno == EINTR) continue; return -1; }
		c += w; n -= w;
	}
	return 0;
}

static void on_signal(int s) { stop = 1; }

// ---- remote keyboard (uinput) ----

static int ui = -1;
static void ui_emit(int type, int code, int value);
static bool pressed[KEY_MAX + 1];

static void ui_open(void) {
	ui = open("/dev/uinput", O_WRONLY | O_NONBLOCK | O_CLOEXEC);
	if (ui < 0) { fprintf(stderr, "carbonian-cast: no /dev/uinput, remote keyboard off\n"); return; }
	ioctl(ui, UI_SET_EVBIT, EV_KEY);
	ioctl(ui, UI_SET_EVBIT, EV_SYN);
	ioctl(ui, UI_SET_EVBIT, EV_REP);   // the kernel repeats held keys, like a real keyboard
	for (int k = 1; k < 256; k++) ioctl(ui, UI_SET_KEYBIT, k);
	struct uinput_setup us = {.id = {.bustype = BUS_VIRTUAL, .vendor = 0x0b51, .product = 0x0001, .version = 1}};
	snprintf(us.name, sizeof us.name, "carbonian-cast keyboard");
	if (ioctl(ui, UI_DEV_SETUP, &us) || ioctl(ui, UI_DEV_CREATE)) { close(ui); ui = -1; }
	// repeat a held key only after 600 ms (25/s): over the network a release can arrive a
	// few hundred ms after its press, and the default 250 ms would repeat taps
	if (ui >= 0) { ui_emit(EV_REP, REP_DELAY, 600); ui_emit(EV_REP, REP_PERIOD, 40); }
}

static void ui_emit(int type, int code, int value) {
	struct input_event ev = {.type = type, .code = code, .value = value};
	if (write(ui, &ev, sizeof ev) < 0) { /* the device queue is full: drop */ }
}

static void ui_key(int code, int value) {
	if (ui < 0 || code <= 0 || code > 255) return;
	pressed[code] = value != 0;
	ui_emit(EV_KEY, code, value);
	ui_emit(EV_SYN, SYN_REPORT, 0);
}

static void ui_release_all(void) {  // the viewer left: let go of anything held
	for (int k = 1; k < 256; k++) if (pressed[k]) ui_key(k, 0);
}

static uint8_t inbuf[256];
static size_t inlen;

// read pending key events from the viewer; returns -1 when the viewer closed the connection
static int read_keys(int fd) {
	struct pollfd p = {fd, POLLIN, 0};
	while (poll(&p, 1, 0) > 0) {
		ssize_t r = read(fd, inbuf + inlen, sizeof inbuf - inlen);
		if (r <= 0) return -1;
		inlen += r;
		size_t i = 0;
		for (; inlen - i >= 4; i += 4) {
			if (inbuf[i] != 'K') { inlen = 0; return 0; }  // out of sync: drop the buffer
			uint16_t code;
			memcpy(&code, inbuf + i + 1, 2);
			ui_key(code, inbuf[i + 3]);
		}
		memmove(inbuf, inbuf + i, inlen - i);
		inlen -= i;
	}
	return 0;
}

int main(int argc, char **argv) {
	const char *source = "fb", *outfile = NULL, *buffile = NULL;
	int fps = 30, port = 7979, seconds = 0;
	bool once = false;
	int c;
	while ((c = getopt(argc, argv, "s:f:p:o:b:t:1h")) != -1) {
		switch (c) {
		case 's': source = optarg; break;
		case 'b': buffile = optarg; break;
		case 'f': fps = atoi(optarg); break;
		case 'p': port = atoi(optarg); break;
		case 'o': outfile = optarg; break;
		case 't': seconds = atoi(optarg); break;
		case '1': once = true; break;
		default:
			fprintf(stderr, "usage: carbonian-cast [-s auto|fb|wl] [-f fps] [-p port] [-b buffer] [-o file] [-t seconds] [-1]\n"
			                "  -1: exit when the viewer disconnects\n");
			return c == 'h' ? 0 : 2;
		}
	}
	if (fps < 1 || fps > 60) fps = 30;
	signal(SIGINT, on_signal); signal(SIGTERM, on_signal); signal(SIGPIPE, SIG_IGN);

	bool autosrc = !strcmp(source, "auto");
	bool use_wl = !strcmp(source, "wl");
	if (use_wl ? wl_open(NULL) : fb_open()) return 1;   // auto starts on the framebuffer
	if (use_wl && wl_grab() < 0) { fprintf(stderr, "carbonian-cast: capture failed\n"); return 1; }
	cur = calloc((size_t)W * H, 3); prev = calloc((size_t)W * H, 3);
	pkt_cap = 18 + ((size_t)W / TILE_W + 1) * ((size_t)H / TILE_H + 1) * 12 + (size_t)W * H * 4;
	pkt = malloc(pkt_cap);

	int lfd = -1, out = -1, buf = -1;
	if (port && !outfile) ui_open();
	if (buffile) {
		buf = open(buffile, O_RDWR | O_CREAT | O_TRUNC, 0600);
		if (buf < 0) { perror(buffile); return 1; }
		write_all(buf, "OBCAST1\n", 8);
	}
	if (outfile) {
		out = open(outfile, O_WRONLY | O_CREAT | O_TRUNC, 0644);
		if (out < 0) { perror(outfile); return 1; }
		write_all(out, "OBCAST1\n", 8);
	} else {
		lfd = socket(AF_INET, SOCK_STREAM, 0);
		int one = 1;
		setsockopt(lfd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
		struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = INADDR_ANY};
		if (bind(lfd, (struct sockaddr *)&a, sizeof a) || listen(lfd, 1)) { perror("listen"); return 1; }
		fcntl(lfd, F_SETFL, O_NONBLOCK);
		fprintf(stderr, "carbonian-cast: %s %ux%u, waiting for a viewer on port %d\n", source, W, H, port);
	}

	long t0 = now_ms(), period = 1000 / fps, next = 0;
	bool full = true;
	unsigned frames = 0, sent = 0;
	long last_probe = 0;
	while (!stop && (!seconds || now_ms() - t0 < seconds * 1000L) && access("/run/carbonian-cast.stop", F_OK)) {
		if (lfd >= 0 && out < 0) {
			out = accept(lfd, NULL, NULL);
			if (out >= 0) {
				int one = 1;
				setsockopt(out, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
				fcntl(out, F_SETFL, 0);
				if (buffile != NULL && access(buffile, F_OK) == 0) {   // the boot buffer, then live
					int rb = open(buffile, O_RDONLY);
					char chunk[65536];
					ssize_t r;
					while (rb >= 0 && (r = read(rb, chunk, sizeof chunk)) > 0)
						if (write_all(out, chunk, r) < 0) break;
					if (rb >= 0) close(rb);
					// the viewer has the history now: free the RAM
					if (buf >= 0) { close(buf); buf = -1; }
					unlink(buffile);
				} else {
					write_all(out, "OBCAST1\n", 8);
				}
				full = true;   // a full frame resyncs the viewer with the current screen
				inlen = 0;
				fprintf(stderr, "carbonian-cast: viewer connected\n");
			} else if (buf < 0) {  // nobody watching, nothing to keep: idle
				usleep(200000);
				continue;
			}
		}
		if (lfd >= 0 && out >= 0 && read_keys(out) < 0) {
			fprintf(stderr, "carbonian-cast: viewer gone\n");
			ui_release_all();
			close(out); out = -1;
			if (once) break;
			continue;
		}
		long t = now_ms() - t0;

		// auto: follow the active session's compositor, fall back to the framebuffer
		if (autosrc && !use_wl && t - last_probe > 1000) {
			last_probe = t;
			if (wl_find() == 0 && wl_grab() >= 0) { use_wl = true; fprintf(stderr, "carbonian-cast: compositor\n"); }
			else wl_close();
		}
		if (use_wl && wl_grab() < 0) {
			if (!autosrc) { fprintf(stderr, "carbonian-cast: capture failed\n"); break; }
			wl_close(); use_wl = false; fprintf(stderr, "carbonian-cast: framebuffer\n");
		}
		if (!use_wl) fb_grab();
		frames++;
		size_t n = encode((uint32_t)t, full);
		full = false;
		if (n) {
			if (buf >= 0 && (lseek(buf, 0, SEEK_CUR) + (off_t)n > BUF_MAX || write_all(buf, pkt, n) < 0)) {
				close(buf); buf = -1;   // full: keep what we have (the boot), stop growing
				fprintf(stderr, "carbonian-cast: boot buffer full\n");
			}
			if (out >= 0 && write_all(out, pkt, n) < 0) {
				fprintf(stderr, "carbonian-cast: viewer gone\n");
				ui_release_all();
				close(out); out = -1;
				if (once) break;
			}
			sent++;
			uint8_t *s = prev; prev = cur; cur = s;
		}
		long done = now_ms() - t0;
		next += period;
		if (next < done) next = done;
		if (next > done) usleep((next - done) * 1000);
	}
	if (out >= 0) close(out);
	if (ui >= 0) { ui_release_all(); ioctl(ui, UI_DEV_DESTROY); close(ui); }
	fprintf(stderr, "carbonian-cast: %u frames captured, %u sent\n", frames, sent);
	return 0;
}
