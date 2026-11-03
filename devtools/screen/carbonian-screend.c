// Copyright 2026, Carbonian
// SPDX-License-Identifier: GPL-3.0-or-later
/*
 * carbonian-screend: raw frames of a screen to a phone or tablet on a USB cable (docs/screen.md, milestone 1).
 *
 *   carbonian-screend --size WxH [--fps 60] [--bitrate 25M] [--host ADDR|auto] [--port 7710] [--rgba] [--dump FILE]
 *   carbonian-screend --list
 *
 * Frames of WxH pixels, four bytes each (B, G, R, A in memory, a Wayland screen capture's; --rgba for R, G, B, A), come in on the standard input,
 * as many as the source makes. Each is encoded to one H.264 access unit with NVENC called directly (nvenc.c) and sent to the app on the device
 * (Carbonian Screen, which listens on the port): messages of a 4-byte big endian length, 40 bytes of header (the headset's: frame id u32, the time
 * in ns u64, 28 bytes zero) and the unit. The device is the neighbour of the USB tethering interface (the one --host auto finds; give --host for
 * another, one daemon for each device). While there is no device nothing is encoded. A thread of its own sends, from a mailbox that holds the newest
 * message only: a stalled device costs frames, never latency, and after a second without taking data the connection is made again, with an IDR.
 * --dump writes the units to a file as a raw H.264 stream, with or without a device.
 *
 * What feeds it, until the shell has virtual outputs: wf-recorder -c rawvideo -x bgr0 -g "X,Y WxH" -f /dev/stdout, or any program that writes frames.
 */
#define _GNU_SOURCE
#include "nvenc.h"

#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

static const char *NEIGH_SH =
    "for d in /sys/class/net/*; do case $(basename $(readlink $d/device/driver 2>/dev/null)) in "
    "rndis_host|cdc_ncm|cdc_ether) ip -4 neigh show dev $(basename $d) 2>/dev/null | "
    "awk '$NF!=\"FAILED\" && $NF!=\"INCOMPLETE\" {print $1; exit}';; esac; done | head -1";

static atomic_int g_fd = -1;
static atomic_bool g_connected, g_need_idr, g_run = true;
static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cond = PTHREAD_COND_INITIALIZER;
static uint8_t *g_msg;
static size_t g_msg_len;
static char g_host[64];
static int g_port = 7710;

static int64_t
now_ns(void)
{
	struct timespec t;
	clock_gettime(CLOCK_MONOTONIC, &t);
	return (int64_t)t.tv_sec * 1000000000LL + t.tv_nsec;
}

static bool
find_device(char *out, size_t len)
{
	FILE *f = popen(NEIGH_SH, "r");
	if (f == NULL) {
		return false;
	}
	bool ok = fgets(out, (int)len, f) != NULL;
	pclose(f);
	if (ok) {
		out[strcspn(out, "\r\n")] = '\0';
	}
	return ok && out[0] != '\0';
}

static void
sleep_ms(long ms)
{
	struct timespec ts = {.tv_sec = ms / 1000, .tv_nsec = (ms % 1000) * 1000000L};
	nanosleep(&ts, NULL);
}

static void *
sender(void *arg)
{
	(void)arg;
	uint8_t *buf = NULL;
	size_t cap = 0;
	for (;;) {
		if (!atomic_load(&g_run)) {
			break;
		}
		int fd = atomic_load(&g_fd);
		if (fd < 0) {
			char host[64];
			if (strcmp(g_host, "auto") != 0) {
				snprintf(host, sizeof host, "%s", g_host);
			} else if (!find_device(host, sizeof host)) {
				sleep_ms(500);
				continue;
			}
			fd = socket(AF_INET, SOCK_STREAM, 0);
			struct sockaddr_in sa = {.sin_family = AF_INET, .sin_port = htons(g_port)};
			struct timeval tv = {.tv_sec = 1};
			if (fd >= 0) {
				setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof tv);
			}
			if (fd < 0 || inet_pton(AF_INET, host, &sa.sin_addr) != 1 || connect(fd, (struct sockaddr *)&sa, sizeof sa) != 0) {
				if (fd >= 0) {
					close(fd);
				}
				sleep_ms(500);
				continue;
			}
			int one = 1;
			setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
			atomic_store(&g_need_idr, true);
			atomic_store(&g_fd, fd);
			atomic_store(&g_connected, true);
			fprintf(stderr, "carbonian-screend: connected to %s:%d\n", host, g_port);
		}
		pthread_mutex_lock(&g_lock);
		struct timespec until;
		clock_gettime(CLOCK_REALTIME, &until);
		until.tv_sec += 1;
		while (atomic_load(&g_run) && g_msg_len == 0) {
			if (pthread_cond_timedwait(&g_cond, &g_lock, &until) != 0) {
				break;
			}
		}
		size_t n = g_msg_len;
		if (n > 0) {
			if (cap < n) {
				buf = realloc(buf, n);
				cap = buf != NULL ? n : 0;
			}
			if (buf != NULL) {
				memcpy(buf, g_msg, n);
			}
			g_msg_len = 0;
		}
		pthread_mutex_unlock(&g_lock);
		if (n == 0 || buf == NULL) {
			continue;
		}
		size_t off = 0;
		while (off < n) {
			ssize_t w = send(fd, buf + off, n - off, MSG_NOSIGNAL);
			if (w <= 0) {
				break;
			}
			off += (size_t)w;
		}
		if (off < n) {
			fprintf(stderr, "carbonian-screend: the device left\n");
			atomic_store(&g_connected, false);
			atomic_store(&g_fd, -1);
			close(fd);
		}
	}
	free(buf);
	return NULL;
}

static bool
read_full(int fd, uint8_t *p, size_t n)
{
	size_t got = 0;
	while (got < n) {
		ssize_t r = read(fd, p + got, n - got);
		if (r < 0 && errno == EINTR) {
			continue;
		}
		if (r <= 0) {
			return false;
		}
		got += (size_t)r;
	}
	return true;
}

int
main(int argc, char **argv)
{
	uint32_t w = 0, h = 0, fps = 60, bitrate = 25000000;
	bool bgra = true;
	const char *dump = NULL;
	snprintf(g_host, sizeof g_host, "auto");
	for (int i = 1; i < argc; i++) {
		if (strcmp(argv[i], "--size") == 0 && i + 1 < argc) {
			sscanf(argv[++i], "%ux%u", &w, &h);
		} else if (strcmp(argv[i], "--fps") == 0 && i + 1 < argc) {
			fps = (uint32_t)atoi(argv[++i]);
		} else if (strcmp(argv[i], "--bitrate") == 0 && i + 1 < argc) {
			char *e;
			double v = strtod(argv[++i], &e);
			bitrate = (uint32_t)(v * (*e == 'M' || *e == 'm' ? 1e6 : *e == 'k' || *e == 'K' ? 1e3 : 1));
		} else if (strcmp(argv[i], "--host") == 0 && i + 1 < argc) {
			snprintf(g_host, sizeof g_host, "%s", argv[++i]);
		} else if (strcmp(argv[i], "--port") == 0 && i + 1 < argc) {
			g_port = atoi(argv[++i]);
		} else if (strcmp(argv[i], "--rgba") == 0) {
			bgra = false;
		} else if (strcmp(argv[i], "--dump") == 0 && i + 1 < argc) {
			dump = argv[++i];
		} else if (strcmp(argv[i], "--list") == 0) {
			char host[64];
			if (find_device(host, sizeof host)) {
				printf("%s\n", host);
				return 0;
			}
			return 1;
		} else {
			fprintf(stderr, "usage: carbonian-screend --size WxH [--fps N] [--bitrate 25M] [--host ADDR|auto] [--port N] [--rgba] [--dump FILE] | --list\n");
			return 2;
		}
	}
	if (w == 0 || h == 0 || fps == 0) {
		fprintf(stderr, "carbonian-screend: --size WxH is needed\n");
		return 2;
	}

	char why[160] = "";
	struct phone_nvenc *e = phone_nvenc_create(w, h, fps, bitrate, bgra, why, sizeof why);
	if (e == NULL) {
		fprintf(stderr, "carbonian-screend: no NVENC: %s\n", why);
		return 1;
	}
	size_t frame_bytes = (size_t)w * h * 4, cap = 4u << 20;
	uint8_t *frame = malloc(frame_bytes), *au = malloc(cap);
	g_msg = malloc(cap + 64);
	FILE *df = dump != NULL ? fopen(dump, "wb") : NULL;
	pthread_t th;
	pthread_create(&th, NULL, sender, NULL);

	uint32_t id = 0;
	int64_t t0 = now_ns();
	uint64_t n_in = 0, n_out = 0, bytes = 0;
	double enc_ms = 0;
	while (read_full(0, frame, frame_bytes)) {
		n_in++;
		bool connected = atomic_load(&g_connected);
		if (connected || df != NULL) {
			bool idr = atomic_exchange(&g_need_idr, false);
			int64_t a = now_ns();
			size_t n = phone_nvenc_encode(e, frame, (size_t)w * 4, idr, id, au, cap);
			enc_ms += (double)(now_ns() - a) / 1e6;
			if (n > 0) {
				if (df != NULL) {
					fwrite(au, 1, n, df);
				}
				if (connected) {
					pthread_mutex_lock(&g_lock);
					uint32_t len_be = __builtin_bswap32((uint32_t)(40 + n));
					memcpy(g_msg, &len_be, 4);
					memcpy(g_msg + 4, &id, 4);
					uint64_t t = (uint64_t)now_ns();
					memcpy(g_msg + 8, &t, 8);
					memset(g_msg + 16, 0, 28);
					memcpy(g_msg + 44, au, n);
					g_msg_len = 44 + n;
					pthread_cond_signal(&g_cond);
					pthread_mutex_unlock(&g_lock);
				}
				n_out++;
				bytes += n;
			}
			id++;
		}
		int64_t now = now_ns();
		if (now - t0 > 2000000000LL) {
			double dt = (double)(now - t0) / 1e9;
			fprintf(stderr, "carbonian-screend: %.0f frames/s in, %.0f units/s, %.1f Mbit/s, %.1f ms to encode a frame, %s\n", (double)n_in / dt,
			        (double)n_out / dt, (double)bytes * 8 / dt / 1e6, n_out ? enc_ms / (double)n_out : 0.0,
			        atomic_load(&g_connected) ? "device connected" : "no device");
			n_in = n_out = bytes = 0;
			enc_ms = 0;
			t0 = now;
		}
	}
	atomic_store(&g_run, false);
	pthread_mutex_lock(&g_lock);
	pthread_cond_signal(&g_cond);
	pthread_mutex_unlock(&g_lock);
	pthread_join(th, NULL);
	if (df != NULL) {
		fclose(df);
	}
	phone_nvenc_destroy(e);
	return 0;
}
