// LD_PRELOAD for the recorder: every DRM primary node it opens gives up DRM master at once, so
// a recorder that starts before the splash, the greeter or the session never takes the screen.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <string.h>
#include <sys/ioctl.h>
#include <drm/drm.h>

static int drop(const char *path, int fd) {
	if (fd >= 0 && path && !strncmp(path, "/dev/dri/card", 13))
		ioctl(fd, DRM_IOCTL_DROP_MASTER, 0);
	return fd;
}

int open(const char *path, int flags, ...) {
	static int (*real)(const char *, int, ...);
	if (!real) real = dlsym(RTLD_NEXT, "open");
	va_list ap; va_start(ap, flags); int mode = va_arg(ap, int); va_end(ap);
	return drop(path, real(path, flags, mode));
}

int open64(const char *path, int flags, ...) {
	static int (*real)(const char *, int, ...);
	if (!real) real = dlsym(RTLD_NEXT, "open64");
	va_list ap; va_start(ap, flags); int mode = va_arg(ap, int); va_end(ap);
	return drop(path, real(path, flags, mode));
}

int openat(int dir, const char *path, int flags, ...) {
	static int (*real)(int, const char *, int, ...);
	if (!real) real = dlsym(RTLD_NEXT, "openat");
	va_list ap; va_start(ap, flags); int mode = va_arg(ap, int); va_end(ap);
	return drop(path, real(dir, path, flags, mode));
}
